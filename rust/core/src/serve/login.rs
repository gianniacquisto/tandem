//! The browser sign-in (ADR 0049): `/login`, `/logout`, and the throttle on a
//! wrong token. All of it exists in token mode only; every other mode answers
//! `404`, because there is nothing to sign in to.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;

use super::guard::{self, Session};
use super::*;
use crate::store::{
    CredentialKind, Member, SESSION_IDLE_SECONDS, Store, credential_kind, owner_link_shape,
    unix_now,
};

/// How long a wrong token waits before it is answered.
#[cfg(not(test))]
const WRONG_TOKEN_DELAY: Duration = Duration::from_secs(1);
#[cfg(test)]
const WRONG_TOKEN_DELAY: Duration = Duration::from_millis(600);

/// How many wrong tokens may wait at once; the excess is turned away with `429`.
/// Global, not per address: the peer is the proxy and `X-Forwarded-For` is
/// untrusted until the public origin setting (CUT-37) says otherwise.
const WRONG_TOKENS_AT_ONCE: usize = 4;

const WRONG_TOKEN: &str = "That token was not accepted.";
const TRY_AGAIN: &str = "Too many attempts at once. Try again in a moment.";
const SIGN_IN_FAILED: &str = "Signing in failed on the server. Try again in a moment.";
const SIGNED_OUT: &str = "You are signed out.";
const REMOVED: &str = "You were removed from this workspace.";
const ROLE_CHANGED: &str = "Your role changed. Sign in again to continue.";
const COOKIE_NOT_KEPT: &str = "You signed in, but this browser did not keep the sign-in. \
It keeps it only over HTTPS or at localhost: open the board at its https:// address, \
or at http://localhost on the machine that runs it.";

/// The query flag a right credential's redirect carries. The browser comes back
/// to the login page with it: holding a session, it goes on to its target; with
/// none, the cookie was dropped (plain http at an address that is not
/// localhost drops a `Secure` cookie) and the page says so, instead of a login
/// that silently lands on itself.
const SIGNED_IN_FLAG: &str = "signed-in";

/// The shared wait list for wrong tokens.
#[derive(Debug, Clone)]
pub(super) struct LoginThrottle(Arc<Semaphore>);

impl LoginThrottle {
    pub(super) fn new() -> Self {
        Self(Arc::new(Semaphore::new(WRONG_TOKENS_AT_ONCE)))
    }

    /// A wrong credential waits its turn: `true` once it has waited, `false`
    /// when too many already wait and it is turned away at once. A right one
    /// never comes here, so it is never delayed.
    pub(super) async fn wrong_attempt(&self) -> bool {
        let Ok(permit) = self.0.clone().try_acquire_owned() else {
            return false;
        };
        tokio::time::sleep(WRONG_TOKEN_DELAY).await;
        drop(permit);
        true
    }
}

#[derive(Template)]
#[template(path = "login.html")]
struct LoginView {
    assets: assets::Urls,
    next: String,
    error: Option<&'static str>,
    notice: Option<&'static str>,
    warning: Option<&'static str>,
    /// The provider tiles; empty draws the token form (ADR 0049).
    tiles: Vec<sso::Tile>,
}

/// The provider tiles this run draws: none with no provider configured.
fn tiles(access: &Access, next: &str) -> Vec<sso::Tile> {
    access.sso().map(|sso| sso.tiles(next)).unwrap_or_default()
}

fn login_page(
    access: &Access,
    next: &str,
    error: Option<&'static str>,
    notice: Option<&'static str>,
    status: StatusCode,
) -> Response {
    let next = guard::return_target(next);
    draw(
        LoginView {
            assets: assets::urls(),
            tiles: tiles(access, &next),
            next,
            error,
            notice,
            warning: None,
        },
        status,
    )
}

/// The login page drawn for a refused single sign-on: the message above the
/// tiles, with the status the refusal calls for.
pub(super) fn refusal_page(
    access: &Access,
    next: &str,
    message: &'static str,
    status: StatusCode,
) -> Response {
    login_page(access, next, Some(message), None, status)
}

fn draw(view: LoginView, status: StatusCode) -> Response {
    let mut response = match view.render() {
        Ok(html) => html_response(html, status),
        Err(error) => {
            tracing::error!(error = ?error, "the login page could not be drawn");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(super) fn see_other(location: &str) -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    let value = HeaderValue::from_str(location).unwrap_or_else(|_| HeaderValue::from_static("/"));
    response.headers_mut().insert(header::LOCATION, value);
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(super) async fn login_page_get(
    Extension(access): Extension<Access>,
    session: Option<Extension<Session>>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if !access.is_token() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let next = field(&params, "next");
    if session.is_some() {
        return see_other(&guard::return_target(next));
    }
    if params.contains_key(SIGNED_IN_FLAG) {
        tracing::warn!("a sign-in was accepted but the browser came back without its cookie");
        return draw(
            LoginView {
                assets: assets::urls(),
                tiles: tiles(&access, &guard::return_target(next)),
                next: guard::return_target(next),
                error: None,
                notice: None,
                warning: Some(COOKIE_NOT_KEPT),
            },
            StatusCode::OK,
        );
    }
    let notice = match field(&params, "notice") {
        "signed-out" => Some(SIGNED_OUT),
        "removed" => Some(REMOVED),
        "role-changed" => Some(ROLE_CHANGED),
        "sso-cancelled" if access.sso().is_some() => Some(sso::CANCELLED),
        _ => None,
    };
    login_page(&access, next, None, notice, StatusCode::OK)
}

pub(super) async fn login_post(
    context: Context,
    Extension(access): Extension<Access>,
    Extension(throttle): Extension<LoginThrottle>,
    session: Option<Extension<Session>>,
    form: Result<Form<HashMap<String, String>>, FormRejection>,
) -> Response {
    // With a provider configured the page is single sign-on only (ADR 0058):
    // there is no token form, so a post to it answers as if it did not exist.
    if !access.is_token() || access.sso().is_some() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(params) = form_params(form) else {
        return login_page(
            &access,
            "/",
            Some(WRONG_TOKEN),
            None,
            StatusCode::BAD_REQUEST,
        );
    };
    let next = field(&params, "next").to_string();
    // The credential is trimmed: a paste from a phone carries a trailing space.
    let presented = field(&params, "password").trim();
    // The owner token, or a member's sign-in key. Never a personal token: it is
    // a different kind and has no way into a browser session.
    let member = if access.token_matches(presented) {
        None
    } else {
        match sign_in_key_member(&context.store, presented).await {
            Some(member) => Some(member),
            None => {
                // A wrong credential waits, a few at a time; a right one never does.
                if !throttle.wrong_attempt().await {
                    tracing::warn!("login refused: too many wrong credentials waiting");
                    return login_page(
                        &access,
                        &next,
                        Some(TRY_AGAIN),
                        None,
                        StatusCode::TOO_MANY_REQUESTS,
                    );
                }
                tracing::warn!("login refused: the credential was not accepted");
                return login_page(
                    &access,
                    &next,
                    Some(WRONG_TOKEN),
                    None,
                    StatusCode::UNAUTHORIZED,
                );
            }
        }
    };

    let replacing = session.map(|Extension(session)| session.digest);
    let id = match open_session(&context.store, &access, member.as_ref(), replacing, None).await {
        Ok(Some(id)) => id,
        // The member was removed between the key check and the write: signed in
        // as nobody, the same answer as a wrong key.
        Ok(None) => {
            if !throttle.wrong_attempt().await {
                return login_page(
                    &access,
                    &next,
                    Some(TRY_AGAIN),
                    None,
                    StatusCode::TOO_MANY_REQUESTS,
                );
            }
            return login_page(
                &access,
                &next,
                Some(WRONG_TOKEN),
                None,
                StatusCode::UNAUTHORIZED,
            );
        }
        Err(SignInFailure::NotTokenMode) => return StatusCode::NOT_FOUND.into_response(),
        Err(SignInFailure::Server) => {
            return login_page(
                &access,
                &next,
                Some(SIGN_IN_FAILED),
                None,
                StatusCode::INTERNAL_SERVER_ERROR,
            );
        }
    };
    tracing::info!("login accepted");
    let mut response = see_other(&cookie_check(&guard::return_target(&next)));
    response.headers_mut().append(
        header::SET_COOKIE,
        guard::session_cookie(&guard::hex(&id), SESSION_IDLE_SECONDS),
    );
    response
}

/// The login page's cookie check for a sign-in bound for `target`.
pub(super) fn cookie_check(target: &str) -> String {
    match serde_urlencoded::to_string([(SIGNED_IN_FLAG, "1"), ("next", target)]) {
        Ok(query) => format!("{}?{query}", guard::LOGIN_ROUTE),
        Err(_) => target.to_string(),
    }
}

/// The member a sign-in key belongs to, when the value is one that is live.
async fn sign_in_key_member(store: &Store, presented: &str) -> Option<Member> {
    if credential_kind(presented) != Some(CredentialKind::SigninKey) {
        return None;
    }
    let store = store.clone();
    let value = presented.to_string();
    match tokio::task::spawn_blocking(move || store.member_by_signin_key(&value)).await {
        Ok(Ok(member)) => member,
        Ok(Err(error)) => {
            tracing::warn!(error = ?error, "the sign-in key lookup failed; the key is refused");
            None
        }
        Err(_) => None,
    }
}

/// Why a session could not be opened.
pub(crate) enum SignInFailure {
    /// Sessions exist in token mode only.
    NotTokenMode,
    /// The random source or the store failed.
    Server,
}

/// Open a browser session and return the id the cookie carries. `member` is the
/// member it belongs to, or `None` for the owner. `ends_at` is the ceiling a
/// provider sign-in carries. `Ok(None)` means the member is not live. The one function that creates a session, so the sign-in a hosted
/// assertion will do (HOS-16) is this call and nothing here verifies it.
pub(crate) async fn open_session(
    store: &Store,
    access: &Access,
    member: Option<&Member>,
    replacing: Option<String>,
    ends_at: Option<i64>,
) -> Result<Option<[u8; 32]>, SignInFailure> {
    let mut id = [0u8; 32];
    if getrandom::fill(&mut id).is_err() {
        tracing::error!("login failed: the system random source is unavailable");
        return Err(SignInFailure::Server);
    }
    let Some(digest) = access.session_digest(&id) else {
        return Err(SignInFailure::NotTokenMode);
    };
    let store = store.clone();
    let name = member.map(|member| member.name.clone());
    let stored = tokio::task::spawn_blocking(move || {
        store.browser_session_open_until(
            &digest,
            replacing.as_deref(),
            unix_now(),
            name.as_deref(),
            ends_at,
        )
    })
    .await;
    match stored {
        Ok(Ok(true)) => Ok(Some(id)),
        Ok(Ok(false)) => Ok(None),
        Ok(Err(error)) => {
            tracing::error!(error = ?error, "login failed: the session could not be stored");
            Err(SignInFailure::Server)
        }
        Err(_) => Err(SignInFailure::Server),
    }
}

#[derive(Template)]
#[template(path = "owner_link.html")]
struct OwnerLinkView {
    assets: assets::Urls,
    failed: bool,
}

fn owner_link_page(failed: bool, status: StatusCode) -> Response {
    let mut response = match (OwnerLinkView {
        assets: assets::urls(),
        failed,
    })
    .render()
    {
        Ok(html) => html_response(html, status),
        Err(error) => {
            tracing::error!(error = ?error, "the owner link page could not be drawn");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    // No referrer policy here: `no-referrer` makes a browser send `Origin: null`
    // on the form post, which the same-origin rule refuses. The fragment never
    // travels in a `Referer` anyway.
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// `GET /login/owner`: the page. The code rides in the URL fragment, which no
/// server sees; the static script moves it into the form. The GET consumes
/// nothing, so a link prefetcher cannot spend the code.
pub(super) async fn owner_link_get(Extension(access): Extension<Access>) -> Response {
    if !access.is_token() {
        return StatusCode::NOT_FOUND.into_response();
    }
    owner_link_page(false, StatusCode::OK)
}

/// `POST /login/owner`: spend the code and open an owner session. The guard has
/// already required a same-origin `Origin`.
pub(super) async fn owner_link_post(
    context: Context,
    Extension(access): Extension<Access>,
    Extension(throttle): Extension<LoginThrottle>,
    session: Option<Extension<Session>>,
    form: Result<Form<HashMap<String, String>>, FormRejection>,
) -> Response {
    if !access.is_token() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let code = form_params(form)
        .map(|params| field(&params, "code").trim().to_string())
        .unwrap_or_default();
    // The shape first: a value of the wrong shape never reaches the store.
    let taken = if owner_link_shape(&code) {
        let store = context.store.clone();
        match tokio::task::spawn_blocking(move || store.owner_link_take(&code, unix_now())).await {
            Ok(Ok(taken)) => taken,
            Ok(Err(error)) => {
                tracing::error!(error = ?error, "the owner link could not be checked");
                return owner_link_page(true, StatusCode::INTERNAL_SERVER_ERROR);
            }
            Err(_) => return owner_link_page(true, StatusCode::INTERNAL_SERVER_ERROR),
        }
    } else {
        false
    };
    if !taken {
        if !throttle.wrong_attempt().await {
            tracing::warn!("owner link refused: too many wrong credentials waiting");
            return owner_link_page(true, StatusCode::TOO_MANY_REQUESTS);
        }
        tracing::warn!("owner link refused: the code was not accepted");
        return owner_link_page(true, StatusCode::UNAUTHORIZED);
    }
    let replacing = session.map(|Extension(session)| session.digest);
    let id = match open_session(&context.store, &access, None, replacing, None).await {
        Ok(Some(id)) => id,
        Ok(None) | Err(SignInFailure::Server) => {
            return owner_link_page(true, StatusCode::INTERNAL_SERVER_ERROR);
        }
        Err(SignInFailure::NotTokenMode) => return StatusCode::NOT_FOUND.into_response(),
    };
    tracing::info!("owner link accepted");
    let mut response = see_other(&cookie_check("/"));
    response.headers_mut().append(
        header::SET_COOKIE,
        guard::session_cookie(&guard::hex(&id), SESSION_IDLE_SECONDS),
    );
    response
}

pub(super) async fn logout_post(
    context: Context,
    Extension(access): Extension<Access>,
    session: Option<Extension<Session>>,
) -> Response {
    if !access.is_token() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Some(Extension(session)) = session {
        let store = context.store.clone();
        let outcome =
            tokio::task::spawn_blocking(move || store.browser_session_close(&session.digest)).await;
        if !matches!(outcome, Ok(Ok(()))) {
            tracing::error!("sign out failed: the session could not be deleted");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "the session could not be ended; try again\n",
            )
                .into_response();
        }
    }
    let mut response = see_other("/login?notice=signed-out");
    response
        .headers_mut()
        .append(header::SET_COOKIE, guard::session_cookie("", 0));
    response
}

/// The login page drawn for `names` as provider tiles, so a test can see the
/// grid of three and four providers before those presets exist.
#[cfg(test)]
pub(super) fn page_for_tiles(names: &[&'static str]) -> String {
    let tiles = names
        .iter()
        .map(|name| sso::Tile {
            name,
            href: format!("/login/sso/{}", name.to_lowercase()),
            logo: "<svg class=\"login__logo\" aria-hidden=\"true\"></svg>",
            logo_only: false,
        })
        .collect();
    LoginView {
        assets: assets::urls(),
        next: "/".to_string(),
        error: None,
        notice: None,
        warning: None,
        tiles,
    }
    .render()
    .expect("the page draws")
}
