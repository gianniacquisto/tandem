//! Single sign-on through an outside identity provider (ADR 0058): the OpenID
//! Connect code flow with PKCE, for the Google preset and for any generic
//! issuer.
//!
//! The instance is a **relying party** only. It calls a provider (discovery,
//! keys, the code exchange) only when one is configured, and nothing calls the
//! provider after sign-in: the access and ID tokens are dropped once the ID
//! token has been checked, and no refresh token is asked for.
//!
//! **The flow.** `GET /login/sso/{provider}` mints `state`, `nonce` and a PKCE
//! verifier, keeps them in the short-lived `__Host-tandem_sso` cookie (with the
//! provider and the return path) and sends the browser to the provider.
//! `GET /login/sso/{provider}/callback` checks the cookie and the `state`,
//! exchanges the code, checks the ID token, finds the member, opens a browser
//! session and clears the cookie. Every refusal answers the login page with no
//! session, and logs one line holding the provider and a reason, never a code,
//! a token, a cookie, a subject or an email.
//!
//! **The ID token** is checked by a pinned parse, not a JWT crate: at most 16
//! KiB; the header's `alg` is exactly `RS256` or `ES256`, refused before any
//! key is touched (so `none` and `HS256` never reach a key); the key is picked
//! by `kid` from the provider's key set; the signature is checked with `ring`;
//! then `iss`, `aud` (and `azp` when there are several), `exp` and `iat` within
//! 60 seconds of skew, `nonce`, `email_verified` and `email`.
//!
//! **Which member.** The pair `(issuer, subject)` of a live member; else a live
//! member whose email is the verified one and who has no link at this issuer
//! (the pair is linked now); else nobody. The store holds that rule
//! ([`crate::store::Store::member_for_identity`]).
//!
//! The configuration is environment only and never stored or exported; a
//! client secret never prints (`Debug` is redacted).

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ring::signature;
use serde_json::Value;

use super::guard::{self, Session};
use super::login;
use super::*;
use crate::store::{SESSION_IDLE_SECONDS, unix_now};

/// The route that starts a sign-in, with its provider.
pub(super) const SSO_START_ROUTE: &str = "/login/sso/{provider}";

/// The route the provider sends the browser back to.
pub(super) const SSO_CALLBACK_ROUTE: &str = "/login/sso/{provider}/callback";

/// The cookie that holds the flow's secrets between the two legs. The
/// `__Host-` prefix is the browser's promise that it is `Secure`, has `Path=/`
/// and names no `Domain`.
const SSO_COOKIE: &str = "__Host-tandem_sso";

/// How long the flow's cookie lives: ten minutes.
const SSO_COOKIE_SECONDS: i64 = 600;

/// Google's issuer, fixed for the preset.
pub const GOOGLE_ISSUER: &str = "https://accounts.google.com";

/// The most an ID token may weigh, in bytes.
const MAX_ID_TOKEN: usize = 16 * 1024;

/// The most any answer from a provider may weigh, in bytes.
const MAX_RESPONSE: u64 = 1024 * 1024;

/// How far a clock may differ from the provider's, in seconds.
const SKEW: i64 = 60;

/// How long a discovery document or a key set is trusted.
const CACHE_FOR: Duration = Duration::from_secs(3600);

/// The shortest wait between two refetches of a key set for an unknown `kid`.
const REFETCH_EVERY: Duration = Duration::from_secs(60);

/// How long an outbound call may take, in total.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

pub(super) const CANCELLED: &str = "Sign-in was cancelled.";
const NOT_ADDED: &str =
    "That account cannot sign in here. Ask an admin of this workspace to add you.";
const DID_NOT_WORK: &str = "Signing in did not work. Try again.";

/// The providers the page can draw, in the order it draws them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProviderKind {
    Google,
    Oidc,
}

impl ProviderKind {
    /// The id in the route.
    pub fn id(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Oidc => "oidc",
        }
    }

    /// The bare name on the tile and in the accessible name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Oidc => "SSO",
        }
    }

    fn parse(id: &str) -> Option<Self> {
        [Self::Google, Self::Oidc]
            .into_iter()
            .find(|kind| kind.id() == id)
    }
}

/// One configured provider. The secret never prints.
#[derive(Clone)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    pub issuer: String,
    pub client_id: String,
    client_secret: String,
}

impl ProviderConfig {
    pub fn new(kind: ProviderKind, issuer: &str, client_id: &str, client_secret: &str) -> Self {
        Self {
            kind,
            issuer: issuer.to_string(),
            client_id: client_id.to_string(),
            client_secret: client_secret.to_string(),
        }
    }
}

impl fmt::Debug for ProviderConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderConfig")
            .field("kind", &self.kind)
            .field("issuer", &self.issuer)
            .field("client_secret", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// The sign-in configuration of one serve run, read from the environment.
#[derive(Debug, Clone)]
pub struct SsoSettings {
    providers: Vec<ProviderConfig>,
    session_days: i64,
    origin: String,
}

/// The default and the bounds of `TANDEM_SSO_SESSION_DAYS`.
const DEFAULT_SESSION_DAYS: i64 = 7;
const MAX_SESSION_DAYS: i64 = 30;

/// What the start-up check needs to know about the run.
pub struct SsoRun<'a> {
    /// Whether the run signs browsers in with a token.
    pub token_mode: bool,
    /// The normalized public origin, when one is set.
    pub public_origin: Option<&'a str>,
    /// Every secret the provider's client secret must differ from: the owner
    /// token and the operator keys.
    pub other_secrets: &'a [&'a str],
}

impl SsoSettings {
    /// Settings built directly, for a caller that has already checked them.
    pub fn new(mut providers: Vec<ProviderConfig>, origin: &str, session_days: i64) -> Self {
        providers.sort_by_key(|provider| provider.kind);
        Self {
            providers,
            session_days,
            origin: origin.to_string(),
        }
    }

    /// Read the `TANDEM_SSO_*` variables. `Ok(None)` is no provider. `Err` is the
    /// one line a refused start prints: it names the variable and never holds a
    /// value. An empty variable is unset. The names `TANDEM_SSO_GITHUB_*` and
    /// `TANDEM_SSO_APPLE_*` are reserved and read as nothing here.
    pub fn from_environment(
        variable: &dyn Fn(&str) -> Option<String>,
        run: &SsoRun<'_>,
    ) -> Result<Option<Self>, String> {
        let read = |name: &str| variable(name).filter(|value| !value.is_empty());
        let session_days = match read("TANDEM_SSO_SESSION_DAYS") {
            None => DEFAULT_SESSION_DAYS,
            Some(value) => match value.parse::<i64>() {
                Ok(days) if (1..=MAX_SESSION_DAYS).contains(&days) => days,
                _ => {
                    return Err(format!(
                        "TANDEM_SSO_SESSION_DAYS must be a whole number of days from 1 to \
                         {MAX_SESSION_DAYS}."
                    ));
                }
            },
        };
        let mut providers = Vec::new();
        // (kind, the variables in the order they are named, the fixed issuer)
        let google = [
            "TANDEM_SSO_GOOGLE_CLIENT_ID",
            "TANDEM_SSO_GOOGLE_CLIENT_SECRET",
        ];
        let oidc = [
            "TANDEM_SSO_OIDC_ISSUER",
            "TANDEM_SSO_OIDC_CLIENT_ID",
            "TANDEM_SSO_OIDC_CLIENT_SECRET",
        ];
        for (kind, names) in [
            (ProviderKind::Google, &google[..]),
            (ProviderKind::Oidc, &oidc[..]),
        ] {
            let values: Vec<Option<String>> = names.iter().map(|name| read(name)).collect();
            if values.iter().all(Option::is_none) {
                continue;
            }
            if let Some(missing) = names
                .iter()
                .zip(&values)
                .find(|(_, value)| value.is_none())
                .map(|(name, _)| *name)
            {
                return Err(format!(
                    "{missing} is not set: {} must be set together.",
                    names.join(", ")
                ));
            }
            let first = names[0];
            if !run.token_mode {
                return Err(format!(
                    "{first} needs a token-mode run: set TANDEM_TOKEN and a non-loopback --host."
                ));
            }
            if run.public_origin.is_none() {
                return Err(format!(
                    "{first} needs TANDEM_PUBLIC_ORIGIN: the redirect address is built from it."
                ));
            }
            let (issuer, client_id, client_secret, secret_name) = match kind {
                ProviderKind::Google => (
                    GOOGLE_ISSUER.to_string(),
                    values[0].clone().unwrap_or_default(),
                    values[1].clone().unwrap_or_default(),
                    names[1],
                ),
                ProviderKind::Oidc => {
                    let issuer = values[0].clone().unwrap_or_default();
                    if !issuer_allowed(&issuer) {
                        return Err(format!(
                            "{} must be an https:// address with no query or fragment (a \
                             test issuer may be http://localhost or http://127.0.0.1).",
                            names[0]
                        ));
                    }
                    (
                        issuer,
                        values[1].clone().unwrap_or_default(),
                        values[2].clone().unwrap_or_default(),
                        names[2],
                    )
                }
            };
            if run.other_secrets.contains(&client_secret.as_str()) {
                return Err(format!(
                    "{secret_name} must not be the same value as TANDEM_TOKEN or the operator key."
                ));
            }
            providers.push(ProviderConfig {
                kind,
                issuer,
                client_id,
                client_secret,
            });
        }
        if providers.is_empty() {
            return Ok(None);
        }
        providers.sort_by_key(|provider| provider.kind);
        Ok(Some(Self {
            providers,
            session_days,
            origin: run.public_origin.unwrap_or_default().to_string(),
        }))
    }
}

/// Whether an issuer or an endpoint address may be called: `https://`, or
/// `http://` at `localhost` or `127.0.0.1` for a test; no userinfo, query or
/// fragment, and no space or control character.
fn issuer_allowed(value: &str) -> bool {
    if value.is_empty()
        || value
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        || !value.is_ascii()
        || value.contains(['?', '#', '@', '\\'])
    {
        return false;
    }
    if let Some(rest) = value.strip_prefix("https://") {
        return !rest.is_empty() && !rest.starts_with('/');
    }
    ["http://localhost", "http://127.0.0.1"]
        .iter()
        .any(|prefix| {
            value.strip_prefix(prefix).is_some_and(|rest| {
                rest.is_empty()
                    || rest.starts_with('/')
                    || rest.strip_prefix(':').is_some_and(|after| {
                        let port = after.split('/').next().unwrap_or("");
                        !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())
                    })
            })
        })
}

/// Like [`issuer_allowed`] but an endpoint may carry a query (a provider's
/// authorization endpoint sometimes does); no fragment.
fn endpoint_allowed(value: &str) -> bool {
    let without_query = value.split('?').next().unwrap_or(value);
    !value.contains('#') && issuer_allowed(without_query)
}

/// The tile a provider draws on the login page.
pub(super) struct Tile {
    pub name: &'static str,
    pub href: String,
    /// The provider's logo as inline SVG.
    pub logo: &'static str,
    /// Whether the tile shows the logo alone (Google's branding rules).
    pub logo_only: bool,
}

/// Google's multicolour "G", the official asset of the sign-in branding
/// guidelines. Inline, never loaded from a provider's servers.
const GOOGLE_LOGO: &str = "<svg class=\"login__logo\" viewBox=\"0 0 48 48\" aria-hidden=\"true\" focusable=\"false\"><path fill=\"#EA4335\" d=\"M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z\"/><path fill=\"#4285F4\" d=\"M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z\"/><path fill=\"#FBBC05\" d=\"M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z\"/><path fill=\"#34A853\" d=\"M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z\"/></svg>";

/// The neutral icon of the generic provider.
const SSO_LOGO: &str = "<svg class=\"login__logo\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\" focusable=\"false\"><circle cx=\"8\" cy=\"15\" r=\"4\"/><path d=\"M10.8 12.2 20 3m-3 3 3 3m-6 0 2 2\"/></svg>";

/// A discovery document, reduced to what the flow reads.
#[derive(Debug, Clone)]
struct Discovery {
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    /// The client secret goes in the body (`client_secret_post`) only when the
    /// provider lists that method and not `client_secret_basic`.
    secret_in_body: bool,
}

/// One key of a provider's key set.
#[derive(Debug, Clone, Default)]
pub(crate) struct Jwk {
    pub(crate) kid: Option<String>,
    pub(crate) kty: String,
    pub(crate) alg: Option<String>,
    pub(crate) usage: Option<String>,
    pub(crate) n: Option<String>,
    pub(crate) e: Option<String>,
    pub(crate) crv: Option<String>,
    pub(crate) x: Option<String>,
    pub(crate) y: Option<String>,
}

#[derive(Default)]
struct Cache {
    discovery: Option<(Discovery, Instant)>,
    keys: Option<(Vec<Jwk>, Instant)>,
    refetched: Option<Instant>,
}

/// The run's sign-in state: the settings, the outbound client and the caches.
pub(crate) struct SsoState {
    settings: SsoSettings,
    agent: ureq::Agent,
    caches: Mutex<HashMap<ProviderKind, Cache>>,
}

impl fmt::Debug for SsoState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SsoState")
            .field(
                "providers",
                &self
                    .settings
                    .providers
                    .iter()
                    .map(|provider| provider.kind.id())
                    .collect::<Vec<_>>(),
            )
            .finish_non_exhaustive()
    }
}

/// Why a step of the flow failed. The text is a fixed reason for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    /// The provider could not be reached or answered wrongly.
    Provider(&'static str),
    /// A check of the sign-in itself failed.
    Check(&'static str),
    /// The key named by the token is not in the key set.
    UnknownKey,
}

impl Reason {
    fn text(self) -> &'static str {
        match self {
            Self::Provider(text) | Self::Check(text) => text,
            Self::UnknownKey => "the key id is not in the key set",
        }
    }
}

impl SsoState {
    pub(crate) fn new(settings: SsoSettings) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(CALL_TIMEOUT))
            .build()
            .into();
        Self {
            settings,
            agent,
            caches: Mutex::new(HashMap::new()),
        }
    }

    fn provider(&self, id: &str) -> Option<&ProviderConfig> {
        let kind = ProviderKind::parse(id)?;
        self.settings
            .providers
            .iter()
            .find(|provider| provider.kind == kind)
    }

    /// The tiles of the configured providers, in the fixed order, each linking
    /// to its start route with the return path.
    pub(super) fn tiles(&self, next: &str) -> Vec<Tile> {
        self.settings
            .providers
            .iter()
            .map(|provider| {
                let mut href = format!("/login/sso/{}", provider.kind.id());
                if next != "/"
                    && let Ok(query) = serde_urlencoded::to_string([("next", next)])
                {
                    href = format!("{href}?{query}");
                }
                Tile {
                    name: provider.kind.name(),
                    href,
                    logo: match provider.kind {
                        ProviderKind::Google => GOOGLE_LOGO,
                        ProviderKind::Oidc => SSO_LOGO,
                    },
                    // Google's guidelines list "Sign in with Google", "Sign up
                    // with Google" and "Continue with Google" as the button
                    // text, and the logo alone as the icon form; a bare
                    // "Google" is neither, so the tile shows the logo.
                    logo_only: provider.kind == ProviderKind::Google,
                }
            })
            .collect()
    }

    fn redirect_uri(&self, provider: &ProviderConfig) -> String {
        format!(
            "{}/login/sso/{}/callback",
            self.settings.origin,
            provider.kind.id()
        )
    }

    /// The days a sign-in lasts at most.
    fn session_seconds(&self) -> i64 {
        self.settings.session_days * 24 * 60 * 60
    }

    // ---- outbound calls (blocking: callers run them off the async thread) ----

    fn get_json(&self, url: &str) -> Result<Value, Reason> {
        let mut response = self
            .agent
            .get(url)
            .header("Accept", "application/json")
            .call()
            .map_err(|_| Reason::Provider("the provider could not be reached"))?;
        read_json(&mut response)
    }

    fn post_form(
        &self,
        url: &str,
        authorization: Option<String>,
        body: String,
    ) -> Result<Value, Reason> {
        let mut request = self
            .agent
            .post(url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/x-www-form-urlencoded");
        if let Some(authorization) = authorization {
            request = request.header("Authorization", &authorization);
        }
        let mut response = request
            .send(body)
            .map_err(|_| Reason::Provider("the provider could not be reached"))?;
        read_json(&mut response)
    }

    fn discovery(&self, provider: &ProviderConfig) -> Result<Discovery, Reason> {
        if let Some(found) = self.cached(provider.kind, |cache| {
            cache
                .discovery
                .as_ref()
                .filter(|(_, at)| at.elapsed() < CACHE_FOR)
                .map(|(found, _)| found.clone())
        }) {
            return Ok(found);
        }
        let url = format!(
            "{}/.well-known/openid-configuration",
            provider.issuer.trim_end_matches('/')
        );
        let document = self.get_json(&url)?;
        let text = |name: &str| {
            document
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        if text("issuer").as_deref() != Some(provider.issuer.as_str()) {
            return Err(Reason::Provider(
                "the discovery issuer is not the configured one",
            ));
        }
        let (Some(authorization_endpoint), Some(token_endpoint), Some(jwks_uri)) = (
            text("authorization_endpoint"),
            text("token_endpoint"),
            text("jwks_uri"),
        ) else {
            return Err(Reason::Provider("the discovery document lacks an endpoint"));
        };
        if ![&authorization_endpoint, &token_endpoint, &jwks_uri]
            .iter()
            .all(|endpoint| endpoint_allowed(endpoint))
        {
            return Err(Reason::Provider(
                "the discovery document names an unsafe endpoint",
            ));
        }
        let methods: Option<Vec<String>> = document
            .get("token_endpoint_auth_methods_supported")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|method| method.as_str().map(str::to_string))
                    .collect()
            });
        let secret_in_body = methods.is_some_and(|list| {
            list.iter().any(|method| method == "client_secret_post")
                && !list.iter().any(|method| method == "client_secret_basic")
        });
        let found = Discovery {
            authorization_endpoint,
            token_endpoint,
            jwks_uri,
            secret_in_body,
        };
        self.cached(provider.kind, |cache| {
            cache.discovery = Some((found.clone(), Instant::now()));
        });
        Ok(found)
    }

    /// The provider's keys. With `unknown_kid` the set is refetched, at most
    /// once a minute; inside that minute the cached set stands.
    fn keys(
        &self,
        provider: &ProviderConfig,
        discovery: &Discovery,
        unknown_kid: bool,
    ) -> Result<Vec<Jwk>, Reason> {
        let (cached, refetch_allowed) = self.cached(provider.kind, |cache| {
            let fresh = cache
                .keys
                .as_ref()
                .filter(|(_, at)| at.elapsed() < CACHE_FOR)
                .map(|(keys, _)| keys.clone());
            let allowed = cache
                .refetched
                .is_none_or(|at| at.elapsed() >= REFETCH_EVERY);
            (fresh, allowed)
        });
        match (cached, unknown_kid) {
            (Some(keys), false) => return Ok(keys),
            (Some(keys), true) if !refetch_allowed => return Ok(keys),
            _ => {}
        }
        if unknown_kid {
            self.cached(provider.kind, |cache| {
                cache.refetched = Some(Instant::now())
            });
        }
        let document = self.get_json(&discovery.jwks_uri)?;
        let keys: Vec<Jwk> = document
            .get("keys")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(parse_jwk).collect())
            .unwrap_or_default();
        if keys.is_empty() {
            return Err(Reason::Provider(
                "the provider's key set holds no usable key",
            ));
        }
        self.cached(provider.kind, |cache| {
            cache.keys = Some((keys.clone(), Instant::now()));
        });
        Ok(keys)
    }

    fn cached<T>(&self, kind: ProviderKind, read: impl FnOnce(&mut Cache) -> T) -> T {
        let mut caches = self
            .caches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        read(caches.entry(kind).or_default())
    }

    /// Trade the code for an ID token. The access token and anything else in
    /// the answer is dropped here.
    fn exchange(
        &self,
        provider: &ProviderConfig,
        discovery: &Discovery,
        code: &str,
        verifier: &str,
    ) -> Result<String, Reason> {
        let mut fields = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", ""),
            ("code_verifier", verifier),
        ];
        let redirect = self.redirect_uri(provider);
        fields[2].1 = &redirect;
        let mut authorization = None;
        if discovery.secret_in_body {
            fields.push(("client_id", &provider.client_id));
            fields.push(("client_secret", &provider.client_secret));
        } else {
            let encode = |value: &str| {
                serde_urlencoded::to_string([("", value)])
                    .map(|pair| pair.trim_start_matches('=').to_string())
                    .unwrap_or_default()
            };
            authorization = Some(format!(
                "Basic {}",
                base64_standard(
                    format!(
                        "{}:{}",
                        encode(&provider.client_id),
                        encode(&provider.client_secret)
                    )
                    .as_bytes()
                )
            ));
        }
        let body = serde_urlencoded::to_string(&fields)
            .map_err(|_| Reason::Provider("the token request could not be built"))?;
        let answer = self.post_form(&discovery.token_endpoint, authorization, body)?;
        answer
            .get("id_token")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or(Reason::Provider("the token answer holds no ID token"))
    }
}

fn read_json(response: &mut ureq::http::Response<ureq::Body>) -> Result<Value, Reason> {
    if response.status().as_u16() != 200 {
        return Err(Reason::Provider(
            "the provider answered with an error status",
        ));
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE)
        .read_to_vec()
        .map_err(|_| Reason::Provider("the provider's answer could not be read"))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| Reason::Provider("the provider's answer is not JSON"))
}

fn parse_jwk(value: &Value) -> Option<Jwk> {
    let text = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_string);
    Some(Jwk {
        kty: text("kty")?,
        kid: text("kid"),
        alg: text("alg"),
        usage: text("use"),
        n: text("n"),
        e: text("e"),
        crv: text("crv"),
        x: text("x"),
        y: text("y"),
    })
}

// ---- encodings -----------------------------------------------------------

const URL_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64url without padding.
pub(crate) fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let (a, b, c) = (
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        );
        out.push(URL_ALPHABET[(a >> 2) as usize] as char);
        out.push(URL_ALPHABET[(((a & 3) << 4) | (b >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(URL_ALPHABET[(((b & 15) << 2) | (c >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(URL_ALPHABET[(c & 63) as usize] as char);
        }
    }
    out
}

/// Base64url, padding refused: the form a JWS uses. `None` for any other byte.
pub(crate) fn base64url_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in text.bytes() {
        let value = URL_ALPHABET
            .iter()
            .position(|candidate| *candidate == byte)? as u32;
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    // Leftover bits must be zero padding of a whole input, never a stray digit.
    (text.len() % 4 != 1 && buffer == 0).then_some(out)
}

/// Standard base64 with padding, for the `Basic` header.
fn base64_standard(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let (a, b, c) = (
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        );
        out.push(ALPHABET[(a >> 2) as usize] as char);
        out.push(ALPHABET[(((a & 3) << 4) | (b >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(((b & 15) << 2) | (c >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[(c & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Equality with no early exit on the first differing byte.
fn constant_time_eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    let mut difference = (left.len() ^ right.len()) as u8;
    for (index, byte) in left.iter().enumerate() {
        difference |= byte ^ right.get(index).copied().unwrap_or(0);
    }
    difference == 0
}

fn random_token() -> Option<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).ok()?;
    Some(base64url(&bytes))
}

// ---- the ID token --------------------------------------------------------

/// What a checked ID token proves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Identity {
    pub subject: String,
    pub email: String,
}

/// What the checks compare an ID token with.
pub(crate) struct Expect<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub nonce: &'a str,
    pub now: i64,
}

/// Check an ID token's signature against `keys`, and return its claims. The
/// algorithm is read first and refused unless it is `RS256` or `ES256`, so no
/// key is touched for `none`, `HS256` or anything else.
pub(crate) fn verify_signature(token: &str, keys: &[Jwk]) -> Result<Value, Reason> {
    if token.len() > MAX_ID_TOKEN {
        return Err(Reason::Check("the ID token is too large"));
    }
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature_part), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(Reason::Check("the ID token is not three parts"));
    };
    let header: Value = base64url_decode(header)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or(Reason::Check("the ID token header is not JSON"))?;
    let algorithm = match header.get("alg").and_then(Value::as_str) {
        Some("RS256") => "RS256",
        Some("ES256") => "ES256",
        _ => return Err(Reason::Check("the ID token algorithm is not accepted")),
    };
    let kid = header.get("kid").and_then(Value::as_str);
    let key = pick_key(keys, algorithm, kid)?;
    let signature_bytes = base64url_decode(signature_part)
        .ok_or(Reason::Check("the ID token signature is not base64url"))?;
    let signing_input = &token[..header_end(token)];
    check_signature(algorithm, key, signing_input.as_bytes(), &signature_bytes)?;
    base64url_decode(payload)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or(Reason::Check("the ID token claims are not JSON"))
}

/// The length of `header.payload`: up to the second dot.
fn header_end(token: &str) -> usize {
    token
        .match_indices('.')
        .nth(1)
        .map_or(token.len(), |(index, _)| index)
}

fn pick_key<'a>(keys: &'a [Jwk], algorithm: &str, kid: Option<&str>) -> Result<&'a Jwk, Reason> {
    let kty = if algorithm == "RS256" { "RSA" } else { "EC" };
    let usable = |key: &&Jwk| {
        key.kty == kty
            && key.usage.as_deref().is_none_or(|usage| usage == "sig")
            && key.alg.as_deref().is_none_or(|alg| alg == algorithm)
    };
    match kid {
        Some(kid) => keys
            .iter()
            .filter(usable)
            .find(|key| key.kid.as_deref() == Some(kid))
            .ok_or(Reason::UnknownKey),
        None => {
            let mut matching = keys.iter().filter(usable);
            match (matching.next(), matching.next()) {
                (Some(key), None) => Ok(key),
                _ => Err(Reason::Check("the ID token names no key")),
            }
        }
    }
}

fn check_signature(
    algorithm: &str,
    key: &Jwk,
    message: &[u8],
    signature_bytes: &[u8],
) -> Result<(), Reason> {
    let bad = Reason::Check("the ID token signature does not verify");
    let component = |value: &Option<String>| {
        value
            .as_deref()
            .and_then(base64url_decode)
            .ok_or(Reason::Check("the key is malformed"))
    };
    if algorithm == "RS256" {
        let n = component(&key.n)?;
        let e = component(&key.e)?;
        signature::RsaPublicKeyComponents { n, e }
            .verify(
                &signature::RSA_PKCS1_2048_8192_SHA256,
                message,
                signature_bytes,
            )
            .map_err(|_| bad)
    } else {
        if key.crv.as_deref() != Some("P-256") {
            return Err(Reason::Check("the key is not on P-256"));
        }
        let x = component(&key.x)?;
        let y = component(&key.y)?;
        if x.len() != 32 || y.len() != 32 {
            return Err(Reason::Check("the key is malformed"));
        }
        let mut point = Vec::with_capacity(65);
        point.push(4);
        point.extend_from_slice(&x);
        point.extend_from_slice(&y);
        signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, point)
            .verify(message, signature_bytes)
            .map_err(|_| bad)
    }
}

/// Check an ID token whole: the signature, then the claims.
pub(crate) fn verify_id_token(
    token: &str,
    keys: &[Jwk],
    expect: &Expect<'_>,
) -> Result<Identity, Reason> {
    let claims = verify_signature(token, keys)?;
    let text = |name: &str| claims.get(name).and_then(Value::as_str);
    if text("iss") != Some(expect.issuer) {
        return Err(Reason::Check("the issuer is not the configured one"));
    }
    let audiences: Vec<&str> = match claims.get("aud") {
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if !audiences.contains(&expect.client_id) {
        return Err(Reason::Check("the audience is not this client"));
    }
    if audiences.len() > 1 && text("azp") != Some(expect.client_id) {
        return Err(Reason::Check("the authorized party is not this client"));
    }
    let seconds = |name: &str| {
        claims.get(name).and_then(|value| {
            value
                .as_i64()
                .or_else(|| value.as_f64().map(|float| float as i64))
        })
    };
    let Some(expires) = seconds("exp") else {
        return Err(Reason::Check("the ID token has no expiry"));
    };
    if expires + SKEW <= expect.now {
        return Err(Reason::Check("the ID token has expired"));
    }
    let Some(issued) = seconds("iat") else {
        return Err(Reason::Check("the ID token has no issue time"));
    };
    if issued - SKEW > expect.now {
        return Err(Reason::Check("the ID token was issued in the future"));
    }
    if !text("nonce").is_some_and(|nonce| constant_time_eq(nonce, expect.nonce)) {
        return Err(Reason::Check("the nonce does not match"));
    }
    let verified = match claims.get("email_verified") {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(flag)) => flag == "true",
        _ => false,
    };
    if !verified {
        return Err(Reason::Check("the email is not verified"));
    }
    let email = text("email")
        .map(str::trim)
        .filter(|email| !email.is_empty());
    let subject = text("sub").filter(|subject| !subject.is_empty() && subject.len() <= 255);
    match (subject, email) {
        (Some(subject), Some(email)) => Ok(Identity {
            subject: subject.to_string(),
            email: email.to_lowercase(),
        }),
        _ => Err(Reason::Check("the ID token lacks a subject or an email")),
    }
}

// ---- the cookie ----------------------------------------------------------

/// What the flow's cookie holds.
struct Flow {
    provider: String,
    state: String,
    nonce: String,
    verifier: String,
    next: String,
}

fn flow_cookie(flow: &Flow) -> HeaderValue {
    let value = format!(
        "{}.{}.{}.{}.{}",
        flow.provider,
        flow.state,
        flow.nonce,
        flow.verifier,
        base64url(flow.next.as_bytes())
    );
    HeaderValue::from_str(&format!(
        "{SSO_COOKIE}={value}; Max-Age={SSO_COOKIE_SECONDS}; Path=/; Secure; HttpOnly; SameSite=Lax"
    ))
    .expect("base64url and a provider id are header characters")
}

fn clear_flow_cookie() -> HeaderValue {
    HeaderValue::from_static(
        "__Host-tandem_sso=; Max-Age=0; Path=/; Secure; HttpOnly; SameSite=Lax",
    )
}

fn read_flow(headers: &HeaderMap) -> Option<Flow> {
    let value = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == SSO_COOKIE)
        .map(|(_, value)| value)?;
    let mut parts = value.split('.');
    let flow = Flow {
        provider: parts.next()?.to_string(),
        state: parts.next()?.to_string(),
        nonce: parts.next()?.to_string(),
        verifier: parts.next()?.to_string(),
        next: String::from_utf8(base64url_decode(parts.next()?)?).ok()?,
    };
    parts.next().is_none().then_some(flow)
}

// ---- the routes ----------------------------------------------------------

/// The configured sign-in, when this run has one and the provider is among
/// them: anything else answers `404`.
fn configured(access: &Access, provider: &str) -> Option<(Arc<SsoState>, ProviderConfig)> {
    if !access.is_token() {
        return None;
    }
    let state = access.sso()?;
    let config = state.provider(provider)?.clone();
    Some((state, config))
}

fn refuse_page(access: &Access, next: &str, message: &'static str, status: StatusCode) -> Response {
    let mut response = login::refusal_page(access, next, message, status);
    response
        .headers_mut()
        .append(header::SET_COOKIE, clear_flow_cookie());
    response
}

/// `GET /login/sso/{provider}`: send the browser to the provider.
pub(super) async fn start(
    Extension(access): Extension<Access>,
    session: Option<Extension<Session>>,
    Path(provider): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let Some((state, config)) = configured(&access, &provider) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let next = guard::return_target(field(&params, "next"));
    if session.is_some() {
        return login::see_other(&next);
    }
    let (Some(flow_state), Some(nonce), Some(verifier)) =
        (random_token(), random_token(), random_token())
    else {
        tracing::error!(
            provider = config.kind.id(),
            "sign-in failed: the system random source is unavailable"
        );
        return refuse_page(
            &access,
            &next,
            DID_NOT_WORK,
            StatusCode::INTERNAL_SERVER_ERROR,
        );
    };
    let challenge =
        base64url(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref());
    let worker = state.clone();
    let worker_config = config.clone();
    let discovery = tokio::task::spawn_blocking(move || worker.discovery(&worker_config)).await;
    let discovery = match discovery {
        Ok(Ok(discovery)) => discovery,
        Ok(Err(reason)) => {
            tracing::warn!(
                provider = config.kind.id(),
                reason = reason.text(),
                "sign-in could not start"
            );
            return refuse_page(&access, &next, DID_NOT_WORK, StatusCode::BAD_GATEWAY);
        }
        Err(_) => {
            return refuse_page(
                &access,
                &next,
                DID_NOT_WORK,
                StatusCode::INTERNAL_SERVER_ERROR,
            );
        }
    };
    let redirect = state.redirect_uri(&config);
    let mut query = vec![
        ("response_type", "code"),
        ("client_id", config.client_id.as_str()),
        ("scope", "openid email profile"),
        ("redirect_uri", redirect.as_str()),
        ("state", flow_state.as_str()),
        ("nonce", nonce.as_str()),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
    ];
    if config.kind == ProviderKind::Google {
        query.push(("prompt", "select_account"));
    }
    let Ok(encoded) = serde_urlencoded::to_string(&query) else {
        return refuse_page(
            &access,
            &next,
            DID_NOT_WORK,
            StatusCode::INTERNAL_SERVER_ERROR,
        );
    };
    let separator = if discovery.authorization_endpoint.contains('?') {
        '&'
    } else {
        '?'
    };
    let mut response = login::see_other(&format!(
        "{}{separator}{encoded}",
        discovery.authorization_endpoint
    ));
    response.headers_mut().append(
        header::SET_COOKIE,
        flow_cookie(&Flow {
            provider: config.kind.id().to_string(),
            state: flow_state,
            nonce,
            verifier,
            next,
        }),
    );
    response
}

/// `GET /login/sso/{provider}/callback`: check the sign-in and open a session.
pub(super) async fn callback(
    context: Context,
    Extension(access): Extension<Access>,
    session: Option<Extension<Session>>,
    headers: HeaderMap,
    Path(provider): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let Some((state, config)) = configured(&access, &provider) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let id = config.kind.id();
    let refuse = |reason: &str, status: StatusCode| {
        tracing::warn!(provider = id, reason, "sign-in refused");
        refuse_page(&access, "/", DID_NOT_WORK, status)
    };
    let Some(flow) = read_flow(&headers) else {
        return refuse("the sign-in cookie is missing", StatusCode::UNAUTHORIZED);
    };
    if flow.provider != id {
        return refuse(
            "the cookie names another provider",
            StatusCode::UNAUTHORIZED,
        );
    }
    if !constant_time_eq(&flow.state, field(&params, "state")) || flow.state.is_empty() {
        return refuse("the state does not match", StatusCode::UNAUTHORIZED);
    }
    let next = guard::return_target(&flow.next);
    if params.contains_key("error") {
        tracing::info!(provider = id, "sign-in was cancelled at the provider");
        let mut response = login::see_other("/login?notice=sso-cancelled");
        response
            .headers_mut()
            .append(header::SET_COOKIE, clear_flow_cookie());
        return response;
    }
    let code = field(&params, "code").to_string();
    if code.is_empty() || code.len() > 2048 {
        return refuse("the callback holds no code", StatusCode::UNAUTHORIZED);
    }

    // The exchange and the checks, off the async thread.
    let worker = state.clone();
    let worker_config = config.clone();
    let verifier = flow.verifier.clone();
    let nonce = flow.nonce.clone();
    let checked = tokio::task::spawn_blocking(move || {
        let discovery = worker.discovery(&worker_config)?;
        let token = worker.exchange(&worker_config, &discovery, &code, &verifier)?;
        let expect = |now| Expect {
            issuer: &worker_config.issuer,
            client_id: &worker_config.client_id,
            nonce: &nonce,
            now,
        };
        let keys = worker.keys(&worker_config, &discovery, false)?;
        match verify_id_token(&token, &keys, &expect(unix_now())) {
            Err(Reason::UnknownKey) => {
                let keys = worker.keys(&worker_config, &discovery, true)?;
                verify_id_token(&token, &keys, &expect(unix_now()))
            }
            other => other,
        }
    })
    .await;
    let identity = match checked {
        Ok(Ok(identity)) => identity,
        Ok(Err(reason)) => {
            let status = match reason {
                Reason::Provider(_) => StatusCode::BAD_GATEWAY,
                _ => StatusCode::UNAUTHORIZED,
            };
            return refuse(reason.text(), status);
        }
        Err(_) => {
            return refuse(
                "the check did not finish",
                StatusCode::INTERNAL_SERVER_ERROR,
            );
        }
    };

    // Which member.
    let store = context.store.clone();
    let issuer = config.issuer.clone();
    let looked = identity.clone();
    let found = tokio::task::spawn_blocking(move || {
        store.member_for_identity(&issuer, &looked.subject, &looked.email, unix_now())
    })
    .await;
    let member = match found {
        Ok(Ok(Some(member))) => member,
        Ok(Ok(None)) => {
            let domain = identity.email.rsplit('@').next().unwrap_or("");
            tracing::warn!(
                provider = id,
                domain,
                "sign-in refused: the account is not a member here"
            );
            return refuse_page(&access, &next, NOT_ADDED, StatusCode::FORBIDDEN);
        }
        Ok(Err(error)) => {
            tracing::error!(provider = id, error = ?error, "sign-in failed: the members could not be read");
            return refuse(
                "the members could not be read",
                StatusCode::INTERNAL_SERVER_ERROR,
            );
        }
        Err(_) => {
            return refuse(
                "the lookup did not finish",
                StatusCode::INTERNAL_SERVER_ERROR,
            );
        }
    };

    let now = unix_now();
    let ends_at = now + state.session_seconds();
    let replacing = session.map(|Extension(session)| session.digest);
    let opened = login::open_session(
        &context.store,
        &access,
        Some(&member),
        replacing,
        Some(ends_at),
    )
    .await;
    let session_id = match opened {
        Ok(Some(session_id)) => session_id,
        Ok(None) => return refuse("the member was removed", StatusCode::UNAUTHORIZED),
        Err(login::SignInFailure::NotTokenMode) => return StatusCode::NOT_FOUND.into_response(),
        Err(login::SignInFailure::Server) => {
            return refuse(
                "the session could not be opened",
                StatusCode::INTERNAL_SERVER_ERROR,
            );
        }
    };
    tracing::info!(provider = id, "sign-in accepted");
    let mut response = login::see_other(&login::cookie_check(&next));
    response
        .headers_mut()
        .append(header::SET_COOKIE, clear_flow_cookie());
    response.headers_mut().append(
        header::SET_COOKIE,
        guard::session_cookie(
            &guard::hex(&session_id),
            SESSION_IDLE_SECONDS.min(ends_at - now),
        ),
    );
    response
}
