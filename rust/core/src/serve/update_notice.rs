//! The board's newer-release notice (TAN-970): the serve's once-a-day check,
//! the per-browser dismissal and the route that writes it.
//!
//! The serve is a face over `crate::update`: the lookup, the cache and the
//! decision live there and are shared with the CLI, so a CLI check feeds the
//! board and the serve never fetches while the cache is fresh. The page reads
//! the small cache file on each full render, so a check that lands reaches the
//! next page load without a restart. The dismissal is UI state in the TAN-880
//! cookie `tandem_<port>_update-dismissed`, drawn on the first paint.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use axum::extract::Form;
use axum::extract::rejection::FormRejection;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use super::guard::{OriginCheck, OriginRoute};
use super::{Context, bad_request, form_params, is_partial, ui_state};
use crate::env::Environment;
use crate::update::{self, BoardNotice, Version};

/// The UI-state name of the dismissal cookie.
const DISMISSED_STATE: &str = "update-dismissed";

/// How long the check sleeps between looks at the cache. The cache decides
/// whether a lookup is due, so this only bounds how late after the day turns
/// the next one runs.
const LOOK_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// Whether `TANDEM_NO_UPDATE_CHECK` is set in the serve's environment.
fn opted_out(environment: &Environment) -> bool {
    update::opted_out(
        environment
            .get(update::NO_CHECK_VARIABLE)
            .map(String::as_str),
    )
}

/// The release this browser dismissed, off its cookie. A damaged value, or one
/// that is not `X.Y.Z`, reads as absent, so the notice shows.
pub(super) fn dismissed(headers: &HeaderMap, prefix: &str) -> Option<Version> {
    let text: String = ui_state::read(headers, prefix, DISMISSED_STATE)?;
    Version::parse(&text)
}

/// The notice for a full page: the cache in `home`, the version serving the
/// page, the opt-out and the dismissal. The caller has already decided the
/// viewer may see it.
pub(super) fn notice(
    home: &Path,
    environment: &Environment,
    dismissed: Option<Version>,
) -> Option<BoardNotice> {
    let opted_out = opted_out(environment);
    if opted_out {
        return None;
    }
    let base = update::base_url(
        environment
            .get(update::BASE_URL_VARIABLE)
            .map(String::as_str),
    );
    update::board_notice(
        update::read_cache(home).as_ref(),
        update::running()?,
        opted_out,
        dismissed,
        &base,
    )
}

/// `POST /update-notice/dismiss`: remember in this browser that `version` was
/// dismissed. Only a viewer who sees the notice may (`403` otherwise), the
/// guard has already held it to the same-origin form rule, and a version that
/// is not `X.Y.Z` is refused (`400`). htmx gets an empty `200`, so the chip
/// swaps out in place; a plain form gets a `303` back to the page it came from.
pub(super) async fn dismiss(
    context: Context,
    headers: HeaderMap,
    form: Result<Form<HashMap<String, String>>, FormRejection>,
) -> Response {
    if !context.shows_update_notice() {
        return super::guard::refuse(
            StatusCode::FORBIDDEN,
            "only the owner and admins see the update notice",
            "a member asked to dismiss the update notice",
        );
    }
    let Some(version) = form_params(form)
        .as_ref()
        .and_then(|params| params.get("version"))
        .and_then(|text| Version::parse(text.trim()))
    else {
        return bad_request("version must be a release, X.Y.Z");
    };
    let Some(cookie) =
        ui_state::set_cookie(&context.ui_cookie(), DISMISSED_STATE, &version.to_string())
    else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut response = if is_partial(&headers) {
        StatusCode::OK.into_response()
    } else {
        let target = back_to(&context, &headers);
        match HeaderValue::from_str(&target) {
            Ok(location) => (StatusCode::SEE_OTHER, [(header::LOCATION, location)]).into_response(),
            Err(_) => (
                StatusCode::SEE_OTHER,
                [(header::LOCATION, HeaderValue::from_static("/board"))],
            )
                .into_response(),
        }
    };
    response.headers_mut().append(header::SET_COOKIE, cookie);
    response
}

/// Where a plain form's dismiss lands: the `Referer`'s path when that page is
/// this serve's own by the guard's form origin rule, else the board.
fn back_to(context: &Context, headers: &HeaderMap) -> String {
    let fallback = || "/board".to_string();
    let Some(referer) = headers
        .get(header::REFERER)
        .and_then(|value| value.to_str().ok())
    else {
        return fallback();
    };
    let Some((scheme, rest)) = referer.split_once("://") else {
        return fallback();
    };
    let (authority, path) = rest.find('/').map_or((rest, "/"), |at| rest.split_at(at));
    let Ok(origin) = HeaderValue::from_str(&format!("{scheme}://{authority}")) else {
        return fallback();
    };
    let mut probe = HeaderMap::new();
    probe.insert(header::ORIGIN, origin);
    if let Some(host) = headers.get(header::HOST) {
        probe.insert(header::HOST, host.clone());
    }
    if context.access.origin_check(&probe, OriginRoute::Form) != OriginCheck::Matches {
        return fallback();
    }
    let path = path.split('#').next().unwrap_or("/");
    super::guard::return_target(path)
}

/// The serve's background check (TAN-970): one thread, started once, that looks
/// at the shared cache hourly and runs the lookup when [`update::check_due`]
/// says so. Never on a request path. A build from source (no release stamp)
/// and `TANDEM_NO_UPDATE_CHECK` start nothing. Every failure is swallowed: the
/// lookup stamps its attempt, so a failed one waits its day too.
pub fn update_check(home: PathBuf, environment: &Environment) -> Option<JoinHandle<()>> {
    if opted_out(environment) {
        return None;
    }
    update::stamped()?;
    let base = update::base_url(
        environment
            .get(update::BASE_URL_VARIABLE)
            .map(String::as_str),
    );
    let dispatch = tracing::dispatcher::get_default(|dispatch| dispatch.clone());
    Some(thread::spawn(move || {
        tracing::dispatcher::with_default(&dispatch, || {
            loop {
                let now = crate::store::unix_now();
                if update::check_due(update::read_cache(&home).as_ref(), now) {
                    match update::refresh(&home, &base, update::CHECK_TIMEOUT, now) {
                        Ok(()) => tracing::debug!("the release check answered"),
                        Err(error) => tracing::debug!(error = %error, "the release check failed"),
                    }
                }
                thread::sleep(LOOK_INTERVAL);
            }
        })
    }))
}
