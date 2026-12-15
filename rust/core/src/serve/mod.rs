//! `tandem serve`: the one binary's loopback HTTP face (ADR 0046).
//!
//! The board is rendered on the server: askama compiles the templates into the
//! core, htmx swaps the `#board-root` partial, and a vendored `tandem.js`
//! carries the one act htmx cannot, a card drop. Each request resolves one
//! [`Context`] through the router's state, so every route reads and writes
//! through the same store and actor the CLI uses, and a face that serves more
//! than one caller resolves the caller there instead. Every request
//! crosses one access guard layer, so a route cannot opt out by forgetting it.
//! A [`watch`] thread forwards every store revision to the `GET /events`
//! stream, and the shell re-fetches the board on each one.
//!
//! Two seams hold the contract: [`router`] is the in-process HTTP seam the unit
//! tests drive, and the `serve` verb in `rust/cli` is the process seam.

use std::collections::HashMap;
use std::convert::Infallible;
use std::ops::Deref;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use askama::Template;
use axum::extract::rejection::FormRejection;
use axum::extract::{DefaultBodyLimit, Form, FromRequestParts, MatchedPath, Path, Query, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};

use axum::{Extension, Router};
pub use export::ExportCheck;
pub use guard::{Access, normalize_public_origin};
use tokio::sync::broadcast;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

use crate::domain::markdown::{MarkdownBlock, TicketMarkdown};
use crate::domain::text::TextMatch;
use crate::domain::{AddTicket, AssigneeAxis, Board, Edit, SetFields, Status, Ticket, TicketQuery};
use crate::env::Environment;
use crate::notes::{NodeKind, Notes, NotesNode};
use crate::store::{Actor, RevisionWatch, Store};

mod account;
mod assets;
mod board;
mod events;
mod export;
mod guard;
mod labels;
mod login;
mod markdown;
mod mcp;
mod notes;
mod operator;
mod people;
mod project_switch;
mod sheet;
mod tokens;
mod ui_state;
mod update_notice;

pub use update_notice::update_check;

/// How often the watch stats the store's files. Short enough that a face
/// updates before a human notices, and cheap because a tick stats twice and
/// queries nothing unless a file moved.
pub const WATCH_INTERVAL: Duration = Duration::from_millis(40);

/// How often the watch re-reads the revision even when the files look still: a
/// filesystem that reports no mtime or size change must not silence the stream.
pub const WATCH_FALLBACK: Duration = Duration::from_secs(5);

/// The longest wait after a store the watch cannot attach to: refused,
/// unreadable, or readable with no revision row yet.
pub const WATCH_BACKOFF_MAX: Duration = Duration::from_secs(5);

/// One step of the watch's backoff: twice the wait, capped.
fn backoff(wait: Duration) -> Duration {
    (wait * 2).min(WATCH_BACKOFF_MAX)
}

/// The one policy every response carries: the board is its own scripts and
/// styles, the change stream is same-origin, and nothing may frame it.
/// `style-src` keeps `'unsafe-inline'` because `notes.html` indents the tree
/// rows with a per-row `style="padding-left: Npx"`; the indent is data, so a
/// class per depth is not a small change. Inline script stays refused.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; \
     style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; \
     connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; \
     frame-src 'none'; frame-ancestors 'self'";

/// The notice a stale revision draws: the write was not applied, so the human
/// reviews the board that moved instead of overwriting it.
const CONFLICT_NOTICE: &str =
    "The board changed while you were writing. Review the new state and try again.";

/// One serve run's context: the store every route reads, the actor every write
/// records unless the request names its own (`X-Tandem-Agent`), the environment
/// the dispatch reads and the access policy every request crosses. Injected as the router's
/// default state, so a test names a throwaway home without a process.
#[derive(Debug, Clone)]
pub struct SessionContext {
    pub store: Store,
    pub actor: Actor,
    pub environment: Environment,
    /// How a request is let in: the bound port, and the token off loopback.
    pub access: Access,
    /// The export permission check the `/export` route and the shell's control
    /// ask: [`ExportCheck::standard`] in a running serve.
    pub export_check: ExportCheck,
}

impl SessionContext {
    fn board(&self) -> Board {
        Board::with_actor(self.store.clone(), self.actor.clone())
    }

    fn revision(&self) -> i64 {
        self.store.revision().unwrap_or(0)
    }

    /// The vault beside the store's home: one rule, the same one `diagnostics`
    /// and the CLI use, so the server reads the notes the human edits.
    fn notes(&self) -> Notes {
        Notes::new(self.store.home().notes_directory())
    }
}

/// How the router resolves one request's context.
///
/// Local mode is the process's one [`SessionContext`], so resolution is the
/// clone. A face that serves more than one caller resolves the caller and the
/// workspace it may read here, from the request parts, without a handler
/// changing: this trait is the one door the context comes through.
// The rejection is the response the request gets, the shape every axum
// extractor answers a refusal in; a box would only move the error a layer out.
#[allow(clippy::result_large_err)]
pub trait ResolveContext {
    fn resolve(&self, parts: &Parts) -> Result<Context, Response>;
}

#[allow(clippy::result_large_err)]
impl ResolveContext for Arc<SessionContext> {
    /// The context for the principal the guard resolved (ADR 0052). It reads
    /// that principal and builds the actor; it never re-derives the principal
    /// and never reads the store.
    ///
    /// The owner gets the server's own context, or the same one with the actor
    /// `X-Tandem-Agent` names (ADR 0047). A member, by session or by personal
    /// token, is its own actor: the header may be absent or name that member,
    /// and nothing else. The header is validated here, once, and reaches nothing
    /// but the actor: never the environment, so a request cannot move
    /// `TANDEM_HOME`.
    fn resolve(&self, parts: &Parts) -> Result<Context, Response> {
        let mut context = self.resolve_principal(parts)?;
        context.update_dismissed = update_notice::dismissed(&parts.headers, &context.ui_cookie());
        Ok(context)
    }
}

/// The principal half of [`ResolveContext::resolve`]: the context the guard's
/// principal builds, before the request's UI state is read onto it.
#[allow(clippy::result_large_err)]
trait ResolvePrincipal {
    fn resolve_principal(&self, parts: &Parts) -> Result<Context, Response>;
}

#[allow(clippy::result_large_err)]
impl ResolvePrincipal for Arc<SessionContext> {
    fn resolve_principal(&self, parts: &Parts) -> Result<Context, Response> {
        let Some(principal) = parts.extensions.get::<guard::Principal>() else {
            // The guard layer covers every route; reaching a handler without a
            // principal is a wiring fault, never a request to serve.
            tracing::error!("request refused: no principal was resolved");
            return Err(StatusCode::INTERNAL_SERVER_ERROR.into_response());
        };
        let named = match parts.headers.get(ACTOR_HEADER) {
            None => None,
            Some(value) => match value.to_str().ok().filter(|name| valid_actor_name(name)) {
                Some(name) => Some(name),
                None => {
                    return Err(bad_request(
                        "X-Tandem-Agent must be 1 to 64 lowercase letters, digits or hyphens",
                    ));
                }
            },
        };
        match principal {
            guard::Principal::Owner => {
                let Some(name) = named else {
                    return Ok(Context::new(Arc::clone(self), principal));
                };
                let actor = if name == "human" {
                    Actor::Human
                } else {
                    Actor::parse(Some(name))
                };
                Ok(Context::new(
                    Arc::new(SessionContext {
                        actor,
                        ..(**self).clone()
                    }),
                    principal,
                ))
            }
            guard::Principal::MemberSession(member) | guard::Principal::MemberToken(member) => {
                if named.is_some_and(|name| name != member.name) {
                    return Err(guard::refuse(
                        StatusCode::FORBIDDEN,
                        "the actor header does not name this credential's member",
                        "the actor header names someone other than the credential's member",
                    ));
                }
                Ok(Context::new(
                    Arc::new(SessionContext {
                        actor: Actor::Agent(member.name.clone()),
                        ..(**self).clone()
                    }),
                    principal,
                ))
            }
            // The operator never acts as a member and never opens the board.
            guard::Principal::Operator => Err(guard::refuse(
                StatusCode::FORBIDDEN,
                "forbidden",
                "the operator key does not open the board",
            )),
        }
    }
}

/// The request header that names the actor for one request.
const ACTOR_HEADER: &str = "x-tandem-agent";

/// The characters and length an actor header may carry: it lands in mutation
/// rows, assignees and authors, and the board, so it is stored input.
fn valid_actor_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// One request's context. Every handler takes this, never the router's state,
/// so the context is resolved per request and nothing depends on a
/// process-wide one.
#[derive(Debug, Clone)]
pub struct Context {
    session: Arc<SessionContext>,
    principal: guard::Principal,
    /// The release this browser dismissed the update notice for (TAN-970),
    /// read off its cookie when the context resolves; `None` when absent or
    /// damaged.
    update_dismissed: Option<crate::update::Version>,
}

impl Context {
    fn new(session: Arc<SessionContext>, principal: &guard::Principal) -> Self {
        Self {
            session,
            principal: principal.clone(),
            update_dismissed: None,
        }
    }

    /// Who asks to export: how the credential reached the home (a member by
    /// session or token, else how the bind let the request in), and the actor.
    fn export_principal(&self) -> crate::archive::Principal {
        use crate::archive::Access;
        let access = match &self.principal {
            guard::Principal::Owner => self.session.access.export_access(),
            guard::Principal::MemberSession(member) => Access::MemberSession(member.role),
            guard::Principal::MemberToken(member) => Access::MemberToken(member.role),
            guard::Principal::Operator => Access::Operator,
        };
        crate::archive::Principal {
            access,
            actor: self.session.actor.clone(),
        }
    }

    /// Whether the Account page draws the personal tokens section (CUT-41): only
    /// in team mode, and only for a browser session. The page itself leaves the
    /// owner out, who has no tokens. An unreadable store reads as not team mode,
    /// so the section is simply absent.
    fn shows_tokens(&self) -> bool {
        matches!(
            self.principal,
            guard::Principal::Owner | guard::Principal::MemberSession(_)
        ) && self.store.team_mode().unwrap_or(false)
    }

    /// Whether the shell links the Account page (TAN-952): token mode only, for
    /// the owner's browser session and a member's. Loopback has no sign-in, so it
    /// has no account to show; the route still answers there.
    fn shows_account(&self) -> bool {
        self.access.is_token()
            && matches!(
                self.principal,
                guard::Principal::Owner | guard::Principal::MemberSession(_)
            )
    }

    /// Whether the shell links the People screen (CUT-42): team mode only, for an
    /// admin's browser session and the owner's. A solo owner gets no link; the page
    /// still answers by URL, the one bootstrap moment (the first admin is added there).
    fn shows_people(&self) -> bool {
        self.store.team_mode().unwrap_or(false)
            && match &self.principal {
                guard::Principal::Owner => true,
                guard::Principal::MemberSession(member) => member.role == crate::store::Role::Admin,
                guard::Principal::MemberToken(_) | guard::Principal::Operator => false,
            }
    }

    /// Whether the shell may draw the update notice (TAN-970): the owner (on
    /// loopback, `--allow-unauthenticated`, the `TANDEM_TOKEN` holder and the
    /// owner's browser session) and an admin's browser session, the people who
    /// run the server. A member cannot update it, so never a member; a token
    /// and the operator never open the board.
    fn shows_update_notice(&self) -> bool {
        match &self.principal {
            guard::Principal::Owner => true,
            guard::Principal::MemberSession(member) => member.role == crate::store::Role::Admin,
            guard::Principal::MemberToken(_) | guard::Principal::Operator => false,
        }
    }

    /// The update notice the shell draws for this viewer, or `None`.
    fn update_notice(&self) -> Option<crate::update::BoardNotice> {
        if !self.shows_update_notice() {
            return None;
        }
        update_notice::notice(
            self.store.home().directory(),
            &self.environment,
            self.update_dismissed,
        )
    }

    /// Whether an answer about the server hides its absolute paths: a member's,
    /// by session or token. The owner and the operator see the full report.
    fn redacts_paths(&self) -> bool {
        matches!(
            self.principal,
            guard::Principal::MemberSession(_) | guard::Principal::MemberToken(_)
        )
    }

    /// The prefix of the UI-state cookies this serve reads and the page writes.
    fn ui_cookie(&self) -> String {
        ui_state::prefix(self.access.port())
    }

    /// Whether this viewer may export: the shell draws its control only then.
    fn may_export(&self) -> bool {
        self.session
            .export_check
            .allows(&self.export_principal())
            .is_ok()
    }

    /// Who the record names for an act this request makes: a member by their
    /// name and credential, the operator, else the owner. Never from a header.
    fn access_actor(&self) -> crate::store::AccessActor {
        match &self.principal {
            guard::Principal::Owner => crate::store::AccessActor::owner(),
            guard::Principal::MemberSession(member) => {
                crate::store::AccessActor::member_session(&member.name)
            }
            guard::Principal::MemberToken(member) => {
                crate::store::AccessActor::member_token(&member.name)
            }
            guard::Principal::Operator => crate::store::AccessActor::operator(),
        }
    }
}

impl Deref for Context {
    type Target = SessionContext;

    fn deref(&self) -> &SessionContext {
        &self.session
    }
}

impl<S> FromRequestParts<S> for Context
where
    S: ResolveContext + Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        state.resolve(parts)
    }
}

/// The in-process HTTP seam: the board routes over `context`.
pub fn router(context: SessionContext) -> Router {
    let (changes, _) = broadcast::channel(64);
    router_with(context, changes)
}

/// The router over an existing change channel, so the `serve` verb runs the
/// watcher on the same broadcast every connected stream listens to.
pub fn router_with(context: SessionContext, changes: broadcast::Sender<i64>) -> Router {
    let access = context.access.clone();
    let store = context.store.clone();
    // The vault follows the board (TAN-531): every project and label has its
    // folder once serve is up. Idempotent; it moves and deletes nothing.
    crate::rpc::reconcile_vault(&store, &context.actor);
    if access.is_token()
        && let Err(error) = store.browser_sessions_sweep(crate::store::unix_now())
    {
        tracing::warn!(error = ?error, "the expired browser sessions could not be swept");
    }
    layered(routes(), changes, access, store).with_state(Arc::new(context))
}

/// Every route the loopback face serves, before its layers and its state. One
/// table: the layers below cover everything added to it, so a route added here
/// is guarded by construction and cannot be served without the write guard.
fn routes() -> Router<Arc<SessionContext>> {
    Router::new()
        .route("/", get(board::root_page))
        .route("/board", get(board::board_page))
        .route("/events", get(events::events))
        .route("/export", get(export::export))
        .route("/health", get(mcp::health))
        .route("/login", get(login::login_page_get).post(login::login_post))
        .route(
            "/login/owner",
            get(login::owner_link_get).post(login::owner_link_post),
        )
        .route("/logout", post(login::logout_post))
        .route("/mcp", post(mcp::mcp_post))
        .route("/static/{*path}", get(assets::static_asset))
        .route("/tickets", post(board::add_ticket))
        .route("/tickets/{id}", get(sheet::ticket_page))
        .route("/tickets/{id}/field", post(sheet::save_field))
        .route("/tickets/{id}/status", post(board::move_ticket))
        .route("/tickets/{id}/comments", post(sheet::add_comment))
        .route("/account", get(account::page))
        .route("/tokens", get(tokens::list).post(tokens::create))
        .route(
            "/tokens/{id}/revoke",
            get(tokens::revoke_confirm).post(tokens::revoke),
        )
        .route("/people", get(people::list).post(people::add))
        .route("/people/{name}", get(people::detail))
        .route(
            "/people/{name}/key",
            get(people::key_confirm).post(people::key_reissue),
        )
        .route("/people/{name}/role", post(people::set_role))
        .route(
            "/people/{name}/remove",
            get(people::remove_confirm).post(people::remove),
        )
        .route(
            "/people/{name}/tokens/{id}/revoke",
            get(people::token_confirm).post(people::token_revoke),
        )
        .route("/labels", get(labels::list).post(labels::add_label))
        .route("/labels/{name}/rename", post(labels::rename_label))
        .route(
            "/labels/{name}/delete",
            get(labels::delete_confirm).post(labels::delete_label),
        )
        .route("/operator/v1/members/count", get(operator::count))
        .route("/operator/v1/members", post(operator::add))
        .route(
            "/operator/v1/members/{name}",
            axum::routing::patch(operator::set_role).delete(operator::remove),
        )
        .route("/update-notice/dismiss", post(update_notice::dismiss))
        .route("/notes", get(notes::notes_page))
        .route("/notes/graph", get(notes::note_graph_page))
        .route("/notes/graph.json", get(notes::note_graph))
        .route("/notes/targets", get(notes::note_targets))
        .route("/notes/view", get(notes::note_view))
        .route("/notes/edit", get(notes::note_edit))
        .route("/notes/open", get(notes::note_open))
        .route("/notes/concept", get(notes::note_concept))
        .route("/notes/preview", post(notes::note_preview))
        .route("/notes/save", post(notes::note_save))
        .route("/notes/create", post(notes::note_create))
        .route("/notes/create-folder", post(notes::note_create_folder))
        .route("/notes/daily", post(notes::note_daily))
        .route("/notes/new", post(notes::note_new))
        .route("/notes/move", post(notes::note_move))
        .route("/notes/rename", post(notes::note_rename))
        .route("/notes/delete", post(notes::note_delete))
        .route("/notes/restore", post(notes::note_restore))
}

/// The layers every route carries: the access guard, the body ceiling, the
/// change channel the events stream reads and the security headers. The request line is the outermost
/// layer, so it sees every response the stack writes, the guard's refusals and
/// the body ceiling's included.
fn layered(
    router: Router<Arc<SessionContext>>,
    changes: broadcast::Sender<i64>,
    access: Access,
    store: Store,
) -> Router<Arc<SessionContext>> {
    router
        .layer(middleware::from_fn(guard::access_guard))
        .layer(Extension(access))
        .layer(Extension(store))
        .layer(Extension(login::LoginThrottle::new()))
        .layer(Extension(tokens::TokenKeys::default()))
        .layer(DefaultBodyLimit::max(crate::rpc::MAX_FRAME))
        .layer(Extension(changes))
        .layer(middleware::from_fn(security_headers))
        .layer(middleware::from_fn(request_log))
}

/// A request slower than this logs a `slow` warning after its request line:
/// the cheapest signal that the store has outgrown the whole-board reads.
const SLOW_REQUEST: Duration = Duration::from_millis(500);

/// What every answer carries, whatever its type or status: the guard's
/// refusals, the 404, assets and the stream included, so a route added later
/// cannot forget them. The CSP and `Cache-Control` are set only when the
/// response has none of its own (assets name their own cache policy).
async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        "cross-origin-opener-policy",
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    if !headers.contains_key(header::CONTENT_SECURITY_POLICY) {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CONTENT_SECURITY_POLICY),
        );
    }
    if !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

/// One request line per request, written when the response is built, so the
/// status is the one the client got. Identifiers only: the route template (the
/// raw path when no route matched), never the query string or a header.
/// `/static/*` and `/events` answer at `debug` when they succeed; a 4xx is a
/// `warn` and a 5xx an `error`, whatever the route.
async fn request_log(request: Request, next: Next) -> Response {
    let started = Instant::now();
    let method = request.method().clone();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|matched| matched.as_str().to_string())
        .unwrap_or_else(|| request.uri().path().to_string());
    let response = next.run(request).await;
    log_request(
        &method,
        &route,
        response.status().as_u16(),
        started.elapsed(),
        SLOW_REQUEST,
    );
    response
}

/// The request line, and a `slow` warning when `latency` passes `slow`. The
/// event stream is open-ended and `/health` is a probe, so neither is ever
/// slow; `/mcp` is, since every agent session shares this server.
fn log_request(method: &Method, route: &str, status: u16, latency: Duration, slow: Duration) {
    let latency_ms = u64::try_from(latency.as_millis()).unwrap_or(u64::MAX);
    let quiet = *method == Method::GET && (route.starts_with("/static/") || route == "/events");
    if status >= 500 {
        tracing::error!(method = %method, route = ?route, status, latency_ms, "request");
    } else if status >= 400 {
        tracing::warn!(method = %method, route = ?route, status, latency_ms, "request");
    } else if quiet {
        tracing::debug!(method = %method, route = ?route, status, latency_ms, "request");
    } else {
        tracing::info!(method = %method, route = ?route, status, latency_ms, "request");
    }
    if latency > slow && route != "/events" && route != guard::HEALTH_ROUTE {
        tracing::warn!(method = %method, route = ?route, latency_ms, "slow request");
    }
}

/// The store watch: one read-only connection, a 40 ms stat and a 5 s fallback,
/// and a broadcast per revision that moves. The thread logs transitions only,
/// never a tick: an attach, a failure, a loss and a recovery each log once.
pub fn watch(
    store: Store,
    changes: broadcast::Sender<i64>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    // The spawner's dispatcher is captured here, so the thread's events reach
    // the subscriber the caller installed: the global default in `serve`, a
    // test's captured one in the seam tests.
    let dispatch = tracing::dispatcher::get_default(|dispatch| dispatch.clone());
    thread::spawn(move || {
        tracing::dispatcher::with_default(&dispatch, || run_watch(store, changes, stop))
    })
}

fn run_watch(store: Store, changes: broadcast::Sender<i64>, stop: Arc<AtomicBool>) {
    // One read-only connection, reused: an idle server stats twice a tick and
    // queries nothing, not an open and a close. The watch waits for the store
    // to exist and for its one-time WAL switch (`Store::watch`).
    // `seen` is whether the store was ever attached, so the first attach logs
    // as `attached` and a later one as `reattached`; `lost` is whether the last
    // report was a failure, so a run of failures logs once.
    let mut seen = false;
    let mut lost = false;
    let mut watch: Option<RevisionWatch> = match store.watch() {
        Ok(Some(found)) => {
            tracing::info!("store watch attached");
            seen = true;
            Some(found)
        }
        Ok(None) => None,
        Err(error) => {
            tracing::warn!(error = ?error, "store watch failed; backing off");
            lost = true;
            None
        }
    };
    let mut last = watch
        .as_ref()
        .and_then(|watch| watch.revision().ok())
        .unwrap_or(0);
    let mut files = store.watch_files();
    let mut last_read = Instant::now();
    let mut wait = WATCH_INTERVAL;
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(wait);
        let mut force_read = false;
        if watch.is_none() {
            match store.watch() {
                Ok(Some(found)) => {
                    if lost {
                        tracing::info!("store watch reattached");
                    } else if !seen {
                        tracing::info!("store watch attached");
                    }
                    seen = true;
                    lost = false;
                    watch = Some(found);
                    wait = WATCH_INTERVAL;
                    force_read = true;
                }
                // No store yet: keep the normal cadence. A store that
                // exists but carries no revision row is a pre-v4 file,
                // opened on every attempt, so it backs off like a refusal
                // until the first write migrates it.
                Ok(None) => {
                    wait = if store.exists() {
                        backoff(wait)
                    } else {
                        WATCH_INTERVAL
                    };
                    continue;
                }
                Err(error) => {
                    if !lost {
                        tracing::warn!(error = ?error, "store watch failed; backing off");
                    }
                    lost = true;
                    wait = backoff(wait);
                    continue;
                }
            }
        }
        let Some(current) = watch.as_ref() else {
            continue;
        };
        let now_files = store.watch_files();
        let files_moved = now_files != files;
        let fallback_due = last_read.elapsed() >= WATCH_FALLBACK;
        if !force_read && !files_moved && !fallback_due {
            continue;
        }
        let revision = match current.revision() {
            Ok(revision) => revision,
            Err(error) => {
                // The connection is unusable (the store was replaced or
                // removed): drop it and reopen with the backoff.
                if !lost {
                    tracing::warn!(error = ?error, "store watch lost its connection; reattaching");
                }
                lost = true;
                watch = None;
                wait = backoff(wait);
                continue;
            }
        };
        last_read = Instant::now();
        // A reattach always reports: the file it opened may be a restored one
        // whose revision happens to equal the last one broadcast (a restore
        // to the revision before the latest write, then a write the watch had
        // not yet seen), and that number now names a different board.
        if revision == last && !force_read {
            // A tick can land mid-commit: the WAL grows before COMMIT
            // moves the revision, so a file move with no revision move is
            // a write in flight, not noise. Keep the old baseline so the
            // next tick retries once the commit has landed.
            continue;
        }
        files = now_files;
        last = revision;
        tracing::debug!(revision, "store revision broadcast");
        // No receiver is not an error: the next reader subscribes afresh
        // and the SSE route sends it the current revision on connect.
        let _ = changes.send(revision);
    }
}
// MARK: - The board's filters

/// One board request's filters, parsed from a GET query or a POST form. The
/// raw strings are kept for the hidden inputs a write form carries back.
#[derive(Clone)]
struct Filters {
    project: String,
    /// The checked labels: none is any label, `" "` the unnamed default area,
    /// anything else a name. A ticket matches when it carries any of them.
    labels: Vec<String>,
    /// `""` is any assignee, `" "` the unassigned, anything else a name.
    assignee: String,
    text: String,
    selected: Option<String>,
    /// `done=all` draws every done ticket; anything else is the collapsed
    /// default of six compact rows (TAN-994).
    done_all: bool,
}

impl Filters {
    fn parse(pairs: &[(String, String)]) -> Self {
        // A repeated key keeps its last value, as the map the handlers read did;
        // only `label` keeps every value.
        let params: HashMap<&str, &String> = pairs
            .iter()
            .map(|(key, value)| (key.as_str(), value))
            .collect();
        let project = params
            .get("project")
            .map(|value| value.trim().to_string())
            .unwrap_or_default();
        let mut labels: Vec<String> = Vec::new();
        for (key, value) in pairs {
            // An empty `label=` (an old hidden input) means none.
            if key == "label" && !value.is_empty() && !labels.contains(value) {
                labels.push(value.clone());
            }
        }
        let assignee = params
            .get("assignee")
            .map(|value| (*value).clone())
            .unwrap_or_default();
        let text = params
            .get("text")
            .map(|value| (*value).clone())
            .unwrap_or_default();
        let selected = params
            .get("selected")
            .filter(|value| !value.is_empty())
            .map(|value| (*value).clone());
        let done_all = params
            .get("done")
            .is_some_and(|value| value.as_str() == "all");
        Self {
            project,
            labels,
            assignee,
            text,
            selected,
            done_all,
        }
    }

    /// The board filters a sheet's write form carries back. They are named with
    /// a `board_` prefix because the same form carries the ticket's own fields:
    /// its `assignee` and `label` mean the ticket's, and reading them as the
    /// board's would redraw the board behind narrowed to this very ticket.
    fn parse_board_fields(pairs: &[(String, String)]) -> Self {
        let board: Vec<(String, String)> = pairs
            .iter()
            .filter_map(|(key, value)| {
                key.strip_prefix("board_")
                    .map(|key| (key.to_string(), value.clone()))
            })
            .collect();
        Self::parse(&board)
    }

    /// Whether a ticket's label passes: any checked label, or no label with
    /// "No label" checked. Nothing checked passes every ticket.
    fn label_matches(&self, label: Option<&str>) -> bool {
        self.labels.is_empty()
            || self.labels.iter().any(|checked| match label {
                None => checked == " ",
                Some(name) => checked == name,
            })
    }

    fn assignee_axis(&self) -> AssigneeAxis {
        match self.assignee.as_str() {
            "" => AssigneeAxis::Any,
            " " => AssigneeAxis::Unassigned,
            name => AssigneeAxis::Named(name.to_string()),
        }
    }

    /// The filters as a query string, so a link that opens a sheet or lands
    /// back on the board carries them.
    fn query(&self) -> String {
        let mut pairs: Vec<(&str, String)> = vec![("project", self.project.clone())];
        pairs.extend(self.labels.iter().map(|label| ("label", label.clone())));
        pairs.extend([
            ("assignee", self.assignee.clone()),
            ("text", self.text.clone()),
        ]);
        if let Some(selected) = &self.selected {
            pairs.push(("selected", selected.clone()));
        }
        if self.done_all {
            pairs.push(("done", "all".to_string()));
        }
        serde_urlencoded::to_string(&pairs).unwrap_or_default()
    }

    /// The URL this view is fetched from, so a conflict's dismiss and the SSE
    /// re-fetch keep the filters the human set.
    fn url(&self) -> String {
        format!("/board?{}", self.query())
    }

    /// The board URL with the Done column expanded or collapsed.
    fn url_with_done(&self, all: bool) -> String {
        let mut other = self.clone();
        other.done_all = all;
        other.url()
    }
}

impl Default for Filters {
    fn default() -> Self {
        Self::parse(&[])
    }
}

/// The key/value pairs of a request, repeats kept, for `Filters` and the
/// checked labels.
type Pairs = Vec<(String, String)>;

/// The pairs as one map: a repeated key keeps its last value.
fn pairs_map(pairs: &[(String, String)]) -> HashMap<String, String> {
    pairs.iter().cloned().collect()
}

fn field<'a>(params: &'a HashMap<String, String>, key: &str) -> &'a str {
    params.get(key).map(String::as_str).unwrap_or("")
}
#[derive(Template)]
#[template(path = "shell.html")]
struct PageView {
    /// The hashed URL of each asset the shell links.
    assets: assets::Urls,
    /// The face template's own output, already HTML: the shell embeds it
    /// rather than escaping it a second time.
    body: askama::filters::Safe<String>,
    /// Whether the page opens the change stream. A page that draws the ticket
    /// sheet does not: the stream pauses until the sheet closes, so a store
    /// change cannot re-draw the form under the human's cursor.
    stream: bool,
    /// Whether the header carries a Sign out control: token mode only.
    sign_out: bool,
    /// Whether the header menu offers the workspace export: only when the
    /// export permission check allows the viewer.
    export: bool,
    /// Whether the header menu links the Account page (TAN-952): token mode only,
    /// for a member's browser session and for the owner's.
    account: bool,
    /// Whether the header menu links the People screen (CUT-42): team mode only,
    /// for an admin's browser session and for the owner's.
    people: bool,
    /// The prefix of this serve's UI-state cookies, `tandem_<port>_`, on
    /// `<html data-ui-cookie>` so the page's script never guesses it.
    ui_cookie: String,
    /// The project switcher and face tabs: the board and notes faces only.
    switcher: Option<project_switch::Switcher>,
    /// The Notes face is drawn: its tab is the current one. The Notes face
    /// carries no switcher, so the shell cannot tell from `switcher`.
    notes_face: bool,
    /// The header's newer-release notice (TAN-970), for the owner and admins.
    update_notice: Option<crate::update::BoardNotice>,
}

impl PageView {
    /// The release that drew the page, on `<html data-version>`: the stamp a
    /// release build carries, the crate version on a dev build, the same
    /// reader as `tandem --version` (COR-19).
    fn version(&self) -> &'static str {
        crate::release_version()
    }

    /// The source the footer links: the tag of the release that drew the page,
    /// or the repository root on a dev build (TAN-860).
    fn source(&self) -> String {
        source_url(env!("CARGO_PKG_REPOSITORY"), option_env!("TANDEM_VERSION"))
    }
}

/// Where the footer's Source link points (AGPL-3.0 section 13): the release
/// tag under `repository` when the binary carries a release stamp, else the
/// repository root. A trailing slash on `repository` does not double.
pub(crate) fn source_url(repository: &str, stamp: Option<&str>) -> String {
    let repository = repository.trim_end_matches('/');
    match stamp {
        Some(version) => format!("{repository}/tree/v{version}"),
        None => repository.to_string(),
    }
}
fn is_partial(headers: &HeaderMap) -> bool {
    headers.get("hx-request").is_some()
}

fn html_response(html: String, status: StatusCode) -> Response {
    (status, Html(html)).into_response()
}
fn bad_request(message: &str) -> Response {
    tracing::warn!(error = ?message, "request refused");
    (StatusCode::BAD_REQUEST, format!("{message}\n")).into_response()
}
/// A parsed `expected_revision`: the revision the form was drawn from. A
/// missing or unreadable one is a refusal, never a silent overwrite.
fn expected_revision(params: &HashMap<String, String>) -> Result<i64, String> {
    field(params, "expected_revision")
        .trim()
        .parse::<i64>()
        .map_err(|_| "expected_revision is missing or not a number".to_string())
}
fn form_params(
    form: Result<Form<HashMap<String, String>>, FormRejection>,
) -> Option<HashMap<String, String>> {
    match form {
        Ok(Form(params)) => Some(params),
        Err(_) => None,
    }
}
#[cfg(test)]
mod tests;
