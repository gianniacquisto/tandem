//! Single sign-on at the router seam (TAN-906, ADR 0058): the code flow against
//! a fake issuer the test serves on loopback, with ES256 keys generated here and
//! the RS256 example key of RFC 7515 appendix A.2 (a published test vector).
//!
//! No real secret appears: every key is generated per run or is the RFC's, and
//! every address is an `example` one.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ring::rand::SystemRandom;
use ring::signature::{
    ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair, RSA_PKCS1_SHA256, RsaKeyPair,
};
use serde_json::{Value, json};

use super::*;
use crate::serve::sso::{
    Expect, GOOGLE_ISSUER, Jwk, ProviderConfig, ProviderKind, Reason, SsoRun, SsoSettings,
    verify_id_token, verify_signature,
};
use crate::store::{AccessActor, Role, unix_now};

// The RFC 7515 appendix A.2 example key and signature.
const RFC_N: &str = "ofgWCuLjybRlzo0tZWJjNiuSfb4p4fAkd_wWJcyQoTbji9k0l8W26mPddxHmfHQp-Vaw-4qPCJrcS2mJPMEzP1Pt0Bm4d4QlL-yRT-SFd2lZS-pCgNMsD1W_YpRPEwOWvG6b32690r2jZ47soMZo9wGzjb_7OMg0LOL-bSf63kpaSHSXndS5z5rexMdbBYUsLA9e-KXBdQOS-UTo7WTBEMa2R2CapHg665xsmtdVMTBQY4uDZlxvb3qCo5ZwKh9kG4LT6_I5IhlJH7aGhyxXFvUK-DWNmoudF8NAco9_h9iaGNj8q2ethFkMLs91kzk2PAcDTW9gb54h4FRWyuXpoQ";
const RFC_E: &str = "AQAB";
const RFC_D: &str = "Eq5xpGnNCivDflJsRQBXHx1hdR1k6Ulwe2JZD50LpXyWPEAeP88vLNO97IjlA7_GQ5sLKMgvfTeXZx9SE-7YwVol2NXOoAJe46sui395IW_GO-pWJ1O0BkTGoVEn2bKVRUCgu-GjBVaYLU6f3l9kJfFNS3E0QbVdxzubSu3Mkqzjkn439X0M_V51gfpRLI9JYanrC4D4qAdGcopV_0ZHHzQlBjudU2QvXt4ehNYTCBr6XCLQUShb1juUO1ZdiYoFaFQT5Tw8bGUl_x_jTj3ccPDVZFD9pIuhLhBOneufuBiB4cS98l2SR_RQyGWSeWjnczT0QU91p1DhOVRuOopznQ";
const RFC_P: &str = "4BzEEOtIpmVdVEZNCqS7baC4crd0pqnRH_5IB3jw3bcxGn6QLvnEtfdUdiYrqBdss1l58BQ3KhooKeQTa9AB0Hw_Py5PJdTJNPY8cQn7ouZ2KKDcmnPGBY5t7yLc1QlQ5xHdwW1VhvKn-nXqhJTBgIPgtldC-KDV5z-y2XDwGUc";
const RFC_Q: &str = "uQPEfgmVtjL0Uyyx88GZFF1fOunH3-7cepKmtH4pxhtCoHqpWmT8YAmZxaewHgHAjLYsp1ZSe7zFYHj7C6ul7TjeLQeZD_YwD66t62wDmpe_HlB-TnBA-njbglfIsRLtXlnDzQkv5dTltRJ11BKBBypeeF6689rjcJIDEz9RWdc";
const RFC_DP: &str = "BwKfV3Akq5_MFZDFZCnW-wzl-CCo83WoZvnLQwCTeDv8uzluRSnm71I3QCLdhrqE2e9YkxvuxdBfpT_PI7Yz-FOKnu1R6HsJeDCjn12Sk3vmAktV2zb34MCdy7cpdTh_YVr7tss2u6vneTwrA86rZtu5Mbr1C1XsmvkxHQAdYo0";
const RFC_DQ: &str = "h_96-mK1R_7glhsum81dZxjTnYynPbZpHziZjeeHcXYsXaaMwkOlODsWa7I9xXDoRwbKgB719rrmI2oKr6N3Do9U0ajaHF-NKJnwgjMd2w9cjz3_-kyNlxAr2v4IKhGNpmM5iIgOS1VZnOZ68m6_pbLBSp3nssTdlqvd0tIiTHU";
const RFC_QI: &str = "IYd7DHOhrWvxkwPQsRM2tOgrjbcrfvtQJipd-DlcxyVuuM9sQLdgjVk2oy26F0EmpScGLq2MowX7fhd_QJQ3ydy5cY7YIBi87w93IKLEdfnbJtoOPLUW0ITrJReOgo1cq9SbsxYawBgfp_gh6A5603k2-ZQwVK0JKSHuLFkuQ3U";
const RFC_SIG: &str = "cC4hiUPoj9Eetdgtv3hF80EGrhuB__dzERat0XF9g2VtQgr9PJbu3XOiZj5RZmh7AAuHIm4Bh-0Qc_lF5YKt_O8W2Fp5jujGbds9uJdbF9CUAr7t1dnZcAcQjbKBYNX4BAynRFdiuB--f_nZLgrnbyTyWzO75vRK5h6xBArLIARNPvkSjtQBMHlb1L07Qe7K0GarZRmB_eSN9383LcOLn6_dO--xi12jzDwusC-eOkHWEsqtFZESc6BfI7noOPqvhJ1phCnvWh6IeYI2w9QOYEUipUTI8np6LbgGY9Fs98rqVt5AXLIhWkWywlVmtVrBp0igcN_IoypGlUPQGe77Rw";

const CLIENT_ID: &str = "client-1.example";
const CLIENT_SECRET: &str = "a-test-secret-that-is-not-real-00000";

fn der_length(length: usize) -> Vec<u8> {
    if length < 128 {
        vec![length as u8]
    } else if length < 256 {
        vec![0x81, length as u8]
    } else {
        vec![0x82, (length >> 8) as u8, length as u8]
    }
}

fn der_integer(text: &str) -> Vec<u8> {
    let mut bytes = crate::serve::sso::base64url_decode(text).expect("base64url");
    while bytes.len() > 1 && bytes[0] == 0 {
        bytes.remove(0);
    }
    if bytes[0] & 0x80 != 0 {
        bytes.insert(0, 0);
    }
    let mut out = vec![0x02];
    out.extend(der_length(bytes.len()));
    out.extend(bytes);
    out
}

/// The RFC's private key as a PKCS#1 `RSAPrivateKey`, so the suite can sign
/// RS256 tokens with it.
fn rfc_rsa_pair() -> RsaKeyPair {
    let mut body = vec![0x02, 0x01, 0x00];
    for part in [RFC_N, RFC_E, RFC_D, RFC_P, RFC_Q, RFC_DP, RFC_DQ, RFC_QI] {
        body.extend(der_integer(part));
    }
    let mut der = vec![0x30];
    der.extend(der_length(body.len()));
    der.extend(body);
    RsaKeyPair::from_der(&der).expect("the RFC key parses")
}

/// Something that signs a JWT and publishes its key.
enum Signer {
    Es256(EcdsaKeyPair),
    Rs256(RsaKeyPair),
}

impl Signer {
    fn es256() -> Self {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
            .expect("a key generates");
        Self::Es256(
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
                .expect("the key parses"),
        )
    }

    fn alg(&self) -> &'static str {
        match self {
            Self::Es256(_) => "ES256",
            Self::Rs256(_) => "RS256",
        }
    }

    fn jwk(&self, kid: &str) -> Value {
        match self {
            Self::Es256(pair) => {
                let point = pair.public_key().as_ref();
                json!({"kty": "EC", "crv": "P-256", "kid": kid, "alg": "ES256", "use": "sig",
                       "x": crate::serve::sso::base64url(&point[1..33]),
                       "y": crate::serve::sso::base64url(&point[33..65])})
            }
            Self::Rs256(_) => json!({"kty": "RSA", "kid": kid, "alg": "RS256", "use": "sig",
                                     "n": RFC_N, "e": RFC_E}),
        }
    }

    fn sign(&self, input: &str) -> Vec<u8> {
        let rng = SystemRandom::new();
        match self {
            Self::Es256(pair) => pair
                .sign(&rng, input.as_bytes())
                .expect("it signs")
                .as_ref()
                .to_vec(),
            Self::Rs256(pair) => {
                let mut out = vec![0u8; pair.public().modulus_len()];
                pair.sign(&RSA_PKCS1_SHA256, &rng, input.as_bytes(), &mut out)
                    .expect("it signs");
                out
            }
        }
    }
}

fn b64(bytes: &[u8]) -> String {
    crate::serve::sso::base64url(bytes)
}

/// A compact JWS over `claims`, signed by `signer` under `header`.
fn jwt(signer: &Signer, header: &Value, claims: &Value) -> String {
    let input = format!(
        "{}.{}",
        b64(header.to_string().as_bytes()),
        b64(claims.to_string().as_bytes())
    );
    format!("{input}.{}", b64(&signer.sign(&input)))
}

fn good_header(signer: &Signer) -> Value {
    json!({"alg": signer.alg(), "kid": "key-1", "typ": "JWT"})
}

fn good_claims(issuer: &str, nonce: &str, email: &str) -> Value {
    let now = unix_now();
    // The provider's subject is the person, not their address: the first word of
    // the address stands for it, so a changed address keeps the subject.
    let person = email
        .split(['@', '.', '-'])
        .next()
        .unwrap_or("")
        .to_lowercase();
    json!({"iss": issuer, "aud": CLIENT_ID, "sub": format!("subject-{person}"), "email": email,
           "email_verified": true, "exp": now + 3600, "iat": now, "nonce": nonce})
}

// ---- the fake issuer ------------------------------------------------------

#[derive(Default)]
struct IssuerState {
    jwks: Vec<Value>,
    id_token: String,
    jwks_hits: usize,
    token_hits: usize,
    last_token_request: String,
    only_post_auth: bool,
    discovery_issuer: Option<String>,
}

struct Issuer {
    base: String,
    state: Arc<Mutex<IssuerState>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Issuer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port binds");
        listener.set_nonblocking(true).expect("non-blocking");
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let state = Arc::new(Mutex::new(IssuerState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, halt, root) = (state.clone(), stop.clone(), base.clone());
        let handle = thread::spawn(move || {
            while !halt.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let (shared, root) = (shared.clone(), root.clone());
                        thread::spawn(move || answer(stream, &shared, &root));
                    }
                    Err(_) => thread::sleep(Duration::from_millis(3)),
                }
            }
        });
        Self {
            base,
            state,
            stop,
            handle: Some(handle),
        }
    }

    fn with(&self, change: impl FnOnce(&mut IssuerState)) {
        change(&mut self.state.lock().unwrap());
    }

    fn read<T>(&self, read: impl FnOnce(&IssuerState) -> T) -> T {
        read(&self.state.lock().unwrap())
    }
}

impl Drop for Issuer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn answer(mut stream: TcpStream, state: &Mutex<IssuerState>, base: &str) {
    stream.set_nonblocking(false).ok();
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    let mut raw = Vec::new();
    let mut buffer = [0u8; 4096];
    let (head_end, length) = loop {
        let Ok(count) = stream.read(&mut buffer) else {
            return;
        };
        if count == 0 {
            return;
        }
        raw.extend_from_slice(&buffer[..count]);
        if let Some(position) = raw.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..position]).to_lowercase();
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|value| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            break (position + 4, length);
        }
    };
    while raw.len() < head_end + length {
        let Ok(count) = stream.read(&mut buffer) else {
            return;
        };
        if count == 0 {
            break;
        }
        raw.extend_from_slice(&buffer[..count]);
    }
    let text = String::from_utf8_lossy(&raw).to_string();
    let line = text.lines().next().unwrap_or("").to_string();
    let (status, body) = {
        let mut state = state.lock().unwrap();
        if line.starts_with("GET /.well-known/openid-configuration") {
            let mut document = json!({
                "issuer": state.discovery_issuer.clone().unwrap_or_else(|| base.to_string()),
                "authorization_endpoint": format!("{base}/authorize"),
                "token_endpoint": format!("{base}/token"),
                "jwks_uri": format!("{base}/jwks"),
            });
            if state.only_post_auth {
                document["token_endpoint_auth_methods_supported"] = json!(["client_secret_post"]);
            }
            (200, document.to_string())
        } else if line.starts_with("GET /jwks") {
            state.jwks_hits += 1;
            (200, json!({"keys": state.jwks}).to_string())
        } else if line.starts_with("POST /token") {
            state.token_hits += 1;
            state.last_token_request = text.clone();
            (
                200,
                json!({"access_token": "dropped", "token_type": "Bearer", "id_token": state.id_token})
                    .to_string(),
            )
        } else {
            (404, "{}".to_string())
        }
    };
    let reply = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes());
}

// ---- the harness ----------------------------------------------------------

struct Flow {
    sandbox: Sandbox,
    store: Store,
    issuer: Issuer,
    signer: Signer,
    app: Router,
}

/// What the first leg gave the browser.
struct Begun {
    state: String,
    nonce: String,
    cookie: String,
    location: String,
}

fn settings(kinds: &[(ProviderKind, &str)]) -> SsoSettings {
    SsoSettings::new(
        kinds
            .iter()
            .map(|(kind, issuer)| ProviderConfig::new(*kind, issuer, CLIENT_ID, CLIENT_SECRET))
            .collect(),
        REMOTE_ORIGIN,
        7,
    )
}

fn sso_app(store: Store, settings: SsoSettings) -> Router {
    router(SessionContext {
        access: Access::token(7700, TOKEN)
            .with_public_origin(REMOTE_ORIGIN)
            .expect("the origin is valid")
            .with_sso(settings),
        ..context(store)
    })
}

impl Flow {
    fn new(name: &str) -> Self {
        Self::with_kind(name, ProviderKind::Oidc)
    }

    fn with_kind(name: &str, kind: ProviderKind) -> Self {
        let sandbox = Sandbox::new(name);
        let store = sandbox.store();
        let issuer = Issuer::start();
        let signer = Signer::es256();
        issuer.with(|state| state.jwks = vec![signer.jwk("key-1")]);
        let app = sso_app(store.clone(), settings(&[(kind, &issuer.base)]));
        Self {
            sandbox,
            store,
            issuer,
            signer,
            app,
        }
    }

    fn add_admin(&self, name: &str, email: &str) {
        self.store
            .member_add_with_email_by(name, Role::Admin, Some(email), NOW, &AccessActor::owner())
            .expect("the person is added");
    }

    async fn begin(&self, provider: &str) -> Begun {
        let (status, headers, body) = send_once(
            &self.app,
            remote_get(&format!("/login/sso/{provider}"), None),
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER, "{body}");
        let location = headers[header::LOCATION].to_str().unwrap().to_string();
        let query: HashMap<String, String> =
            serde_urlencoded::from_str(location.split_once('?').unwrap().1).unwrap();
        let cookie = headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find(|value| value.starts_with("__Host-tandem_sso="))
            .expect("the flow cookie is set")
            .to_string();
        Begun {
            state: query["state"].clone(),
            nonce: query["nonce"].clone(),
            cookie: cookie.split(';').next().unwrap().to_string(),
            location,
        }
    }

    /// The default ID token for what `begin` returned, for `email`.
    fn token_for(&self, begun: &Begun, email: &str) -> String {
        jwt(
            &self.signer,
            &good_header(&self.signer),
            &good_claims(&self.issuer.base, &begun.nonce, email),
        )
    }

    fn serve_token(&self, token: String) {
        self.issuer.with(|state| state.id_token = token);
    }

    async fn callback(
        &self,
        provider: &str,
        query: &str,
        cookie: Option<&str>,
    ) -> (StatusCode, HeaderMap, String) {
        send_once(
            &self.app,
            remote_get(&format!("/login/sso/{provider}/callback?{query}"), cookie),
        )
        .await
    }

    /// A full sign-in with the default token for `email`.
    async fn sign_in(&self, email: &str) -> (StatusCode, HeaderMap, String) {
        let begun = self.begin("oidc").await;
        self.serve_token(self.token_for(&begun, email));
        self.callback(
            "oidc",
            &format!("code=one-time&state={}", begun.state),
            Some(&begun.cookie),
        )
        .await
    }
}

fn set_cookies(headers: &HeaderMap) -> Vec<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(str::to_string)
        .collect()
}

const DID_NOT_WORK: &str = "Signing in did not work. Try again.";
const NOT_ADDED: &str =
    "That account cannot sign in here. Ask an admin of this workspace to add you.";

fn assert_refused(label: &str, answer: &(StatusCode, HeaderMap, String), message: &str) {
    let (status, headers, body) = answer;
    assert!(
        !status.is_redirection() && status.is_client_error() || status.is_server_error(),
        "{label}: {status}"
    );
    assert!(
        session_cookie_pair(headers).is_none(),
        "{label}: no session cookie"
    );
    assert!(
        set_cookies(headers)
            .iter()
            .any(|line| line.starts_with("__Host-tandem_sso=;") && line.contains("Max-Age=0")),
        "{label}: the flow cookie is cleared"
    );
    assert!(body.contains(message), "{label}: {body}");
}

// ---- the flow -------------------------------------------------------------

#[tokio::test]
async fn a_person_added_by_email_signs_in_is_linked_and_writes_as_themselves() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-happy");
    flow.add_admin("ana", "Ana@Example.com");
    Board::with_actor(flow.store.clone(), Actor::Human)
        .add_project("Main", None)
        .expect("the project is added");

    let begun = flow.begin("oidc").await;
    assert!(
        begun
            .location
            .starts_with(&format!("{}/authorize?", flow.issuer.base))
    );
    let query: HashMap<String, String> =
        serde_urlencoded::from_str(begun.location.split_once('?').unwrap().1).unwrap();
    assert_eq!(query["response_type"], "code");
    assert_eq!(query["scope"], "openid email profile");
    assert_eq!(query["client_id"], CLIENT_ID);
    assert_eq!(
        query["redirect_uri"],
        format!("{REMOTE_ORIGIN}/login/sso/oidc/callback")
    );
    assert_eq!(query["code_challenge_method"], "S256");
    assert!(
        !query.contains_key("prompt"),
        "only Google asks for the account chooser"
    );
    assert!(begun.cookie.starts_with("__Host-tandem_sso="));

    flow.serve_token(flow.token_for(&begun, "ana@example.com"));
    let (status, headers, _) = flow
        .callback(
            "oidc",
            &format!("code=one-time&state={}", begun.state),
            Some(&begun.cookie),
        )
        .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let location = headers[header::LOCATION].to_str().unwrap();
    assert!(location.starts_with("/login?signed-in=1"), "{location}");
    let cookie = session_cookie_pair(&headers).expect("a session cookie");
    let lines = set_cookies(&headers);
    let session_line = lines
        .iter()
        .find(|line| line.starts_with(guard::SESSION_COOKIE))
        .unwrap();
    assert!(
        session_line.contains("Max-Age=604"),
        "the ceiling is seven days: {session_line}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("__Host-tandem_sso=;")),
        "the flow cookie is cleared"
    );

    // The token exchange sent the verifier, the code and the secret (basic).
    let request = flow.issuer.read(|state| state.last_token_request.clone());
    assert!(
        request.to_lowercase().contains("authorization: basic "),
        "{request}"
    );
    assert!(request.contains("grant_type=authorization_code") && request.contains("code=one-time"));
    let challenge = begun
        .location
        .split("code_challenge=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    let sent = request
        .split("code_verifier=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    let digest = ring::digest::digest(&ring::digest::SHA256, sent.as_bytes());
    assert_eq!(
        crate::serve::sso::base64url(digest.as_ref()),
        challenge,
        "S256 of the verifier"
    );

    // Their writes record them.
    let (status, _, _) = send(&flow.app, add_label_form("by-ana", &cookie)).await;
    assert!(status.is_redirection() || status.is_success(), "{status}");
    assert_eq!(label_author(&flow.store, "by-ana").as_deref(), Some("ana"));

    // The provider is linked, and signing in again after the email changed at
    // the provider still finds the member by the pair.
    assert_eq!(flow.store.member_sign_in("ana").unwrap().providers.len(), 1);
    let (status, headers, _) = flow.sign_in("ana-new@example.org").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(session_cookie_pair(&headers).is_some());
}

#[tokio::test]
async fn the_google_preset_asks_for_the_account_chooser_and_its_tile_is_the_logo_alone() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::with_kind("sso-google", ProviderKind::Google);
    let begun = flow.begin("google").await;
    assert!(
        begun.location.contains("prompt=select_account"),
        "{}",
        begun.location
    );
    let (_, _, page) = send_once(&flow.app, remote_get("/login", None)).await;
    assert!(
        page.contains("aria-label=\"Sign in with Google\""),
        "{page}"
    );
    assert!(page.contains("login__tile--logo"), "{page}");
    assert!(
        !page.contains("login__tile-name"),
        "no bare name beside the logo: {page}"
    );
    assert_eq!(GOOGLE_ISSUER, "https://accounts.google.com");
}

#[tokio::test]
async fn a_provider_that_lists_only_post_auth_gets_the_secret_in_the_body() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-post-auth");
    flow.add_admin("ana", "ana@example.com");
    flow.issuer.with(|state| state.only_post_auth = true);
    let (status, _, _) = flow.sign_in("ana@example.com").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let request = flow.issuer.read(|state| state.last_token_request.clone());
    assert!(
        !request.to_lowercase().contains("authorization: basic"),
        "{request}"
    );
    assert!(
        request.contains("client_secret="),
        "the secret is in the form body"
    );
}

#[tokio::test]
async fn an_rs256_token_signed_with_the_rfc_key_signs_a_person_in() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let mut flow = Flow::new("sso-rs256");
    flow.add_admin("ana", "ana@example.com");
    flow.signer = Signer::Rs256(rfc_rsa_pair());
    let jwk = flow.signer.jwk("key-1");
    flow.issuer.with(|state| state.jwks = vec![jwk]);
    let (status, headers, _) = flow.sign_in("ana@example.com").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(session_cookie_pair(&headers).is_some());
}

/// One way to damage a sign-in: it sets the token the issuer serves and returns
/// the callback's query and cookie.
type Damage = Box<dyn Fn(&Flow, &Begun) -> (String, String)>;

fn serve(flow: &Flow, begun: &Begun, claims: &Value) -> (String, String) {
    flow.serve_token(jwt(&flow.signer, &good_header(&flow.signer), claims));
    (
        format!("code=c&state={}", begun.state),
        begun.cookie.clone(),
    )
}

fn claims_of(flow: &Flow, begun: &Begun) -> Value {
    good_claims(&flow.issuer.base, &begun.nonce, "ana@example.com")
}

#[tokio::test]
async fn every_refused_sign_in_gets_no_session_and_clears_the_flow_cookie() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-refused");
    flow.add_admin("ana", "ana@example.com");
    let other = Signer::es256();

    let cases: Vec<(&str, Damage)> = vec![
        (
            "a wrong state",
            Box::new(|flow, begun| {
                let (_, cookie) = serve(flow, begun, &claims_of(flow, begun));
                ("code=c&state=not-it".to_string(), cookie)
            }),
        ),
        (
            "no flow cookie",
            Box::new(|flow, begun| {
                let (query, _) = serve(flow, begun, &claims_of(flow, begun));
                (query, String::new())
            }),
        ),
        (
            "another provider in the cookie",
            Box::new(|flow, begun| {
                let (query, cookie) = serve(flow, begun, &claims_of(flow, begun));
                (query, cookie.replacen("=oidc.", "=google.", 1))
            }),
        ),
        (
            "a bad signature",
            Box::new(move |flow, begun| {
                // Signed by a key the provider does not publish.
                let token = jwt(&other, &good_header(&other), &claims_of(flow, begun));
                flow.serve_token(token);
                (
                    format!("code=c&state={}", begun.state),
                    begun.cookie.clone(),
                )
            }),
        ),
        (
            "alg none",
            Box::new(|flow, begun| {
                let input = format!(
                    "{}.{}",
                    b64(json!({"alg": "none", "kid": "key-1"})
                        .to_string()
                        .as_bytes()),
                    b64(claims_of(flow, begun).to_string().as_bytes())
                );
                flow.serve_token(format!("{input}."));
                (
                    format!("code=c&state={}", begun.state),
                    begun.cookie.clone(),
                )
            }),
        ),
        (
            "alg HS256",
            Box::new(|flow, begun| {
                let input = format!(
                    "{}.{}",
                    b64(json!({"alg": "HS256", "kid": "key-1"})
                        .to_string()
                        .as_bytes()),
                    b64(claims_of(flow, begun).to_string().as_bytes())
                );
                flow.serve_token(format!("{input}.{}", b64(&[7u8; 32])));
                (
                    format!("code=c&state={}", begun.state),
                    begun.cookie.clone(),
                )
            }),
        ),
        (
            "an unknown kid",
            Box::new(|flow, begun| {
                let mut header = good_header(&flow.signer);
                header["kid"] = json!("not-published");
                flow.serve_token(jwt(&flow.signer, &header, &claims_of(flow, begun)));
                (
                    format!("code=c&state={}", begun.state),
                    begun.cookie.clone(),
                )
            }),
        ),
        (
            "a wrong issuer",
            Box::new(|flow, begun| {
                let mut claims = claims_of(flow, begun);
                claims["iss"] = json!("https://evil.example");
                serve(flow, begun, &claims)
            }),
        ),
        (
            "a wrong audience",
            Box::new(|flow, begun| {
                let mut claims = claims_of(flow, begun);
                claims["aud"] = json!("another-client");
                serve(flow, begun, &claims)
            }),
        ),
        (
            "several audiences and a foreign azp",
            Box::new(|flow, begun| {
                let mut claims = claims_of(flow, begun);
                claims["aud"] = json!([CLIENT_ID, "another-client"]);
                claims["azp"] = json!("another-client");
                serve(flow, begun, &claims)
            }),
        ),
        (
            "an expired token",
            Box::new(|flow, begun| {
                let mut claims = claims_of(flow, begun);
                claims["exp"] = json!(unix_now() - 3600);
                serve(flow, begun, &claims)
            }),
        ),
        (
            "a wrong nonce",
            Box::new(|flow, begun| {
                let mut claims = claims_of(flow, begun);
                claims["nonce"] = json!("another-nonce");
                serve(flow, begun, &claims)
            }),
        ),
        (
            "an unverified email",
            Box::new(|flow, begun| {
                let mut claims = claims_of(flow, begun);
                claims["email_verified"] = json!(false);
                serve(flow, begun, &claims)
            }),
        ),
        (
            "a token that is too large",
            Box::new(|flow, begun| {
                let mut claims = claims_of(flow, begun);
                claims["pad"] = json!("x".repeat(20_000));
                serve(flow, begun, &claims)
            }),
        ),
    ];
    for (label, damage) in &cases {
        let begun = flow.begin("oidc").await;
        let (query, cookie) = damage(&flow, &begun);
        let answer = flow
            .callback(
                "oidc",
                &query,
                (!cookie.is_empty()).then_some(cookie.as_str()),
            )
            .await;
        assert_refused(label, &answer, DID_NOT_WORK);
        assert_eq!(answer.0, StatusCode::UNAUTHORIZED, "{label}");
    }
    // The unknown kid refetched the key set once; the minute's limit then held.
    assert!(
        flow.issuer.read(|state| state.jwks_hits) <= 2,
        "the key set is cached and refetched at most once a minute"
    );
}

#[tokio::test]
async fn an_unknown_person_gets_the_403_page_and_a_removed_member_is_refused() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-unknown");
    flow.add_admin("ana", "ana@example.com");
    flow.store
        .member_add_with_email_by(
            "bo",
            Role::Member,
            Some("bo@example.com"),
            NOW,
            &AccessActor::owner(),
        )
        .unwrap();

    let answer = flow.sign_in("stranger@example.com").await;
    assert_eq!(answer.0, StatusCode::FORBIDDEN);
    assert_refused("an unknown person", &answer, NOT_ADDED);
    assert!(
        !answer.2.contains("stranger"),
        "the page never echoes the address"
    );

    // Linked, then removed: the link goes with them and the email is not live.
    assert_eq!(
        flow.sign_in("bo@example.com").await.0,
        StatusCode::SEE_OTHER
    );
    flow.store.member_remove("bo", NOW).unwrap();
    let answer = flow.sign_in("bo@example.com").await;
    assert_eq!(answer.0, StatusCode::FORBIDDEN);
    assert_refused("a removed member", &answer, NOT_ADDED);
}

#[tokio::test]
async fn a_cancelled_sign_in_returns_to_the_login_page_with_a_notice() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-cancel");
    let begun = flow.begin("oidc").await;
    let (status, headers, _) = flow
        .callback(
            "oidc",
            &format!("error=access_denied&state={}", begun.state),
            Some(&begun.cookie),
        )
        .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/login?notice=sso-cancelled");
    assert!(session_cookie_pair(&headers).is_none());
    let (_, _, page) = send_once(&flow.app, remote_get("/login?notice=sso-cancelled", None)).await;
    assert!(page.contains("Sign-in was cancelled."), "{page}");
    // A cancel with a wrong state is not trusted as one.
    let answer = flow
        .callback(
            "oidc",
            "error=access_denied&state=nope",
            Some(&begun.cookie),
        )
        .await;
    assert_refused("a cancel with a wrong state", &answer, DID_NOT_WORK);
}

#[tokio::test]
async fn with_a_provider_the_token_form_is_gone_and_post_login_answers_404() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-only");
    let (status, _, page) = send_once(&flow.app, remote_get("/login", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Sign in to Tandem"), "{page}");
    assert!(page.contains("login__tiles--1"), "{page}");
    assert!(
        page.contains("aria-label=\"Sign in with SSO\"") && page.contains(">SSO<"),
        "{page}"
    );
    assert!(
        !page.contains("type=\"password\"") && !page.contains("<form"),
        "no form: {page}"
    );
    assert!(
        !page.contains("/login/owner"),
        "no owner link on the page: {page}"
    );

    let (status, _, _) = send_once(
        &flow.app,
        remote_form(
            "/login",
            &login_body(TOKEN, "/board"),
            Some(REMOTE_ORIGIN),
            None,
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "POST /login with a provider configured"
    );

    // Without a provider the same post still signs the owner in.
    let plain = remote_app(flow.sandbox.store(), TOKEN);
    let (status, headers, _) = send_once(
        &plain,
        remote_form(
            "/login",
            &login_body(TOKEN, "/board"),
            Some(REMOTE_ORIGIN),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(session_cookie_pair(&headers).is_some());
}

#[tokio::test]
async fn the_routes_answer_404_for_an_unconfigured_provider_and_outside_token_mode() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-404");
    for uri in [
        "/login/sso/google",
        "/login/sso/google/callback?code=a&state=b",
        "/login/sso/github",
        "/login/sso/nope",
    ] {
        let (status, _, _) = send_once(&flow.app, remote_get(uri, None)).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "{uri}: only oidc is configured"
        );
    }
    for (label, app) in [
        ("loopback", router(context(flow.sandbox.store()))),
        (
            "open",
            router(SessionContext {
                access: Access::open(7700),
                ..context(flow.sandbox.store())
            }),
        ),
        (
            "token without a provider",
            remote_app(flow.sandbox.store(), TOKEN),
        ),
    ] {
        for uri in ["/login/sso/oidc", "/login/sso/oidc/callback?code=a&state=b"] {
            let request = Request::builder()
                .uri(uri)
                .header(
                    header::HOST,
                    if label == "loopback" {
                        "127.0.0.1:7700"
                    } else {
                        REMOTE_HOST
                    },
                )
                .body(Body::empty())
                .unwrap();
            let (status, _, _) = send_once(&app, request).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{label}: {uri}");
        }
    }
}

#[tokio::test]
async fn the_login_page_draws_one_two_three_and_four_tiles_in_the_stated_grid() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-tiles");
    // One and two are real providers.
    let (_, _, one) = send_once(&flow.app, remote_get("/login", None)).await;
    assert!(one.contains("login__tiles--1"));
    let app = sso_app(
        flow.sandbox.store(),
        settings(&[
            (ProviderKind::Oidc, &flow.issuer.base),
            (ProviderKind::Google, &flow.issuer.base),
        ]),
    );
    let (_, _, two) = send_once(&app, remote_get("/login", None)).await;
    assert!(two.contains("login__tiles--2"), "{two}");
    let google = two.find("Sign in with Google").expect("Google tile");
    let sso = two.find("Sign in with SSO").expect("SSO tile");
    assert!(google < sso, "the fixed order puts Google before SSO");
    // Three and four are drawn by the same template from their count.
    for (names, class) in [
        (vec!["Google", "GitHub", "SSO"], "login__tiles--3"),
        (vec!["Google", "GitHub", "Apple", "SSO"], "login__tiles--4"),
    ] {
        let page = crate::serve::login::page_for_tiles(&names);
        assert!(page.contains(class), "{page}");
        assert_eq!(page.matches("<a class=\"login__tile").count(), names.len());
        for name in names {
            assert!(
                page.contains(&format!("aria-label=\"Sign in with {name}\"")),
                "{name}"
            );
        }
    }
}

#[tokio::test]
async fn a_return_path_survives_the_round_trip_and_a_foreign_one_does_not() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-next");
    flow.add_admin("ana", "ana@example.com");
    let (_, _, page) = send_once(&flow.app, remote_get("/login?next=%2Fnotes", None)).await;
    assert!(
        page.contains("href=\"/login/sso/oidc?next=%2Fnotes\""),
        "{page}"
    );
    for (next, landed) in [
        ("%2Fnotes", "next=%2Fnotes"),
        ("https%3A%2F%2Fevil.example", "next=%2F"),
    ] {
        let begun = {
            let (status, headers, _) = send_once(
                &flow.app,
                remote_get(&format!("/login/sso/oidc?next={next}"), None),
            )
            .await;
            assert_eq!(status, StatusCode::SEE_OTHER);
            let cookie = set_cookies(&headers)
                .into_iter()
                .find(|line| line.starts_with("__Host-tandem_sso="))
                .unwrap();
            let query: HashMap<String, String> = serde_urlencoded::from_str(
                headers[header::LOCATION]
                    .to_str()
                    .unwrap()
                    .split_once('?')
                    .unwrap()
                    .1,
            )
            .unwrap();
            Begun {
                state: query["state"].clone(),
                nonce: query["nonce"].clone(),
                cookie: cookie.split(';').next().unwrap().to_string(),
                location: String::new(),
            }
        };
        flow.serve_token(flow.token_for(&begun, "ana@example.com"));
        let (status, headers, _) = flow
            .callback(
                "oidc",
                &format!("code=a&state={}", begun.state),
                Some(&begun.cookie),
            )
            .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert!(
            headers[header::LOCATION].to_str().unwrap().contains(landed),
            "{:?}",
            headers[header::LOCATION]
        );
    }
}

#[tokio::test]
async fn an_issuer_that_names_another_issuer_in_discovery_is_refused() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-discovery");
    flow.issuer
        .with(|state| state.discovery_issuer = Some("https://impostor.example".into()));
    let (status, _, body) = send_once(&flow.app, remote_get("/login/sso/oidc", None)).await;
    assert_ne!(
        status,
        StatusCode::SEE_OTHER,
        "no redirect to an unverified issuer"
    );
    assert!(body.contains(DID_NOT_WORK), "{body}");
}

// ---- the id token ---------------------------------------------------------

fn rfc_keys() -> Vec<Jwk> {
    vec![Jwk {
        kty: "RSA".into(),
        n: Some(RFC_N.into()),
        e: Some(RFC_E.into()),
        ..Jwk::default()
    }]
}

#[test]
fn the_rfc_7515_a2_signature_verifies_and_a_changed_byte_does_not() {
    let keys = rfc_keys();
    let signed = format!(
        "eyJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ.{RFC_SIG}"
    );
    let claims = verify_signature(&signed, &keys).expect("the RFC vector verifies");
    assert_eq!(claims["iss"], "joe");
    let tampered = signed.replacen("eyJpc3MiOiJq", "eyJpc3MiOiJr", 1);
    assert!(matches!(
        verify_signature(&tampered, &keys),
        Err(Reason::Check(_))
    ));
    // Our own signing with the same key verifies too.
    let signer = Signer::Rs256(rfc_rsa_pair());
    let token = jwt(&signer, &json!({"alg": "RS256"}), &json!({"sub": "x"}));
    assert!(verify_signature(&token, &keys).is_ok());
}

#[test]
fn an_algorithm_other_than_rs256_or_es256_is_refused_before_any_key_is_read() {
    // No key at all: a refusal for the algorithm proves no key was needed.
    for alg in ["none", "HS256", "RS384", "ES384", "PS256", "rs256", ""] {
        let token = format!(
            "{}.{}.{}",
            b64(json!({"alg": alg}).to_string().as_bytes()),
            b64(b"{}"),
            b64(b"sig")
        );
        assert_eq!(
            verify_signature(&token, &[]),
            Err(Reason::Check("the ID token algorithm is not accepted")),
            "{alg:?}"
        );
    }
}

fn parse(value: &Value) -> Jwk {
    let text = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_string);
    Jwk {
        kty: text("kty").unwrap(),
        kid: text("kid"),
        alg: text("alg"),
        usage: text("use"),
        n: text("n"),
        e: text("e"),
        crv: text("crv"),
        x: text("x"),
        y: text("y"),
    }
}

#[test]
fn the_claims_are_each_checked() {
    let signer = Signer::es256();
    let keys = vec![parse(&signer.jwk("key-1"))];
    let expect = Expect {
        issuer: "https://idp.example",
        client_id: CLIENT_ID,
        nonce: "n-1",
        now: unix_now(),
    };
    let base = good_claims("https://idp.example", "n-1", "Ana@Example.com");
    let check = |claims: &Value| {
        verify_id_token(&jwt(&signer, &good_header(&signer), claims), &keys, &expect)
    };
    let identity = check(&base).expect("a good token");
    assert_eq!(identity.email, "ana@example.com", "lowercased");
    assert_eq!(identity.subject, "subject-ana");
    // A string `email_verified` of "true" is accepted.
    let mut claims = base.clone();
    claims["email_verified"] = json!("true");
    assert!(check(&claims).is_ok());
    // Several audiences with the right azp pass.
    let mut claims = base.clone();
    claims["aud"] = json!([CLIENT_ID, "other"]);
    claims["azp"] = json!(CLIENT_ID);
    assert!(check(&claims).is_ok());
    for (what, change) in [
        ("iss", json!({"iss": "https://other.example"})),
        ("aud", json!({"aud": "other"})),
        ("exp", json!({"exp": unix_now() - 120})),
        ("iat", json!({"iat": unix_now() + 120})),
        ("nonce", json!({"nonce": "n-2"})),
        ("email_verified", json!({"email_verified": false})),
        ("email", json!({"email": ""})),
        ("sub", json!({"sub": ""})),
    ] {
        let mut claims = base.clone();
        for (key, value) in change.as_object().unwrap() {
            claims[key] = value.clone();
        }
        assert!(check(&claims).is_err(), "{what} is checked");
    }
    // Within the 60 second skew an expiry and an issue time still pass.
    let mut claims = base.clone();
    claims["exp"] = json!(unix_now() - 30);
    claims["iat"] = json!(unix_now() + 30);
    assert!(check(&claims).is_ok(), "inside the skew");
    for missing in ["exp", "iat", "nonce", "email", "email_verified"] {
        let mut claims = base.clone();
        claims.as_object_mut().unwrap().remove(missing);
        assert!(check(&claims).is_err(), "{missing} is required");
    }
}

// ---- the configuration ----------------------------------------------------

fn env_of(pairs: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<&'static str, &'static str> = pairs.iter().copied().collect();
    move |name| map.get(name).map(|value| value.to_string())
}

const GOOGLE_PAIR: [(&str, &str); 2] = [
    ("TANDEM_SSO_GOOGLE_CLIENT_ID", "gid.example"),
    (
        "TANDEM_SSO_GOOGLE_CLIENT_SECRET",
        "a-google-test-secret-0000000",
    ),
];

fn run<'a>(token_mode: bool, origin: Option<&'a str>, secrets: &'a [&'a str]) -> SsoRun<'a> {
    SsoRun {
        token_mode,
        public_origin: origin,
        other_secrets: secrets,
    }
}

#[test]
fn the_start_up_check_reads_providers_and_refuses_each_bad_shape_naming_the_variable() {
    let origin = Some("https://board.example");
    let ok = SsoSettings::from_environment(&env_of(&GOOGLE_PAIR), &run(true, origin, &[]));
    assert!(matches!(ok, Ok(Some(_))));
    assert!(
        matches!(
            SsoSettings::from_environment(&env_of(&[]), &run(false, None, &[])),
            Ok(None)
        ),
        "no variable, no provider, and no check of the rest"
    );

    let refuse = |pairs: &[(&'static str, &'static str)], run: SsoRun<'_>| {
        SsoSettings::from_environment(&env_of(pairs), &run).expect_err("refused")
    };
    let line = refuse(
        &[("TANDEM_SSO_GOOGLE_CLIENT_ID", "gid.example")],
        run(true, origin, &[]),
    );
    assert!(
        line.contains("TANDEM_SSO_GOOGLE_CLIENT_SECRET"),
        "half a pair: {line}"
    );
    let line = refuse(
        &[
            ("TANDEM_SSO_OIDC_ISSUER", "https://idp.example"),
            ("TANDEM_SSO_OIDC_CLIENT_ID", "x"),
        ],
        run(true, origin, &[]),
    );
    assert!(line.contains("TANDEM_SSO_OIDC_CLIENT_SECRET"), "{line}");
    let line = refuse(&GOOGLE_PAIR, run(false, origin, &[]));
    assert!(
        line.contains("TANDEM_SSO_GOOGLE_CLIENT_ID") && line.contains("TANDEM_TOKEN"),
        "outside token mode: {line}"
    );
    let line = refuse(&GOOGLE_PAIR, run(true, None, &[]));
    assert!(line.contains("TANDEM_PUBLIC_ORIGIN"), "no origin: {line}");
    let oidc = |issuer: &'static str| {
        [
            ("TANDEM_SSO_OIDC_ISSUER", issuer),
            ("TANDEM_SSO_OIDC_CLIENT_ID", "cid"),
            (
                "TANDEM_SSO_OIDC_CLIENT_SECRET",
                "an-oidc-test-secret-000000000",
            ),
        ]
    };
    for bad in [
        "http://idp.example",
        "ftp://idp.example",
        "idp.example",
        "https://",
        "https://idp.example?x=1",
        "https://u@idp.example",
        "https://idp.example/a b",
        "http://localhostile.example",
        "http://127.0.0.1.example",
        "http://localhost:x",
    ] {
        let line = refuse(&oidc(bad), run(true, origin, &[]));
        assert!(
            line.contains("TANDEM_SSO_OIDC_ISSUER") && (bad.len() < 9 || !line.contains(bad)),
            "{bad}: {line}"
        );
    }
    for fine in [
        "https://idp.example",
        "https://idp.example/realms/main",
        "http://localhost",
        "http://localhost:9000",
        "http://127.0.0.1:9000/x",
    ] {
        assert!(
            SsoSettings::from_environment(&env_of(&oidc(fine)), &run(true, origin, &[])).is_ok(),
            "{fine}"
        );
    }
    let line = refuse(
        &GOOGLE_PAIR,
        run(true, origin, &["a-google-test-secret-0000000"]),
    );
    assert!(
        line.contains("TANDEM_SSO_GOOGLE_CLIENT_SECRET") && !line.contains("a-google-test"),
        "secret equals the token: {line}"
    );
    for days in ["0", "31", "-1", "x", "1.5"] {
        let mut pairs = GOOGLE_PAIR.to_vec();
        pairs.push(("TANDEM_SSO_SESSION_DAYS", days));
        let line = refuse(&pairs, run(true, origin, &[]));
        assert!(line.contains("TANDEM_SSO_SESSION_DAYS"), "{days}: {line}");
    }
    let mut pairs = GOOGLE_PAIR.to_vec();
    pairs.push(("TANDEM_SSO_SESSION_DAYS", "30"));
    assert!(SsoSettings::from_environment(&env_of(&pairs), &run(true, origin, &[])).is_ok());
    // The names of parts 5 and 6 are reserved and read as nothing.
    assert!(matches!(
        SsoSettings::from_environment(
            &env_of(&[
                ("TANDEM_SSO_GITHUB_CLIENT_ID", "x"),
                ("TANDEM_SSO_APPLE_CLIENT_ID", "y")
            ]),
            &run(true, origin, &[])
        ),
        Ok(None)
    ));
    // The client secret never prints.
    let settings = SsoSettings::from_environment(&env_of(&GOOGLE_PAIR), &run(true, origin, &[]))
        .unwrap()
        .unwrap();
    assert!(!format!("{settings:?}").contains("a-google-test-secret"));
    assert!(
        !format!("{:?}", Access::token(7700, TOKEN).with_sso(settings))
            .contains("a-google-test-secret")
    );
}

// ---- the People screen ----------------------------------------------------

fn admin_post(uri: &str, body: &[(&str, &str)], cookie: &str) -> Request<Body> {
    remote_form(
        uri,
        &serde_urlencoded::to_string(body).expect("the form encodes"),
        Some(REMOTE_ORIGIN),
        Some(cookie),
    )
}

/// An admin, signed in through the fake issuer.
async fn signed_in_admin(flow: &Flow) -> String {
    flow.add_admin("ana", "ana@example.com");
    let (status, headers, _) = flow.sign_in("ana@example.com").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    session_cookie_pair(&headers).expect("a session")
}

#[tokio::test]
async fn with_a_provider_an_admin_adds_a_person_by_email_and_no_key_is_shown() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-people-add");
    let cookie = signed_in_admin(&flow).await;

    // The name is left empty and proposed from the email.
    let (status, headers, _) = send_once(
        &flow.app,
        admin_post(
            "/people",
            &[
                ("name", ""),
                ("email", "  Bo.Lee@Example.com "),
                ("role", "member"),
                ("key", "0123456789abcdef0123456789abcdef"),
            ],
            &cookie,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/people/bo-lee?notice=added-sso");
    let (_, _, page) = send(
        &flow.app,
        cookie_get("/people/bo-lee?notice=added-sso", &cookie),
    )
    .await;
    assert!(
        page.contains("They can now sign in with the configured providers."),
        "{page}"
    );
    assert!(page.contains("bo.lee@example.com"), "{page}");
    assert!(
        !page.contains("tdk_") && !page.contains("Reissue sign-in key"),
        "{page}"
    );

    // The added person signs in, and their page lists the provider.
    let (status, headers, _) = flow.sign_in("bo.lee@example.com").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(session_cookie_pair(&headers).is_some());
    let (_, _, page) = send(&flow.app, cookie_get("/people/bo-lee", &cookie)).await;
    assert!(page.contains("Linked sign-ins: 127.0.0.1"), "{page}");

    // The form refuses what it should, each with its own message.
    for (fields, message) in [
        (
            vec![("name", "cy"), ("email", ""), ("role", "member")],
            "Enter their email: it is how they sign in.",
        ),
        (
            vec![("name", "cy"), ("email", "nonsense"), ("role", "member")],
            "Enter an email like name@example.com.",
        ),
        (
            vec![
                ("name", "cy"),
                ("email", "ANA@example.com"),
                ("role", "member"),
            ],
            "Another person already has that email.",
        ),
        (
            vec![("name", ""), ("email", ""), ("role", "member")],
            "Use 1 to 64 lowercase letters, digits or hyphens.",
        ),
    ] {
        let mut body = fields.clone();
        body.push(("key", "fedcba9876543210fedcba9876543210"));
        let (status, _, page) = send_once(&flow.app, admin_post("/people", &body, &cookie)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{fields:?}");
        assert!(page.contains(message), "{fields:?}: {page}");
    }
    assert!(flow.store.member_find("cy").unwrap().is_none());
}

#[tokio::test]
async fn with_a_provider_a_person_with_no_email_cannot_sign_in_yet_and_the_admin_can_add_it() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-people-email");
    let cookie = signed_in_admin(&flow).await;
    flow.store
        .member_add_with_email_by("dee", Role::Member, None, NOW, &AccessActor::owner())
        .unwrap();

    let (_, _, list) = send(&flow.app, cookie_get("/people", &cookie)).await;
    assert!(
        list.contains("Cannot sign in yet: add their email."),
        "{list}"
    );
    let (_, _, page) = send(&flow.app, cookie_get("/people/dee", &cookie)).await;
    assert!(
        page.contains("Cannot sign in yet: add their email."),
        "{page}"
    );

    let (status, headers, _) = send_once(
        &flow.app,
        admin_post(
            "/people/dee/email",
            &[("email", "Dee@Example.com")],
            &cookie,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/people/dee?notice=email-saved");
    let (_, _, page) = send(
        &flow.app,
        cookie_get("/people/dee?notice=email-saved", &cookie),
    )
    .await;
    assert!(page.contains("Email saved."), "{page}");
    assert!(!page.contains("Cannot sign in yet"), "{page}");
    assert_eq!(
        flow.sign_in("dee@example.com").await.0,
        StatusCode::SEE_OTHER
    );

    // A bad or taken email redraws the page with the reason and saves nothing.
    for (email, message) in [
        ("nonsense", "Enter an email like name@example.com."),
        ("ana@example.com", "Another person already has that email."),
    ] {
        let (status, _, page) = send_once(
            &flow.app,
            admin_post("/people/dee/email", &[("email", email)], &cookie),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{email}");
        assert!(page.contains(message), "{email}: {page}");
    }
    assert_eq!(
        flow.store.member_sign_in("dee").unwrap().email.as_deref(),
        Some("dee@example.com")
    );
    // The access record names the event and never the address.
    let (_, _, list) = send(&flow.app, cookie_get("/people", &cookie)).await;
    assert!(list.contains("ana set the email of dee"), "{list}");
    assert!(list.contains("dee signed in through 127.0.0.1"), "{list}");
}

#[tokio::test]
async fn with_a_provider_the_people_screen_issues_no_sign_in_keys() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let flow = Flow::new("sso-people-nokey");
    let cookie = signed_in_admin(&flow).await;
    let (_, _, list) = send(&flow.app, cookie_get("/people", &cookie)).await;
    assert!(!list.contains("Reissue sign-in key"), "{list}");
    assert!(!list.contains("You get a sign-in key"), "{list}");
    let (status, _, _) = send_once(&flow.app, cookie_get("/people/ana/key", &cookie)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = send_once(&flow.app, admin_post("/people/ana/key", &[], &cookie)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn without_a_provider_the_email_is_optional_and_a_key_is_issued_as_before() {
    let _serial = ONE_AT_A_TIME.lock().await;
    let sandbox = Sandbox::new("people-no-provider");
    let store = sandbox.store();
    let app = remote_app(store.clone(), TOKEN);
    let owner = sign_in_with(&app, TOKEN).await;
    let (status, _, body) = send(
        &app,
        admin_post(
            "/people",
            &[
                ("name", "ana"),
                ("email", "ana@example.com"),
                ("role", "admin"),
                ("key", "0123456789abcdef0123456789abcdef"),
            ],
            &owner,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains("tdk_"), "a key is shown: {body}");
    assert_eq!(
        store.member_sign_in("ana").unwrap().email.as_deref(),
        Some("ana@example.com")
    );
    let (_, _, list) = send(&app, cookie_get("/people", &owner)).await;
    assert!(list.contains("Reissue sign-in key"), "{list}");
    assert!(
        !list.contains("Cannot sign in yet"),
        "no provider, no such state: {list}"
    );
}
