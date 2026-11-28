//! The Labels page (TAN-947): every project's labels in one place, with Add and
//! a rename that commits on Enter or blur.
//!
//! The page is a face over `Board::add_label` and `Board::rename_label` and the
//! same `rpc::vault` join the MCP `label_*` tools use, so one action keeps one
//! behaviour. It holds no SQL and no domain rule. It is drawn in the shell like
//! People, without the change stream: a name being typed is not redrawn under the
//! caret.
//!
//! A rename answers the sheet's result fragment (`data-field-result` with a
//! `data-state`), which `tandem.js` reads. An add is a plain form post: success
//! is `303` back to the page, a refusal redraws it with the typed name kept.

use super::tokens::{see_other, shell};
use super::*;

/// One label row: its tone, saved name, the encoded path the rename posts to and
/// how many tickets carry it.
struct Row {
    name: String,
    encoded: String,
    tone: &'static str,
    tickets: String,
}

/// One project's section: its rows, and the Add form's kept text and refusal.
struct Section {
    name: String,
    rows: Vec<Row>,
    draft: String,
    error: Option<String>,
    notice: Option<String>,
}

#[derive(Template)]
#[template(path = "labels.html")]
struct LabelsView {
    sections: Vec<Section>,
    failure: Option<String>,
    /// A fixed-vocabulary status line after an act (`?notice=`).
    notice: Option<&'static str>,
    /// A refusal from an act that redraws the page (an unknown label).
    alert: Option<String>,
}

/// What the page says above its sections after an act.
#[derive(Default)]
struct Banner {
    notice: Option<&'static str>,
    alert: Option<String>,
}

/// The status line a `?notice=` code draws: a fixed vocabulary, so no query text
/// reaches the page.
fn list_notice(code: &str) -> Option<&'static str> {
    match code {
        "deleted" => Some("The label was deleted."),
        _ => None,
    }
}

/// What an add left on one section: the typed name, and a refusal or a notice.
struct Added {
    project: String,
    draft: String,
    error: Option<String>,
    notice: Option<String>,
}

fn tickets_text(count: usize) -> String {
    if count == 1 {
        "1 ticket".to_string()
    } else {
        format!("{count} tickets")
    }
}

fn page(context: &Context, added: Option<Added>, banner: Banner, status: StatusCode) -> Response {
    let board = context.board();
    let drawn = board
        .projects_snapshot()
        .and_then(|(projects, _)| {
            board
                .list_snapshot(&TicketQuery::default())
                .map(|(tickets, _)| (projects, tickets))
        })
        .map_err(|error| error.message());
    let view = match drawn {
        Ok((projects, tickets)) => LabelsView {
            sections: projects
                .into_iter()
                .map(|project| {
                    let rows = project
                        .labels
                        .iter()
                        .map(|label| Row {
                            name: label.clone(),
                            encoded: sheet::encode_component(label),
                            tone: board::label_tone(label),
                            tickets: tickets_text(
                                tickets
                                    .iter()
                                    .filter(|ticket| ticket.label.as_deref() == Some(label))
                                    .count(),
                            ),
                        })
                        .collect();
                    let mine = added.as_ref().filter(|added| added.project == project.name);
                    Section {
                        name: project.name,
                        rows,
                        draft: mine.map(|added| added.draft.clone()).unwrap_or_default(),
                        error: mine.and_then(|added| added.error.clone()),
                        notice: mine.and_then(|added| added.notice.clone()),
                    }
                })
                .collect(),
            failure: None,
            notice: banner.notice,
            alert: banner.alert,
        },
        Err(message) => LabelsView {
            sections: Vec::new(),
            failure: Some(message),
            notice: banner.notice,
            alert: banner.alert,
        },
    };
    shell(context, view.render(), status)
}

pub(super) async fn list(
    context: Context,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let banner = Banner {
        notice: list_notice(field(&params, "notice")),
        alert: None,
    };
    page(&context, None, banner, StatusCode::OK)
}

pub(super) async fn add_label(
    context: Context,
    form: Result<Form<Pairs>, FormRejection>,
) -> Response {
    let Ok(Form(pairs)) = form else {
        return (StatusCode::BAD_REQUEST, "the form could not be read\n").into_response();
    };
    let params = pairs_map(&pairs);
    let project = field(&params, "project").to_string();
    let name = field(&params, "name").to_string();
    let scope = Some(project.as_str()).filter(|project| !project.is_empty());
    let outcome = context.board().add_label(&name, scope);
    let vault_note = outcome.as_ref().ok().and_then(|_| {
        crate::rpc::vault::added(&context.store, &context.board(), scope, Some(name.trim()))
    });
    match outcome {
        Ok(_) => {
            tracing::info!(
                actor = ?context.actor.as_str(),
                label = ?name,
                revision = context.revision(),
                "label added"
            );
            match vault_note {
                // The write stands; a folder that was not made is a notice.
                Some(note) => page(
                    &context,
                    Some(Added {
                        project,
                        draft: String::new(),
                        error: None,
                        notice: Some(note),
                    }),
                    Banner::default(),
                    StatusCode::OK,
                ),
                None => see_other("/labels"),
            }
        }
        Err(error) => page(
            &context,
            Some(Added {
                project,
                draft: name,
                error: Some(error.message()),
                notice: None,
            }),
            Banner::default(),
            StatusCode::OK,
        ),
    }
}

pub(super) async fn rename_label(
    context: Context,
    Path(name): Path<String>,
    form: Result<Form<Pairs>, FormRejection>,
) -> Response {
    let Ok(Form(pairs)) = form else {
        return (StatusCode::BAD_REQUEST, "the form could not be read\n").into_response();
    };
    let params = pairs_map(&pairs);
    let to = field(&params, "to");
    let before = crate::rpc::vault::names(&context.board());
    let outcome = context.board().rename_label(&name, to, None);
    match outcome {
        Ok(_) => {
            let notice = crate::rpc::vault::label_renamed(
                &context.store,
                &context.board(),
                &before,
                &name,
                to,
            );
            tracing::info!(
                actor = ?context.actor.as_str(),
                from = ?name,
                to = ?to,
                revision = context.revision(),
                "label renamed"
            );
            sheet::field_answer(sheet::FieldResult {
                field: "label-name",
                state: "saved",
                was: to.trim().to_string(),
                theirs: None,
                reason: None,
                tone: None,
                notice,
            })
        }
        Err(error) => {
            tracing::warn!(actor = ?context.actor.as_str(), from = ?name, "label rename refused");
            let reason = error.message();
            sheet::field_answer(sheet::FieldResult {
                field: "label-name",
                state: "failed",
                was: name,
                theirs: None,
                reason: Some(reason),
                tone: None,
                notice: None,
            })
        }
    }
}

/// How many tickets carry a label, archived and done included: the number
/// `Board::delete_label` will answer as `moved`.
fn carrying(context: &Context, name: &str) -> Result<usize, String> {
    let query = TicketQuery {
        archived: crate::domain::Archived::Included,
        ..TicketQuery::default()
    };
    context
        .board()
        .list_snapshot(&query)
        .map(|(tickets, _)| {
            tickets
                .iter()
                .filter(|ticket| ticket.label.as_deref() == Some(name))
                .count()
        })
        .map_err(|error| error.message())
}

#[derive(Template)]
#[template(path = "labels_delete.html")]
struct DeleteView {
    name: String,
    action: String,
    tickets: String,
    folder: Option<String>,
}

pub(super) async fn delete_confirm(context: Context, Path(name): Path<String>) -> Response {
    let name = name.trim().to_string();
    let known = context
        .board()
        .labels()
        .map(|labels| labels.contains(&name))
        .unwrap_or(false);
    if !known {
        let alert = crate::domain::error::DomainError::UnknownLabel(name).message();
        return page(
            &context,
            None,
            Banner {
                notice: None,
                alert: Some(alert),
            },
            StatusCode::OK,
        );
    }
    let count = match carrying(&context, &name) {
        Ok(count) => count,
        Err(message) => {
            return page(
                &context,
                None,
                Banner {
                    notice: None,
                    alert: Some(message),
                },
                StatusCode::OK,
            );
        }
    };
    let project = crate::rpc::vault::project_name(&context.board(), &name);
    let folder = crate::rpc::vault::label_folder(&context.store, &context.board(), &name);
    let tickets = match (count, project.as_deref()) {
        (0, _) => "No ticket uses this label.".to_string(),
        (n, project) => {
            let project = project.unwrap_or("its project");
            if n == 1 {
                format!(
                    "1 ticket in {project} loses this label. It stays in {project} with its ref."
                )
            } else {
                format!(
                    "{n} tickets in {project} lose this label. They stay in {project} with their refs."
                )
            }
        }
    };
    let folder = folder.map(|(path, notes)| {
        let how_many = if notes == 1 {
            "1 note".to_string()
        } else {
            format!("{notes} notes")
        };
        format!(
            "The notes folder {path}/ and its {how_many} stay in Notes. Links to [[label:{name}]] will no longer resolve."
        )
    });
    let view = DeleteView {
        action: format!("/labels/{}/delete", sheet::encode_component(&name)),
        name,
        tickets,
        folder,
    };
    shell(&context, view.render(), StatusCode::OK)
}

pub(super) async fn delete_label(context: Context, Path(name): Path<String>) -> Response {
    match context.board().delete_label(&name) {
        Ok(deleted) => {
            tracing::info!(
                actor = ?context.actor.as_str(),
                label = ?name,
                moved = deleted.moved,
                revision = context.revision(),
                "label deleted"
            );
            see_other("/labels?notice=deleted")
        }
        Err(error) => page(
            &context,
            None,
            Banner {
                notice: None,
                alert: Some(error.message()),
            },
            StatusCode::OK,
        ),
    }
}
