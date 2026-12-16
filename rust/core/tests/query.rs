//! The query (ADR 0017), ported from `QueryTests.swift`: one predicate over the
//! ticket axes, shared by the CLI's flags and the app's filter row. Proved as a
//! pure function of a ticket list, never through the binary or the view.

mod support;

use tandem_core::domain::{
    Archived, AssigneeAxis, DomainError, Filter, HUMAN, LabelAxis, Status, Ticket, TicketBlock,
    TicketQuery,
};

fn ticket(title: &str) -> Ticket {
    Ticket {
        project: "Core".to_string(),
        ..Ticket::new(title)
    }
}

/// A board with one ticket per interesting corner, in stored order.
fn board() -> Vec<Ticket> {
    vec![
        ticket("capture the idea"),
        Ticket {
            status: Status::OnHold,
            assignee: Some("core".to_string()),
            label: Some("Core".to_string()),
            ..ticket("parked work")
        },
        Ticket {
            status: Status::Ready,
            assignee: Some("ui".to_string()),
            label: Some("Core".to_string()),
            ..ticket("ready work")
        },
        Ticket {
            status: Status::InProgress,
            description: Some("Parse the flags in the core".to_string()),
            assignee: Some("ui".to_string()),
            project: "Shell".to_string(),
            label: Some("CLI".to_string()),
            ..ticket("in flight")
        },
        Ticket {
            status: Status::Done,
            project: "Shell".to_string(),
            label: Some("CLI".to_string()),
            ..ticket("finished")
        },
        Ticket {
            status: Status::Done,
            archived: true,
            project: "Shell".to_string(),
            label: Some("CLI".to_string()),
            ..ticket("finished and filed away")
        },
        Ticket {
            archived: true,
            project: "Shell".to_string(),
            ..ticket("archived but not done")
        },
    ]
}

fn titles(query: &TicketQuery) -> Vec<String> {
    query
        .apply(&board())
        .into_iter()
        .map(|ticket| ticket.title)
        .collect()
}

#[test]
fn the_default_query_hides_the_archive_and_nothing_else() {
    assert_eq!(
        titles(&TicketQuery::default()),
        [
            "capture the idea",
            "parked work",
            "ready work",
            "in flight",
            "finished",
        ]
    );
}

#[test]
fn the_status_axis_selects_exactly_the_named_statuses_and_empty_means_every_status() {
    assert_eq!(
        titles(&TicketQuery {
            statuses: vec![Status::Ready],
            ..TicketQuery::default()
        }),
        ["ready work"]
    );
    assert_eq!(
        titles(&TicketQuery {
            statuses: vec![Status::Ready, Status::InProgress],
            ..TicketQuery::default()
        }),
        ["ready work", "in flight"]
    );
    assert_eq!(
        titles(&TicketQuery::default()),
        titles(&TicketQuery::default())
    );
}

#[test]
fn the_assignee_axis_selects_a_name_or_the_unowned_tickets() {
    assert_eq!(
        titles(&TicketQuery {
            assignee: AssigneeAxis::Named("ui".to_string()),
            ..TicketQuery::default()
        }),
        ["ready work", "in flight"]
    );
    assert_eq!(
        titles(&TicketQuery {
            assignee: AssigneeAxis::Unassigned,
            ..TicketQuery::default()
        }),
        ["capture the idea", "finished"]
    );
    assert_eq!(
        titles(&TicketQuery {
            assignee: AssigneeAxis::Any,
            ..TicketQuery::default()
        }),
        titles(&TicketQuery::default())
    );
    assert!(
        titles(&TicketQuery {
            assignee: AssigneeAxis::Named("nobody".to_string()),
            ..TicketQuery::default()
        })
        .is_empty()
    );
}

#[test]
fn the_label_axis_selects_a_name_or_no_label_in_any_project() {
    assert_eq!(
        titles(&TicketQuery {
            label: LabelAxis::Named("Core".to_string()),
            ..TicketQuery::default()
        }),
        ["parked work", "ready work"]
    );
    assert_eq!(
        titles(&TicketQuery {
            label: LabelAxis::Unnamed,
            ..TicketQuery::default()
        }),
        ["capture the idea"]
    );
    assert_eq!(
        titles(&TicketQuery {
            label: LabelAxis::Any,
            ..TicketQuery::default()
        }),
        titles(&TicketQuery::default())
    );
}

#[test]
fn the_project_axis_selects_one_project_and_composes_with_no_label() {
    assert_eq!(
        titles(&TicketQuery {
            project: Some("Shell".to_string()),
            ..TicketQuery::default()
        }),
        ["in flight", "finished"]
    );
    assert_eq!(
        titles(&TicketQuery {
            project: Some("Core".to_string()),
            label: LabelAxis::Unnamed,
            ..TicketQuery::default()
        }),
        ["capture the idea"],
        "no label means no label inside the project, not a default area"
    );
    assert!(
        titles(&TicketQuery {
            project: Some("Nowhere".to_string()),
            ..TicketQuery::default()
        })
        .is_empty()
    );
    let parsed =
        TicketQuery::parse(None, None, None, None, Some("Shell"), None, false, false).unwrap();
    assert_eq!(parsed.project.as_deref(), Some("Shell"));
    let unlabelled =
        TicketQuery::parse(None, None, None, None, None, Some(""), false, false).unwrap();
    assert_eq!(unlabelled.label, LabelAxis::Unnamed, "\"\" is no label");
}

#[test]
fn the_text_axis_matches_the_title_and_the_description() {
    assert_eq!(
        titles(&TicketQuery {
            text: Some("FLIGHT".to_string()),
            ..TicketQuery::default()
        }),
        ["in flight"]
    );
    assert_eq!(
        titles(&TicketQuery {
            text: Some("flags".to_string()),
            ..TicketQuery::default()
        }),
        ["in flight"],
        "matched inside a description"
    );
    assert_eq!(
        titles(&TicketQuery {
            text: Some("  ".to_string()),
            ..TicketQuery::default()
        }),
        titles(&TicketQuery::default()),
        "an empty box filters nothing"
    );
    assert!(
        titles(&TicketQuery {
            text: Some("nothing here".to_string()),
            ..TicketQuery::default()
        })
        .is_empty(),
        "no match is an empty success"
    );
}

#[test]
fn the_text_axis_ignores_case_and_accents() {
    let list = vec![ticket("Über die Brücke"), ticket("plain")];
    let find = |text: &str| {
        TicketQuery {
            text: Some(text.to_string()),
            ..TicketQuery::default()
        }
        .apply(&list)
        .into_iter()
        .map(|ticket| ticket.title)
        .collect::<Vec<_>>()
    };
    assert_eq!(find("uber"), ["Über die Brücke"]);
    assert_eq!(find("brücke"), ["Über die Brücke"]);
}

#[test]
fn the_archive_axis_is_three_valued() {
    assert_eq!(
        titles(&TicketQuery {
            archived: Archived::Included,
            ..TicketQuery::default()
        })
        .len(),
        7
    );
    assert_eq!(
        titles(&TicketQuery {
            archived: Archived::Only,
            ..TicketQuery::default()
        }),
        ["finished and filed away", "archived but not done"]
    );
}

#[test]
fn the_axes_are_anded_and_an_empty_result_is_an_empty_list() {
    let query = TicketQuery {
        text: Some("work".to_string()),
        statuses: vec![Status::Ready],
        assignee: AssigneeAxis::Named("ui".to_string()),
        label: LabelAxis::Named("Core".to_string()),
        ..TicketQuery::default()
    };
    assert_eq!(titles(&query), ["ready work"]);

    assert!(
        titles(&TicketQuery {
            statuses: vec![Status::Ready],
            label: LabelAxis::Named("CLI".to_string()),
            ..TicketQuery::default()
        })
        .is_empty()
    );
}

#[test]
fn the_shipped_filter_keeps_meaning_what_it_means_open_done_all() {
    assert_eq!(
        Filter::Open
            .apply(&board())
            .into_iter()
            .map(|ticket| ticket.title)
            .collect::<Vec<_>>(),
        ["capture the idea", "parked work", "ready work", "in flight"]
    );
    assert_eq!(
        Filter::Done
            .apply(&board())
            .into_iter()
            .map(|ticket| ticket.title)
            .collect::<Vec<_>>(),
        ["finished"]
    );
    assert_eq!(
        Filter::All.apply(&board()).len(),
        7,
        "all is everything, the archive included"
    );
}

#[test]
fn parse_defaults_to_the_shipped_open_filter() {
    let query = TicketQuery::parse(None, None, None, None, None, None, false, false).unwrap();
    assert_eq!(query.archived, Archived::Excluded);
    assert_eq!(
        query.done,
        Some(false),
        "open is every unfinished ticket, whatever its workflow's finished key"
    );
    assert!(
        query.statuses.is_empty(),
        "open is the done axis, not a fixed status list"
    );
    assert_eq!(query.assignee, AssigneeAxis::Any);
    assert_eq!(query.label, LabelAxis::Any);
    assert_eq!(query.text, None);
}

#[test]
fn parse_takes_comma_separated_statuses() {
    let statuses = |raw: &str| {
        TicketQuery::parse(None, None, Some(raw), None, None, None, false, false)
            .unwrap()
            .statuses
    };
    assert_eq!(
        statuses("ready,in-progress"),
        [Status::Ready, Status::InProgress]
    );
    assert_eq!(
        statuses(" ready , on-hold "),
        [Status::Ready, Status::OnHold]
    );
    assert_eq!(statuses("ready"), [Status::Ready]);
}

#[test]
fn parse_refuses_a_word_outside_the_six_fixed_statuses() {
    let error = TicketQuery::parse(
        None,
        None,
        Some("ready,blocked"),
        None,
        None,
        None,
        false,
        false,
    )
    .unwrap_err();
    match error {
        DomainError::InvalidStatus(bad) => {
            assert_eq!(bad, "blocked", "the refusal names the unknown word");
            assert!(
                DomainError::InvalidStatus(bad)
                    .message()
                    .contains("in-review"),
                "the refusal names the fixed six"
            );
        }
        other => panic!("expected invalidStatus, got {other:?}"),
    }
}

#[test]
fn the_retired_word_is_not_a_status_the_query_accepts() {
    let error = TicketQuery::parse(None, None, Some("refined"), None, None, None, false, false)
        .unwrap_err();
    match error {
        DomainError::InvalidStatus(bad) => {
            assert_eq!(bad, "refined");
            assert!(
                DomainError::InvalidStatus(bad)
                    .message()
                    .contains("on-hold")
            );
        }
        other => panic!("expected invalidStatus, got {other:?}"),
    }
}

#[test]
fn parse_treats_an_empty_value_as_the_empty_field() {
    let parse = |assignee: Option<&str>, label: Option<&str>| {
        TicketQuery::parse(None, None, None, assignee, None, label, false, false).unwrap()
    };
    assert_eq!(parse(Some(""), None).assignee, AssigneeAxis::Unassigned);
    assert_eq!(
        parse(Some("ui"), None).assignee,
        AssigneeAxis::Named("ui".to_string())
    );
    assert_eq!(parse(None, Some("")).label, LabelAxis::Unnamed);
    assert_eq!(
        parse(None, Some("Core")).label,
        LabelAxis::Named("Core".to_string())
    );
    assert_eq!(
        TicketQuery::parse(None, Some("  "), None, None, None, None, false, false)
            .unwrap()
            .normalized_text(),
        None
    );
}

#[test]
fn parse_keeps_the_shipped_filter_as_sugar_and_the_clis_filters_never_carry_the_archive() {
    assert_eq!(
        TicketQuery::parse(Some("all"), None, None, None, None, None, false, false)
            .unwrap()
            .archived,
        Archived::Excluded
    );
    assert_eq!(
        TicketQuery::parse(Some("done"), None, None, None, None, None, false, false)
            .unwrap()
            .done,
        Some(true)
    );
    assert_eq!(
        TicketQuery::parse(Some("open"), None, None, None, None, None, false, false)
            .unwrap()
            .done,
        Some(false)
    );
    assert!(
        TicketQuery::parse(Some("done"), None, None, None, None, None, false, false)
            .unwrap()
            .statuses
            .is_empty(),
        "the shipped filters are the done axis, not a fixed status list"
    );
}

#[test]
fn the_done_filter_reads_the_status_alone() {
    let tickets = vec![
        Ticket {
            status: Status::Done,
            ..ticket("shipped")
        },
        Ticket {
            status: Status::InProgress,
            ..ticket("doing")
        },
    ];
    assert_eq!(
        TicketQuery {
            done: Some(true),
            ..TicketQuery::default()
        }
        .apply(&tickets)
        .into_iter()
        .map(|ticket| ticket.title)
        .collect::<Vec<_>>(),
        ["shipped"]
    );
    assert_eq!(
        TicketQuery {
            done: Some(false),
            ..TicketQuery::default()
        }
        .apply(&tickets)
        .into_iter()
        .map(|ticket| ticket.title)
        .collect::<Vec<_>>(),
        ["doing"]
    );
}

#[test]
fn the_clis_three_filters_never_carry_the_archive() {
    for filter in [None, Some("open"), Some("done"), Some("all")] {
        assert_eq!(
            TicketQuery::parse(filter, None, None, None, None, None, false, false)
                .unwrap()
                .archived,
            Archived::Excluded
        );
    }
    assert_eq!(
        titles(&TicketQuery::parse(None, None, None, None, None, None, false, false).unwrap()),
        ["capture the idea", "parked work", "ready work", "in flight"]
    );
}

#[test]
fn archived_alone_is_the_archive_statuses_ignored() {
    let query = TicketQuery::parse(None, None, None, None, None, None, true, false).unwrap();
    assert_eq!(query.archived, Archived::Only);
    assert!(query.statuses.is_empty());
    assert_eq!(
        titles(&query),
        ["finished and filed away", "archived but not done"]
    );
}

#[test]
fn archived_named_with_a_filter_joins_that_filter() {
    let all = TicketQuery::parse(Some("all"), None, None, None, None, None, true, false).unwrap();
    assert_eq!(all.archived, Archived::Included);
    assert_eq!(titles(&all).len(), 7, "every ticket, the archive included");

    let done = TicketQuery::parse(Some("done"), None, None, None, None, None, true, false).unwrap();
    assert_eq!(done.archived, Archived::Included);
    assert_eq!(titles(&done), ["finished", "finished and filed away"]);
}

#[test]
fn an_explicit_status_narrows_the_archive_it_was_named_with() {
    let query =
        TicketQuery::parse(None, None, Some("backlog"), None, None, None, true, false).unwrap();
    assert_eq!(query.statuses, [Status::Backlog]);
    assert_eq!(titles(&query), ["archived but not done"]);
}

#[test]
fn the_inbox_is_the_open_non_archived_tickets_assigned_to_human() {
    let tickets = vec![
        Ticket {
            status: Status::Ready,
            assignee: Some(HUMAN.to_string()),
            ..ticket("asked of the person")
        },
        Ticket {
            status: Status::Done,
            assignee: Some(HUMAN.to_string()),
            ..ticket("asked and done")
        },
        Ticket {
            archived: true,
            assignee: Some(HUMAN.to_string()),
            ..ticket("asked and filed away")
        },
        Ticket {
            status: Status::Ready,
            assignee: Some("core".to_string()),
            ..ticket("agent work")
        },
        ticket("nobody's"),
    ];
    assert_eq!(
        TicketQuery::inbox()
            .apply(&tickets)
            .into_iter()
            .map(|ticket| ticket.title)
            .collect::<Vec<_>>(),
        ["asked of the person"]
    );
}

#[test]
fn the_inbox_is_empty_when_nothing_is_assigned_not_an_error() {
    let tickets = vec![Ticket {
        assignee: Some("ui".to_string()),
        ..ticket("agent work")
    }];
    assert!(TicketQuery::inbox().apply(&tickets).is_empty());
}

#[test]
fn the_inbox_is_the_assignee_alone_with_no_answer_block_check() {
    let tickets = vec![
        Ticket {
            status: Status::OnHold,
            description: Some("## Why\n\nwhich option?".to_string()),
            assignee: Some(HUMAN.to_string()),
            ..ticket("still asking")
        },
        Ticket {
            status: Status::OnHold,
            description: Some("## Why\n\nwhich option?\n\nDecided: A".to_string()),
            assignee: Some(HUMAN.to_string()),
            ..ticket("decided in prose")
        },
        Ticket {
            status: Status::OnHold,
            description: Some("The decision is recorded on `F1CEFA57`".to_string()),
            assignee: Some(HUMAN.to_string()),
            ..ticket("inline mention")
        },
    ];
    assert_eq!(
        TicketQuery::inbox()
            .apply(&tickets)
            .into_iter()
            .map(|ticket| ticket.title)
            .collect::<Vec<_>>(),
        ["still asking", "decided in prose", "inline mention"]
    );
}

#[test]
fn the_inbox_lists_every_human_ticket_and_the_agents_read_matches() {
    let answered = Ticket {
        status: Status::OnHold,
        description: Some("Decided: A".to_string()),
        assignee: Some(HUMAN.to_string()),
        ..ticket("decided")
    };
    assert_eq!(
        TicketQuery {
            assignee: AssigneeAxis::Named(HUMAN.to_string()),
            ..TicketQuery::default()
        }
        .apply(std::slice::from_ref(&answered))
        .len(),
        1
    );
    assert_eq!(TicketQuery::default().apply(&[answered]).len(), 1);
}

#[test]
fn parse_rejects_a_bad_filter_or_status_by_name() {
    assert_eq!(
        TicketQuery::parse(Some("bogus"), None, None, None, None, None, false, false),
        Err(DomainError::InvalidFilter("bogus".to_string()))
    );
    assert_eq!(
        TicketQuery::parse(None, None, Some(""), None, None, None, false, false),
        Err(DomainError::InvalidStatus(String::new()))
    );
}

/// A ticket waiting on `blockers`, the derived `blocked` reading the edge alone.
fn waiting(title: &str, status: Status, blockers: &[(uuid::Uuid, Status)]) -> Ticket {
    Ticket {
        status,
        blocked_by: blockers
            .iter()
            .map(|(id, blocker_status)| TicketBlock {
                id: *id,
                reference: None,
                title: "blocker".to_string(),
                status: *blocker_status,
            })
            .collect(),
        ..ticket(title)
    }
}

#[test]
fn blocked_keeps_the_blocked_rows_and_drops_the_rest() {
    let tickets = vec![
        waiting(
            "waits on open work",
            Status::Ready,
            &[(uuid::Uuid::new_v4(), Status::InProgress)],
        ),
        Ticket {
            status: Status::Ready,
            ..ticket("free work")
        },
        waiting(
            "waits on finished work",
            Status::Ready,
            &[(uuid::Uuid::new_v4(), Status::Done)],
        ),
    ];
    let query = TicketQuery {
        blocked_only: true,
        ..TicketQuery::default()
    };
    assert_eq!(
        query
            .apply(&tickets)
            .into_iter()
            .map(|ticket| ticket.title)
            .collect::<Vec<_>>(),
        ["waits on open work"]
    );
    let open = TicketQuery {
        statuses: vec![Status::Ready, Status::InProgress],
        blocked_only: true,
        ..TicketQuery::default()
    };
    assert_eq!(
        open.apply(&tickets)
            .into_iter()
            .map(|ticket| ticket.title)
            .collect::<Vec<_>>(),
        ["waits on open work"]
    );
}

#[test]
fn blocked_combines_with_status() {
    let query =
        TicketQuery::parse(None, None, Some("ready"), None, None, None, false, true).unwrap();
    assert!(query.blocked_only);
    let tickets = vec![
        waiting(
            "blocked and ready",
            Status::Ready,
            &[(uuid::Uuid::new_v4(), Status::Backlog)],
        ),
        waiting(
            "blocked and backlog",
            Status::Backlog,
            &[(uuid::Uuid::new_v4(), Status::Backlog)],
        ),
        Ticket {
            status: Status::Ready,
            ..ticket("ready and free")
        },
    ];
    assert_eq!(
        query
            .apply(&tickets)
            .into_iter()
            .map(|ticket| ticket.title)
            .collect::<Vec<_>>(),
        ["blocked and ready"]
    );
}

#[test]
fn a_row_whose_blocker_is_done_is_not_blocked() {
    let lifted = waiting(
        "lifted",
        Status::Ready,
        &[(uuid::Uuid::new_v4(), Status::Done)],
    );
    assert!(!lifted.blocked());
    assert!(
        TicketQuery {
            blocked_only: true,
            ..TicketQuery::default()
        }
        .apply(&[lifted])
        .is_empty()
    );
}

fn numbered(title: &str, project: &str, key: &str, number: i64) -> Ticket {
    Ticket {
        project: project.to_string(),
        number: Some(number),
        reference: Some(format!("{key}-{number}")),
        ..Ticket::new(title)
    }
}

fn refs() -> Vec<Ticket> {
    vec![
        numbered("editor drops markdown", "Tandem", "TAN", 959),
        numbered("other work", "Tandem", "TAN", 95),
        numbered("shell work", "Shell", "SHL", 959),
    ]
}

fn hits(text: &str, project: Option<&str>) -> Vec<String> {
    TicketQuery {
        text: Some(text.to_string()),
        project: project.map(str::to_string),
        ..TicketQuery::default()
    }
    .apply(&refs())
    .into_iter()
    .map(|ticket| ticket.reference.unwrap())
    .collect()
}

#[test]
fn text_finds_a_ticket_by_its_ref_in_any_case_and_with_edges() {
    for text in ["TAN-959", "tan-959", " TAN-959 "] {
        assert_eq!(hits(text, None), ["TAN-959"], "{text:?}");
    }
}

#[test]
fn a_partial_ref_does_not_hit_by_ref() {
    assert_eq!(hits("TAN-95", None), ["TAN-95"], "exact: not TAN-959");
    assert!(hits("TAN-9599", None).is_empty());
    assert!(hits("TAN-0", None).is_empty());
    assert!(hits("TAN959", None).is_empty());
}

#[test]
fn a_bare_number_is_narrowed_by_the_project_axis() {
    assert_eq!(hits("959", None), ["TAN-959", "SHL-959"]);
    assert_eq!(hits("959", Some("Tandem")), ["TAN-959"]);
    assert_eq!(hits("959", Some("Elsewhere")), Vec::<String>::new());
}

#[test]
fn the_title_and_description_matches_still_hold_beside_the_ref() {
    assert_eq!(hits("markdown", None), ["TAN-959"]);
}
