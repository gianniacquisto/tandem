//! The board surface: the filter bar, the columns and the card writes, and the
//! shell each of them draws in.

use super::project_switch::{self, Switcher};
use super::*;
use crate::domain::DomainError;

/// The board's visible set: every non-archived ticket, narrowed by the project
/// focus, the label, the assignee and the title search.
fn visible<'a>(
    tickets: &'a [Ticket],
    projects: &[crate::domain::ProjectWithLabels],
    filters: &Filters,
) -> Option<Vec<&'a Ticket>> {
    let focus: Option<&str> = if filters.project.is_empty() {
        None
    } else {
        projects
            .iter()
            .find(|project| project.name == filters.project)
            .map(|project| project.name.as_str())
    };
    let assignee = filters.assignee_axis();
    let needle = filters.text.trim();
    Some(
        tickets
            .iter()
            .filter(|ticket| {
                if ticket.archived {
                    return false;
                }
                if let Some(project) = focus
                    && ticket.project != project
                {
                    return false;
                }
                if !filters.label_matches(ticket.label.as_deref()) {
                    return false;
                }
                match &assignee {
                    AssigneeAxis::Any => {}
                    AssigneeAxis::Unassigned => {
                        if ticket.assignee.is_some() {
                            return false;
                        }
                    }
                    AssigneeAxis::Named(name) => {
                        if ticket.assignee.as_deref() != Some(name.as_str()) {
                            return false;
                        }
                    }
                }
                needle.is_empty()
                    || TextMatch::contains(needle, &ticket.title)
                    || crate::domain::ref_matches(needle, ticket, focus)
            })
            .collect(),
    )
}
// MARK: - The templates

#[derive(Template)]
#[template(path = "board.html")]
struct BoardView {
    revision: i64,
    self_url: String,
    dismiss_url: String,
    /// The filters as a query string, so a card's link to its sheet carries
    /// them and the sheet opens over the board the human was looking at.
    board_query: String,
    notice: Option<String>,
    form: FiltersView,
    label_options: Vec<LabelOption>,
    label_chip: Option<LabelChip>,
    assignee_options: Vec<AssigneeOption>,
    /// The New form's Project select: every project, the focused one chosen.
    new_projects: Vec<NewProjectOption>,
    /// The New form's Label select: every label with its project, so the page
    /// script can show only the chosen project's.
    new_labels: Vec<NewLabelOption>,
    /// Whether the New form's Project select starts on a project.
    project_chosen: bool,
    /// An empty home: there is no project to file into.
    no_projects: bool,
    empty: Option<EmptyView>,
    columns: Vec<ColumnView>,
    /// The ticket sheet, drawn inside the board root so an htmx swap of the
    /// root carries both. `None` on the plain board.
    sheet: Option<askama::filters::Safe<String>>,
}

pub(super) struct FiltersView {
    pub(super) project: String,
    pub(super) labels: Vec<String>,
    pub(super) assignee: String,
    pub(super) text: String,
    pub(super) done_all: bool,
}

pub(super) struct ProjectOption {
    pub(super) value: String,
    pub(super) label: String,
    pub(super) selected: bool,
}

/// The one chip the checked labels draw.
struct LabelChip {
    text: String,
    aria: String,
}

pub(super) struct LabelOption {
    pub(super) value: String,
    pub(super) label: String,
    pub(super) selected: bool,
    /// The label's chip tone, or empty for "No label".
    pub(super) tone: &'static str,
}

struct NewProjectOption {
    name: String,
    selected: bool,
}

struct NewLabelOption {
    name: String,
    project: String,
    tone: &'static str,
    selected: bool,
    /// Not the preset project's: hidden until the script shows it, so a page
    /// without the script still draws one project's labels.
    hidden: bool,
}

struct AssigneeOption {
    value: String,
    label: String,
    selected: bool,
}

struct EmptyView {
    title: String,
    subtitle: String,
    /// The `Open <REF>` link for a full ref the view hides: the ref and its sheet URL.
    open: Option<(String, String)>,
    hero: bool,
}

struct ColumnView {
    status: &'static str,
    label: &'static str,
    count: usize,
    cards: Vec<CardView>,
    /// The Done column's link: "Show N more" or "Show fewer" (TAN-994).
    more: Option<MoreLink>,
}

struct MoreLink {
    text: String,
    url: String,
}

/// The Done column draws this many compact rows until the human expands it.
const DONE_CAP: usize = 6;

struct CardView {
    id: String,
    title: String,
    reference: Option<String>,
    label: Option<LabelView>,
    assignee: Option<AssigneeView>,
    blocked: Option<String>,
    selected: bool,
    compact: bool,
}

struct LabelView {
    name: String,
    tone: &'static str,
}

struct AssigneeView {
    label: String,
    human: bool,
}

/// The palette tokens a label chip may draw, in the renderer's fixed order.
const LABEL_TONES: [&str; 7] = ["moss", "ember", "accent", "sun", "skin", "hill", "sky"];

/// The tone a label's chip draws: the label name hashed over the palette tokens,
/// exactly as the renderer's board module did, so a label keeps its colour and
/// no colour is stored.
pub(super) fn label_tone(name: &str) -> &'static str {
    let mut hash: u32 = 0;
    for character in name.chars() {
        hash = hash.wrapping_mul(31).wrapping_add(character as u32);
    }
    LABEL_TONES[(hash % LABEL_TONES.len() as u32) as usize]
}

/// The block's one-line mark: `waits on TAN-42` for one open blocker with a
/// ref, `waits on TAN-42 and 2 more` for several (the first open blocker with a
/// ref is named, the count is the rest), and `waits on another ticket` or
/// `waits on 3 tickets` when no open blocker has a ref to name.
fn block_label(ticket: &Ticket) -> Option<String> {
    if !ticket.blocked() {
        return None;
    }
    let open: Vec<_> = ticket
        .blocked_by
        .iter()
        .filter(|block| block.status != Status::Done)
        .collect();
    let named = open.iter().find_map(|block| block.reference.as_deref());
    Some(match (named, open.len()) {
        (Some(reference), 0 | 1) => format!("waits on {reference}"),
        (Some(reference), count) => format!("waits on {reference} and {} more", count - 1),
        (None, 0 | 1) => "waits on another ticket".to_string(),
        (None, count) => format!("waits on {count} tickets"),
    })
}

/// The assignee a card shows: `Needs you` (the chip) for `human`, a member's
/// name plain otherwise, with no `@`.
fn assignee_view(assignee: Option<&str>) -> Option<AssigneeView> {
    assignee.map(|name| AssigneeView {
        label: if name == "human" {
            "Needs you".to_string()
        } else {
            name.to_string()
        },
        human: name == "human",
    })
}

/// The stored ref of the ticket the search names when it is exactly one full
/// ref, archived or filtered out of the view; `None` for anything else, a ref
/// that names no ticket included. Read only on the empty-state branch.
fn hidden_ref(filters: &Filters, board: &crate::domain::Board) -> Option<String> {
    let text = filters.text.trim();
    crate::domain::TicketRef::parse(text)?;
    let (ticket, _) = board.ticket_snapshot(text).ok()?;
    ticket.reference
}

/// The one message the board draws when there is nothing to draw.
fn empty_view(
    tickets: &[Ticket],
    visible: usize,
    filters: &Filters,
    projects: &[crate::domain::ProjectWithLabels],
    board: &crate::domain::Board,
) -> Option<EmptyView> {
    if tickets.is_empty() {
        return Some(EmptyView {
            title: "Nothing on the board".to_string(),
            subtitle: "Add a card with New, or from the CLI.".to_string(),
            hero: true,
            open: None,
        });
    }
    if visible != 0 {
        return None;
    }
    if !filters.text.trim().is_empty() {
        if let Some(reference) = hidden_ref(filters, board) {
            let url = format!("/tickets/{reference}?{}", filters.query());
            return Some(EmptyView {
                title: format!("{reference} is not in this view"),
                subtitle: String::new(),
                hero: false,
                open: Some((reference, url)),
            });
        }
        return Some(EmptyView {
            title: "No matches".to_string(),
            subtitle: "No ticket title or ref matches your search.".to_string(),
            hero: false,
            open: None,
        });
    }
    if !filters.labels.is_empty() || !filters.assignee.is_empty() {
        return Some(EmptyView {
            title: "No tickets match these filters".to_string(),
            subtitle: "Clear a filter to see more.".to_string(),
            hero: false,
            open: None,
        });
    }
    if !filters.project.is_empty()
        && projects
            .iter()
            .any(|project| project.name == filters.project)
    {
        return Some(EmptyView {
            title: format!("No tickets in {}", filters.project),
            subtitle: "Add a card with New.".to_string(),
            hero: false,
            open: None,
        });
    }
    Some(EmptyView {
        title: "The board is empty".to_string(),
        subtitle: "Add a card with New.".to_string(),
        hero: false,
        open: None,
    })
}

/// The board the current store and filters draw, or the read failure that kept
/// it from being drawn.
fn render_board(
    context: &Context,
    filters: &Filters,
    notice: Option<String>,
) -> Result<BoardView, String> {
    let board = context.board();
    // A store newer than this build cannot be read: draw an empty board with
    // the upgrade words as the page notice, not a bare 500. Any other failure
    // stays the 500 it was.
    let (tickets, revision, notice) = match board.list_snapshot(&TicketQuery::default()) {
        Ok((tickets, revision)) => (tickets, revision, notice),
        Err(error @ DomainError::StoreNewer(_)) => (Vec::new(), 0, Some(error.message())),
        Err(error) => return Err(error.message()),
    };
    let refused = notice.is_some() && revision == 0 && tickets.is_empty();
    let (projects, _) = match board.projects_snapshot() {
        Err(DomainError::StoreNewer(_)) if refused => (Vec::new(), 0),
        other => other.map_err(|error| error.message())?,
    };
    let (labels, _) = match board.labels_snapshot() {
        Err(DomainError::StoreNewer(_)) if refused => (Vec::new(), 0),
        other => other.map_err(|error| error.message())?,
    };
    let shown = visible(&tickets, &projects, filters);
    let shown = shown.unwrap_or_default();

    let label_options = {
        let mut options = vec![LabelOption {
            value: " ".to_string(),
            label: "No label".to_string(),
            selected: filters.labels.iter().any(|checked| checked == " "),
            tone: "",
        }];
        for label in &labels {
            let checked = filters.labels.contains(label);
            // With a project in focus the filter offers that project's labels,
            // and a checked label from outside it stays listed to be unchecked.
            if !checked
                && let Some(focused) = projects
                    .iter()
                    .find(|project| project.name == filters.project)
                && !focused.labels.contains(label)
            {
                continue;
            }
            options.push(LabelOption {
                value: label.clone(),
                label: label.clone(),
                selected: checked,
                tone: label_tone(label),
            });
        }
        // A checked name the board no longer holds (an old link) is never an
        // invisible filter.
        for checked in &filters.labels {
            if checked != " " && !labels.contains(checked) {
                options.push(LabelOption {
                    value: checked.clone(),
                    label: checked.clone(),
                    selected: true,
                    tone: label_tone(checked),
                });
            }
        }
        options
    };
    // One chip for the whole label filter: No label first, then the labels in
    // list order.
    let label_chip = {
        let names: Vec<&str> = label_options
            .iter()
            .filter(|option| option.selected)
            .map(|option| option.label.as_str())
            .collect();
        if names.is_empty() {
            None
        } else {
            let joined = names.join(", ");
            Some(LabelChip {
                text: format!("Label: {joined}"),
                aria: format!("Remove label filter {joined}"),
            })
        }
    };

    // The New form files into its own Project and Label selects. The Project
    // starts on the focused project (zero extra clicks); with "All projects" in
    // focus it starts empty and `required` stops a submit. The Label starts on
    // the filter's label when it belongs to that project, else "No label".
    let preset: Option<&str> = projects
        .iter()
        .find(|project| project.name == filters.project)
        .map(|project| project.name.as_str());
    let new_projects: Vec<NewProjectOption> = projects
        .iter()
        .map(|project| NewProjectOption {
            name: project.name.clone(),
            selected: Some(project.name.as_str()) == preset,
        })
        .collect();
    // The New form's Label starts on the filter's label only when exactly one
    // named label is checked.
    let single_label: Option<&str> = {
        let mut named = filters.labels.iter().filter(|label| label.as_str() != " ");
        match (named.next(), named.next()) {
            (Some(label), None) => Some(label.as_str()),
            _ => None,
        }
    };
    let new_labels: Vec<NewLabelOption> = projects
        .iter()
        .flat_map(|project| {
            project.labels.iter().map(|label| NewLabelOption {
                name: label.clone(),
                project: project.name.clone(),
                tone: label_tone(label),
                selected: Some(project.name.as_str()) == preset
                    && single_label == Some(label.as_str()),
                hidden: Some(project.name.as_str()) != preset,
            })
        })
        .collect();

    let assignee_options = {
        let mut names: Vec<String> = Vec::new();
        for ticket in &tickets {
            let Some(name) = &ticket.assignee else {
                continue;
            };
            let name = name.trim().to_string();
            if name.is_empty() || names.contains(&name) {
                continue;
            }
            names.push(name);
        }
        let mut options = vec![
            AssigneeOption {
                value: String::new(),
                label: "Anyone".to_string(),
                selected: filters.assignee.is_empty(),
            },
            AssigneeOption {
                value: " ".to_string(),
                label: "Unassigned".to_string(),
                selected: filters.assignee == " ",
            },
        ];
        for name in names {
            options.push(AssigneeOption {
                value: name.clone(),
                label: name.clone(),
                selected: filters.assignee == name,
            });
        }
        if !filters.assignee.is_empty()
            && filters.assignee != " "
            && !options
                .iter()
                .any(|option| option.value == filters.assignee)
        {
            options.push(AssigneeOption {
                value: filters.assignee.clone(),
                label: filters.assignee.clone(),
                selected: true,
            });
        }
        options
    };

    // The columns are the six stages `Status` owns, and that is the whole set a
    // ticket can hold: the workflow tables that once recorded a seventh stage
    // retired in schema v11 (CUT-9), and a stored key outside the six reads back
    // as Backlog (`Status::stored`). No visible ticket is left out of a column.
    let columns = Status::WORKFLOW
        .iter()
        .map(|status| {
            let mut tickets_in: Vec<&_> = shown
                .iter()
                .filter(|ticket| ticket.status == *status)
                .collect();
            let count = tickets_in.len();
            let mut more = None;
            let done = *status == Status::Done;
            if done {
                // Newest first; the sort is stable, so ties keep the order.
                tickets_in.sort_by_key(|ticket| std::cmp::Reverse(ticket.completed_at));
                if filters.done_all {
                    if count > DONE_CAP {
                        more = Some(MoreLink {
                            text: "Show fewer".to_string(),
                            url: filters.url_with_done(false),
                        });
                    }
                } else if count > DONE_CAP {
                    // The selected ticket is always drawn, even past the six.
                    let selected = filters.selected.as_deref();
                    let mut kept = 0;
                    tickets_in.retain(|ticket| {
                        let keep =
                            kept < DONE_CAP || selected == Some(ticket.id.to_string().as_str());
                        if kept < DONE_CAP {
                            kept += 1;
                        }
                        keep
                    });
                    more = Some(MoreLink {
                        text: format!("Show {} more", count - tickets_in.len()),
                        url: filters.url_with_done(true),
                    });
                }
            }
            ColumnView {
                status: status.as_str(),
                label: status.display_name(),
                count,
                cards: tickets_in
                    .into_iter()
                    .map(|ticket| CardView {
                        id: ticket.id.to_string(),
                        title: ticket.title.clone(),
                        reference: ticket.reference.clone(),
                        label: ticket.label.as_deref().map(|name| LabelView {
                            name: name.to_string(),
                            tone: label_tone(name),
                        }),
                        assignee: assignee_view(ticket.assignee.as_deref()),
                        blocked: block_label(ticket),
                        selected: filters.selected.as_deref()
                            == Some(ticket.id.to_string().as_str()),
                        compact: done,
                    })
                    .collect(),
                more,
            }
        })
        .collect();

    let empty = empty_view(&tickets, shown.len(), filters, &projects, &board);
    let url = filters.url();
    Ok(BoardView {
        revision,
        self_url: url.clone(),
        dismiss_url: url,
        board_query: filters.query(),
        notice,
        form: FiltersView {
            project: filters.project.clone(),
            labels: filters.labels.clone(),
            assignee: filters.assignee.clone(),
            text: filters.text.clone(),
            done_all: filters.done_all,
        },
        label_options,
        label_chip,
        assignee_options,
        new_projects,
        new_labels,
        project_chosen: preset.is_some(),
        no_projects: projects.is_empty(),
        empty,
        columns,
        sheet: None,
    })
}

/// The board with a sheet drawn inside its root, so one htmx swap carries both.
pub(super) fn board_with_sheet(
    context: &Context,
    filters: &Filters,
    sheet: String,
    self_url: String,
    headers: &HeaderMap,
    status: StatusCode,
) -> Response {
    let view = match render_board(context, filters, None) {
        Ok(view) => view,
        Err(error) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("the board could not be read: {error}\n"),
            )
                .into_response();
        }
    };
    let mut view = view;
    view.self_url = self_url;
    view.sheet = Some(askama::filters::Safe(sheet));
    let board = match view.render() {
        Ok(board) => board,
        Err(error) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("the board could not be drawn: {error}\n"),
            )
                .into_response();
        }
    };
    let switcher = board_switcher(context, filters);
    let cookie = project_switch::last_cookie(context, switcher.as_ref());
    if is_partial(headers) {
        let mut response = html_response(board, status);
        project_switch::stamp(&mut response, cookie);
        return response;
    }
    let mut response = match (PageView {
        assets: assets::urls(),
        body: askama::filters::Safe(board),
        stream: false,
        sign_out: context.access.is_token(),
        export: context.may_export(),
        account: context.shows_account(),
        people: context.shows_people(),
        ui_cookie: context.ui_cookie(),
        update_notice: context.update_notice(),
        switcher,
        notes_face: false,
    })
    .render()
    {
        Ok(html) => html_response(html, status),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("the shell could not be drawn: {error}\n"),
        )
            .into_response(),
    };
    project_switch::stamp(&mut response, cookie);
    response
}
fn render_response(
    context: &Context,
    filters: &Filters,
    notice: Option<String>,
    headers: &HeaderMap,
    status: StatusCode,
) -> Response {
    if let Some(notice) = &notice {
        tracing::warn!(error = ?notice, "board refused");
    }
    let view = match render_board(context, filters, notice) {
        Ok(view) => view,
        Err(error) => {
            tracing::error!(error = ?error, "the board could not be read");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("the board could not be read: {error}\n"),
            )
                .into_response();
        }
    };
    let board = match view.render() {
        Ok(board) => board,
        Err(error) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("the board could not be drawn: {error}\n"),
            )
                .into_response();
        }
    };
    let switcher = board_switcher(context, filters);
    let cookie = project_switch::last_cookie(context, switcher.as_ref());
    if is_partial(headers) {
        let mut response = html_response(board, status);
        project_switch::stamp(&mut response, cookie);
        return response;
    }
    let mut response = match (PageView {
        assets: assets::urls(),
        body: askama::filters::Safe(board),
        stream: true,
        sign_out: context.access.is_token(),
        export: context.may_export(),
        account: context.shows_account(),
        people: context.shows_people(),
        ui_cookie: context.ui_cookie(),
        update_notice: context.update_notice(),
        switcher,
        notes_face: false,
    })
    .render()
    {
        Ok(html) => html_response(html, status),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("the shell could not be drawn: {error}\n"),
        )
            .into_response(),
    };
    project_switch::stamp(&mut response, cookie);
    response
}
/// The board face's switcher: the filters a project change keeps ride along as
/// hidden fields, so switching project does not clear a search.
fn board_switcher(context: &Context, filters: &Filters) -> Option<Switcher> {
    let mut hidden: Vec<(String, String)> = filters
        .labels
        .iter()
        .map(|label| ("label".to_string(), label.clone()))
        .collect();
    if !filters.assignee.is_empty() {
        hidden.push(("assignee".to_string(), filters.assignee.clone()));
    }
    if !filters.text.is_empty() {
        hidden.push(("text".to_string(), filters.text.clone()));
    }
    project_switch::switcher(context, &filters.project, "/board", hidden)
}

/// `GET /board`: the project's board. One project is open at a time, so a
/// request that names none (or an unknown one) goes to the remembered project.
pub(super) async fn board_page(
    context: Context,
    Query(pairs): Query<Pairs>,
    headers: HeaderMap,
) -> Response {
    let mut filters = Filters::parse(&pairs);
    match project_switch::resolve(&context, &headers, &filters.project) {
        project_switch::Resolved::Fallback(project) => {
            return project_switch::redirect("/board", &project, &pairs);
        }
        project_switch::Resolved::Known(project) => filters.project = project,
        project_switch::Resolved::NoProjects => {}
    }
    render_response(&context, &filters, None, &headers, StatusCode::OK)
}

/// `GET /`: the face and project the browser last left, else the first
/// project's board.
pub(super) async fn root_page(
    context: Context,
    Query(pairs): Query<Pairs>,
    headers: HeaderMap,
) -> Response {
    let requested = Filters::parse(&pairs).project;
    let project = match project_switch::resolve(&context, &headers, &requested) {
        project_switch::Resolved::Known(project) | project_switch::Resolved::Fallback(project) => {
            project
        }
        project_switch::Resolved::NoProjects => {
            let filters = Filters::default();
            return render_response(&context, &filters, None, &headers, StatusCode::OK);
        }
    };
    project_switch::redirect("/board", &project, &pairs)
}
pub(super) async fn add_ticket(
    context: Context,
    headers: HeaderMap,
    form: Result<Form<Pairs>, FormRejection>,
) -> Response {
    let Ok(Form(pairs)) = form else {
        return bad_request("the form could not be read");
    };
    let params = pairs_map(&pairs);
    let filters = Filters::parse(&pairs);
    let expected = match expected_revision(&params) {
        Ok(revision) => revision,
        Err(message) => return bad_request(&message),
    };
    if expected != context.revision() {
        return render_response(
            &context,
            &filters,
            Some(CONFLICT_NOTICE.to_string()),
            &headers,
            StatusCode::OK,
        );
    }
    let status = match Status::parse(field(&params, "status")) {
        Ok(status) => status,
        Err(error) => return bad_request(&error.message()),
    };
    // The New form's own selects name the ticket's project and label; the hidden
    // filter fields only carry the view for the re-render.
    let project = field(&params, "ticket_project");
    let label = field(&params, "ticket_label");
    let title = field(&params, "title");
    let refused = |error: DomainError| {
        render_response(
            &context,
            &filters,
            Some(error.message()),
            &headers,
            StatusCode::OK,
        )
    };
    // A label named only by the Create row is made here, before the ticket, and
    // only once the title would let the ticket follow.
    let create_label = field(&params, "ticket_label_new") == "1" && !label.trim().is_empty();
    if create_label {
        if title.trim().is_empty() {
            return refused(DomainError::EmptyTitle);
        }
        let project_name = Some(project).filter(|name| !name.is_empty());
        let made = context.board().add_label(label, project_name);
        if let Err(error) = made {
            return refused(error);
        }
        let _ = crate::rpc::vault::added(
            &context.store,
            &context.board(),
            project_name,
            Some(label.trim()),
        );
        tracing::info!(
            actor = ?context.actor.as_str(),
            revision = context.revision(),
            "label added"
        );
    }
    match context.board().add(
        title,
        AddTicket {
            project: Some(project),
            label: Some(label),
            status,
            assignee: None,
            description: None,
            origin: context.actor.as_str(),
        },
    ) {
        Ok(ticket) => {
            tracing::info!(
                actor = ?context.actor.as_str(),
                id = ?ticket.id,
                reference = ?ticket.reference,
                label = ?ticket.label,
                status = ticket.status.as_str(),
                revision = context.revision(),
                "ticket added"
            );
            let mut filters = filters;
            filters.selected = Some(ticket.id.to_string());
            render_response(&context, &filters, None, &headers, StatusCode::OK)
        }
        Err(error) => refused(error),
    }
}

pub(super) async fn move_ticket(
    context: Context,
    Path(id): Path<String>,
    headers: HeaderMap,
    form: Result<Form<Pairs>, FormRejection>,
) -> Response {
    let Ok(Form(pairs)) = form else {
        return bad_request("the form could not be read");
    };
    let params = pairs_map(&pairs);
    let filters = Filters::parse(&pairs);
    let expected = match expected_revision(&params) {
        Ok(revision) => revision,
        Err(message) => return bad_request(&message),
    };
    if expected != context.revision() {
        return render_response(
            &context,
            &filters,
            Some(CONFLICT_NOTICE.to_string()),
            &headers,
            StatusCode::OK,
        );
    }
    let status = match Status::parse(field(&params, "status")) {
        Ok(status) => status,
        Err(error) => return bad_request(&error.message()),
    };
    let board = context.board();
    let ticket = match board.ticket(&id) {
        Ok(ticket) => ticket,
        Err(error) => return bad_request(&error.message()),
    };
    // The column the card already stands in has no order to write, so a drop
    // there writes nothing (the renderer's rule).
    if ticket.status != status {
        let to = status.as_str();
        match board.set_at_revision(
            &id,
            SetFields {
                status: Edit::Set(status),
                ..SetFields::default()
            },
            expected,
        ) {
            Ok(_) => tracing::info!(
                actor = ?context.actor.as_str(),
                id = ?id,
                from = ticket.status.as_str(),
                to,
                revision = context.revision(),
                "ticket moved"
            ),
            Err(DomainError::StaleRevision) => {
                return render_response(
                    &context,
                    &filters,
                    Some(CONFLICT_NOTICE.to_string()),
                    &headers,
                    StatusCode::OK,
                );
            }
            Err(error) => return bad_request(&error.message()),
        }
    }
    render_response(&context, &filters, None, &headers, StatusCode::OK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::TicketBlock;
    use uuid::Uuid;

    fn blocker(reference: Option<&str>, status: Status) -> TicketBlock {
        TicketBlock {
            id: Uuid::new_v4(),
            reference: reference.map(str::to_string),
            title: "t".to_string(),
            status,
        }
    }

    fn with(blockers: Vec<TicketBlock>) -> Ticket {
        let mut ticket = Ticket::new("x");
        ticket.blocked_by = blockers;
        ticket
    }

    #[test]
    fn block_label_covers_one_several_unnamed_and_done() {
        let open = Status::Ready;
        assert_eq!(block_label(&with(vec![])), None);
        assert_eq!(
            block_label(&with(vec![blocker(Some("TAN-42"), open)])).as_deref(),
            Some("waits on TAN-42")
        );
        assert_eq!(
            block_label(&with(vec![
                blocker(Some("TAN-42"), open),
                blocker(Some("TAN-43"), open),
                blocker(None, open),
            ]))
            .as_deref(),
            Some("waits on TAN-42 and 2 more")
        );
        assert_eq!(
            block_label(&with(vec![blocker(None, open)])).as_deref(),
            Some("waits on another ticket")
        );
        assert_eq!(
            block_label(&with(vec![blocker(None, open), blocker(None, open)])).as_deref(),
            Some("waits on 2 tickets")
        );
        assert_eq!(
            block_label(&with(vec![
                blocker(Some("TAN-1"), Status::Done),
                blocker(Some("TAN-42"), open),
            ]))
            .as_deref(),
            Some("waits on TAN-42")
        );
    }

    #[test]
    fn assignee_view_names_human_and_plain_members() {
        let human = assignee_view(Some("human")).expect("a view");
        assert_eq!((human.label.as_str(), human.human), ("Needs you", true));
        let agent = assignee_view(Some("builder")).expect("a view");
        assert_eq!((agent.label.as_str(), agent.human), ("builder", false));
    }
}
