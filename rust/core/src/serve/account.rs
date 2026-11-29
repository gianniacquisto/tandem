//! The Account page (TAN-952): who you are, how you signed in, and what your role
//! holds, in one settings-style column.
//!
//! The page is a face over what the guard already resolved: the principal says
//! who asks, the guard's session digest names this browser's session, and the
//! menu's own helpers (`shows_people`, `shows_tokens`, `may_export`) say which
//! sections draw. It holds no second copy of the permission rules and no SQL.
//!
//! **Personal tokens live here.** A member's tokens are listed and made on this
//! page; `/tokens` only redirects, and the create and revoke handlers in
//! [`super::tokens`] redraw this page. A new token is still made and shown once
//! on its own page, never on this one.

use super::guard::{Principal, Session, refuse_access};
use super::tokens::{self, fresh_key};
use super::*;
use crate::store::{MAX_LIVE_TOKENS, Member, Role, TokenInfo, unix_now};

const NOTICE_REVOKED: &str = "Token revoked.";
const NOTICE_ALREADY_REVOKED: &str = "Already revoked.";
const NOTICE_DUPLICATE: &str =
    "That token was already made. If you did not copy it, revoke it and make a new one.";

/// What the page is drawn with besides the person: a notice, and the state of
/// the create row. A failed create redraws the page with the row open, its
/// value kept and its error under the field.
pub(super) struct Draft {
    pub(super) notice: Option<&'static str>,
    pub(super) open: bool,
    pub(super) key: String,
    pub(super) name: String,
    pub(super) field_error: Option<&'static str>,
    pub(super) form_error: Option<&'static str>,
}

impl Draft {
    pub(super) fn clean(notice: Option<&'static str>, open: bool) -> Self {
        Self {
            notice,
            open,
            key: fresh_key(),
            name: String::new(),
            field_error: None,
            form_error: None,
        }
    }
}

struct TokenRow {
    id: i64,
    label: String,
    created: String,
    last_used: String,
}

impl From<&TokenInfo> for TokenRow {
    fn from(token: &TokenInfo) -> Self {
        Self {
            id: token.id,
            label: token.label.clone(),
            created: tokens::date(token.created_at),
            last_used: token
                .last_used_at
                .map_or_else(|| "never".to_string(), tokens::date),
        }
    }
}

struct SessionTimes {
    signed_in: String,
    last_active: String,
}

struct TokensSection {
    rows: Vec<TokenRow>,
    at_limit: bool,
    open: bool,
    key: String,
    name: String,
    field_error: Option<&'static str>,
    form_error: Option<&'static str>,
}

struct WorkspaceSection {
    /// The member count, where the People row draws.
    people: Option<usize>,
    export: bool,
    owner_link: bool,
}

#[derive(Template)]
#[template(path = "account.html")]
struct AccountView {
    title: String,
    subtitle: &'static str,
    notice: Option<&'static str>,
    signed_in_with: &'static str,
    session: Option<SessionTimes>,
    tokens: Option<TokensSection>,
    workspace: Option<WorkspaceSection>,
}

/// The one read of the principal this page branches on.
fn identity(context: &Context) -> Option<(String, &'static str, &'static str)> {
    match &context.principal {
        Principal::Owner => Some((
            "Owner".to_string(),
            "Holds the server",
            if context.access.is_token() {
                "Owner session"
            } else {
                "No sign-in"
            },
        )),
        Principal::MemberSession(member) => Some((
            member.name.clone(),
            match member.role {
                Role::Admin => "Admin",
                Role::Member => "Member",
            },
            // With a provider configured a new member session comes from it; a
            // key session opened before then ends on its own (ADR 0058).
            if context.access.sso().is_some() {
                "Single sign-on"
            } else {
                "Sign-in key"
            },
        )),
        Principal::MemberToken(_) | Principal::Operator => None,
    }
}

async fn session_times(context: &Context, session: Option<&Session>) -> Option<SessionTimes> {
    let digest = session?.digest.clone();
    let store = context.store.clone();
    match tokio::task::spawn_blocking(move || store.browser_session_times(&digest, unix_now()))
        .await
    {
        Ok(Ok(Some((created, last_used)))) => Some(SessionTimes {
            signed_in: people::stamp(created),
            last_active: people::stamp(last_used),
        }),
        Ok(Ok(None)) | Err(_) => None,
        Ok(Err(error)) => {
            tracing::error!(error = ?error, "the session times could not be read");
            None
        }
    }
}

async fn member_count(context: &Context) -> Option<usize> {
    let store = context.store.clone();
    match tokio::task::spawn_blocking(move || store.members()).await {
        Ok(Ok(members)) => Some(members.len()),
        Ok(Err(error)) => {
            tracing::error!(error = ?error, "the member count could not be read");
            None
        }
        Err(_) => None,
    }
}

async fn token_rows(context: &Context, member: &Member) -> Option<Vec<TokenRow>> {
    let tokens = tokens::live_tokens(context, member).await?;
    Some(
        tokens
            .iter()
            .filter(|token| token.revoked_at.is_none())
            .map(TokenRow::from)
            .collect(),
    )
}

/// Draw the page for whoever asks. `session` is the guard's digest for this
/// browser, read for its two times and never drawn.
pub(super) async fn draw(
    context: &Context,
    session: Option<&Session>,
    draft: Draft,
    status: StatusCode,
) -> Response {
    let Some((title, subtitle, signed_in_with)) = identity(context) else {
        return refuse_access("/account", "only a browser session has an account");
    };
    let session = session_times(context, session).await;

    let tokens = match &context.principal {
        Principal::MemberSession(member) if context.shows_tokens() => {
            let Some(rows) = token_rows(context, member).await else {
                return tokens::plain_failure();
            };
            let at_limit = rows.len() >= MAX_LIVE_TOKENS;
            let open = !at_limit
                && (draft.open || draft.field_error.is_some() || draft.form_error.is_some());
            Some(TokensSection {
                rows,
                at_limit,
                open,
                key: draft.key,
                name: draft.name,
                field_error: draft.field_error,
                form_error: draft.form_error,
            })
        }
        _ => None,
    };

    let people = if context.shows_people() {
        member_count(context).await
    } else {
        None
    };
    let export = context.may_export();
    let owner_link = matches!(context.principal, Principal::Owner) && context.access.is_token();
    let workspace = (people.is_some() || export || owner_link).then_some(WorkspaceSection {
        people,
        export,
        owner_link,
    });

    let view = AccountView {
        title,
        subtitle,
        notice: draft.notice,
        signed_in_with,
        session,
        tokens,
        workspace,
    };
    tokens::shell(context, view.render(), status)
}

pub(super) async fn page(
    context: Context,
    session: Option<Extension<Session>>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    // A fixed vocabulary: the query never reaches the page as text.
    let notice = match field(&params, "notice") {
        "revoked" => Some(NOTICE_REVOKED),
        "already-revoked" => Some(NOTICE_ALREADY_REVOKED),
        "duplicate" => Some(NOTICE_DUPLICATE),
        _ => None,
    };
    let open = params.contains_key("new");
    draw(
        &context,
        session.as_ref().map(|Extension(session)| session),
        Draft::clean(notice, open),
        StatusCode::OK,
    )
    .await
}
