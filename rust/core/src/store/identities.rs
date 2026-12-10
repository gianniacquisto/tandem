//! The email a member signs in with and the identities linked to them (TAN-906,
//! ADR 0058).
//!
//! A member may hold one **email**, stored trimmed and lowercased and unique among
//! live members (a partial index, so a removed member releases it). A member's
//! **identity** at a provider is the `(issuer, subject)` pair that provider
//! reports: one pair per provider. The first sign-in through a provider whose
//! verified email equals a live member's address links the pair to that member;
//! later sign-ins match on the pair alone, so a changed email at the provider
//! does not move the member. Removing a member deletes their links.
//!
//! The access record names neither an address nor a subject: an email change
//! records the event alone, and a link records the issuer's host.
//!
//! Like every credential write these go through [`Store::session_write`], so
//! they move neither the revision nor the rolling backup. All SQL lives under
//! the store module (ADR 0009).

use rusqlite::{Connection, OptionalExtension, params};

use super::access_record::{AccessActor, append};
use super::members::{
    Member, MemberError, Role, live_member_by_id, live_member_id, member_from, member_name_rule,
    names_taken,
};
use super::schema::{has_column, has_table};
use super::{Result, Store, translate};

/// Version 18: the member's email, the linked identities and the ceiling a
/// browser session may carry (`ends_at`, null for an owner or key session).
pub(crate) const VERSION_EIGHTEEN: &str = "
ALTER TABLE members ADD COLUMN email TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS members_email_live ON members (email)
    WHERE removed_at IS NULL AND email IS NOT NULL;
CREATE TABLE IF NOT EXISTS member_identities (
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    member_id INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (issuer, subject),
    UNIQUE (member_id, issuer)
);
ALTER TABLE browser_sessions ADD COLUMN ends_at INTEGER;
";

/// The longest address kept, as the mail standards bound it.
const MAX_EMAIL_CHARS: usize = 254;

/// An email in the form the store keeps: trimmed and lowercased.
pub fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

/// The rule an address breaks, or `None` for one worth storing. The check is
/// deliberately small: one `@`, something either side, no space or control
/// character, a dot in the domain. A provider's verified address is the proof;
/// this only keeps a typo out of the table.
pub fn email_rule(email: &str) -> Option<&'static str> {
    const RULE: &str = "must look like name@example.com";
    if email.is_empty() || email.chars().count() > MAX_EMAIL_CHARS {
        return Some(RULE);
    }
    if email
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Some(RULE);
    }
    let Some((local, domain)) = email.split_once('@') else {
        return Some(RULE);
    };
    if local.is_empty()
        || domain.contains('@')
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
    {
        return Some(RULE);
    }
    None
}

/// The host of an issuer URL, the one thing the access record keeps of it.
pub fn issuer_host(issuer: &str) -> &str {
    let rest = issuer.split_once("://").map_or(issuer, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// A live member's email and the hosts of the issuers they are linked at.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemberSignIn {
    pub email: Option<String>,
    pub providers: Vec<String>,
}

impl Store {
    /// Add a member who signs in by `email`: the name may be empty, and is then
    /// proposed from the address. See [`Store::member_add_by`].
    pub fn member_add_with_email_by(
        &self,
        name: &str,
        role: Role,
        email: Option<&str>,
        now: i64,
        by: &AccessActor,
    ) -> std::result::Result<Member, MemberError> {
        let email = match email.map(normalize_email).filter(|value| !value.is_empty()) {
            Some(value) => {
                if let Some(rule) = email_rule(&value) {
                    return Err(MemberError::EmailInvalid(rule));
                }
                Some(value)
            }
            None => None,
        };
        if !name.is_empty()
            && let Some(rule) = member_name_rule(name)
        {
            return Err(MemberError::Invalid(rule));
        }
        self.session_write(|connection| {
            let name = if name.is_empty() {
                let Some(email) = email.as_deref() else {
                    return Ok(Err(MemberError::Invalid(
                        "must be 1 to 64 lowercase letters, digits or hyphens",
                    )));
                };
                super::members::member_name_from_email(email, &|candidate| {
                    names_taken(connection, candidate).unwrap_or(true)
                })
            } else {
                name.to_string()
            };
            if let Some(email) = email.as_deref()
                && email_live_elsewhere(connection, email, None)?
            {
                return Ok(Err(MemberError::EmailTaken));
            }
            let added = super::members::insert_member(connection, &name, role, now, by)?;
            let member = match added {
                Ok(member) => member,
                Err(error) => return Ok(Err(error)),
            };
            if let Some(email) = email.as_deref() {
                connection
                    .execute(
                        "UPDATE members SET email = ?2 WHERE id = ?1",
                        params![member.id, email],
                    )
                    .map_err(|error| translate(error, connection))?;
                append(
                    connection,
                    by,
                    "member-email-set",
                    Some(&member.name),
                    None,
                    None,
                    now,
                )?;
            }
            Ok(Ok(member))
        })?
    }

    /// Set a live member's email, or clear it with `None`. `Ok(false)` when
    /// there is no such live member or nothing changed. Changing an email never
    /// unlinks an identity already linked. The access record gets the event and
    /// never the address.
    pub fn member_set_email_by(
        &self,
        name: &str,
        email: Option<&str>,
        now: i64,
        by: &AccessActor,
    ) -> std::result::Result<bool, MemberError> {
        let email = match email.map(normalize_email).filter(|value| !value.is_empty()) {
            Some(value) => {
                if let Some(rule) = email_rule(&value) {
                    return Err(MemberError::EmailInvalid(rule));
                }
                Some(value)
            }
            None => None,
        };
        self.session_write(|connection| {
            let Some(id) = live_member_id(connection, name)? else {
                return Ok(Ok(false));
            };
            let current: Option<String> = connection
                .query_row("SELECT email FROM members WHERE id = ?1", [id], |row| {
                    row.get(0)
                })
                .map_err(|error| translate(error, connection))?;
            if current == email {
                return Ok(Ok(false));
            }
            if let Some(email) = email.as_deref()
                && email_live_elsewhere(connection, email, Some(id))?
            {
                return Ok(Err(MemberError::EmailTaken));
            }
            connection
                .execute(
                    "UPDATE members SET email = ?2 WHERE id = ?1",
                    params![id, email],
                )
                .map_err(|error| translate(error, connection))?;
            append(
                connection,
                by,
                "member-email-set",
                Some(name),
                email.is_none().then_some("cleared"),
                None,
                now,
            )?;
            Ok(Ok(true))
        })?
    }

    /// A live member's email and the hosts of the providers they are linked at.
    /// A store that predates the columns reads as none.
    pub fn member_sign_in(&self, name: &str) -> Result<MemberSignIn> {
        Ok(self
            .read(|connection| {
                if !has_table(connection, "members")?
                    || !has_column(connection, "members", "email")?
                {
                    return Ok(MemberSignIn::default());
                }
                let row: Option<(i64, Option<String>)> = connection
                    .query_row(
                        "SELECT id, email FROM members WHERE name = ?1 AND removed_at IS NULL",
                        [name],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()
                    .map_err(|error| translate(error, connection))?;
                let Some((id, email)) = row else {
                    return Ok(MemberSignIn::default());
                };
                let providers = providers_of(connection, id)?;
                Ok(MemberSignIn { email, providers })
            })?
            .unwrap_or_default())
    }

    /// Whom a verified sign-in at a provider is. A live member already linked to
    /// `(issuer, subject)` is that member. Otherwise a live member whose email
    /// equals `email` and who has no link for this issuer is linked, then is
    /// that member. Otherwise nobody. The match and the link are one write.
    pub fn member_for_identity(
        &self,
        issuer: &str,
        subject: &str,
        email: &str,
        now: i64,
    ) -> Result<Option<Member>> {
        let email = normalize_email(email);
        self.session_write(|connection| {
            let linked: Option<i64> = connection
                .query_row(
                    "SELECT member_id FROM member_identities WHERE issuer = ?1 AND subject = ?2",
                    params![issuer, subject],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|error| translate(error, connection))?;
            if let Some(id) = linked {
                return live_member_by_id(connection, id);
            }
            if email.is_empty() {
                return Ok(None);
            }
            let found: Option<Member> = connection
                .query_row(
                    "SELECT m.id, m.name, m.role FROM members m
                     WHERE m.email = ?1 AND m.removed_at IS NULL
                       AND NOT EXISTS (SELECT 1 FROM member_identities i
                                       WHERE i.member_id = m.id AND i.issuer = ?2)",
                    params![email, issuer],
                    member_from,
                )
                .optional()
                .map_err(|error| translate(error, connection))?
                .flatten();
            let Some(member) = found else {
                return Ok(None);
            };
            connection
                .execute(
                    "INSERT INTO member_identities (issuer, subject, member_id, created_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![issuer, subject, member.id, now],
                )
                .map_err(|error| translate(error, connection))?;
            append(
                connection,
                &AccessActor::member_session(&member.name),
                "identity-linked",
                Some(&member.name),
                Some(issuer_host(issuer)),
                None,
                now,
            )?;
            Ok(Some(member))
        })
    }
}

/// Whether a live member other than `except` holds `email`.
fn email_live_elsewhere(connection: &Connection, email: &str, except: Option<i64>) -> Result<bool> {
    connection
        .query_row(
            "SELECT 1 FROM members WHERE email = ?1 AND removed_at IS NULL
               AND (?2 IS NULL OR id <> ?2)",
            params![email, except],
            |_| Ok(true),
        )
        .optional()
        .map_err(|error| translate(error, connection))
        .map(|row| row.unwrap_or(false))
}

/// The hosts of the issuers a member is linked at, in the order linked.
pub(super) fn providers_of(connection: &Connection, member_id: i64) -> Result<Vec<String>> {
    if !has_table(connection, "member_identities")? {
        return Ok(Vec::new());
    }
    let mut statement = connection
        .prepare(
            "SELECT issuer FROM member_identities WHERE member_id = ?1 ORDER BY created_at, issuer",
        )
        .map_err(|error| translate(error, connection))?;
    let rows = statement
        .query_map([member_id], |row| row.get::<_, String>(0))
        .map_err(|error| translate(error, connection))?;
    let mut hosts = Vec::new();
    for row in rows {
        hosts.push(issuer_host(&row.map_err(|error| translate(error, connection))?).to_string());
    }
    Ok(hosts)
}
