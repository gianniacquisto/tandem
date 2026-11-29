//! The browser sessions a token-mode `tandem serve` keeps (ADR 0049).
//!
//! A session is one row of `browser_sessions`: the keyed digest of the id the
//! browser holds, when it was minted and when it was last used. The id itself
//! is never stored, and the digest is keyed with the token's in-memory digest
//! by the caller, so a changed token matches no row.
//!
//! **A session row is not board data.** Its writes go through
//! [`Store::session_write`], not [`Store::write`]: they never move the store's
//! revision (so signing in wakes no `/events` stream) and never arm the rolling
//! backup. They still migrate the store lazily, as every write does.
//!
//! All SQL lives under the store module (ADR 0009); serve holds none.

use rusqlite::{Connection, OptionalExtension, params};

use super::members::Member;
use super::schema::{self, has_table};
use super::{
    Actor, Result, Store, backup_database, begin_immediate, commit, enter_gate, open,
    sweep_orphans, switch_to_wal, translate, write_gate,
};

/// A session unused this long is gone: 30 days since last use.
pub const SESSION_IDLE_SECONDS: i64 = 30 * 24 * 60 * 60;

/// Last use is rewritten at most this often per session.
pub const SESSION_TOUCH_SECONDS: i64 = 24 * 60 * 60;

/// What a lookup found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCheck {
    /// No such row, an expired one, or a store with no table yet.
    Missing,
    /// A live session; its last use was not rewritten.
    Valid,
    /// A live session whose last use was rewritten now, so the cookie's
    /// lifetime is refreshed with it.
    Refreshed,
}

/// What a session lookup found: the check, and the member the session belongs
/// to (`None` for an owner session).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionLookup {
    pub check: SessionCheck,
    pub member: Option<Member>,
    /// The ceiling the session ends at (a single sign-in's `ends_at`), when it
    /// has one. An owner or sign-in-key session has none.
    pub ends_at: Option<i64>,
}

impl SessionLookup {
    fn missing() -> Self {
        Self {
            check: SessionCheck::Missing,
            member: None,
            ends_at: None,
        }
    }
}

/// Version 13: the browser sessions. Only a keyed digest, no member or owner
/// column (version 14 adds the nullable `member_id`).
pub(crate) const VERSION_THIRTEEN: &str = "
CREATE TABLE IF NOT EXISTS browser_sessions (
    digest TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL
);
";

impl Store {
    /// A write that is not board data: the lazy migration and the one
    /// transaction of [`Store::write`], and neither the revision bump nor the
    /// rolling backup.
    pub(super) fn session_write<T>(
        &self,
        body: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        self.home().ensure().map_err(|error| {
            super::StoreError::Io(format!(
                "could not create the home {}: {error}",
                self.home().directory().display()
            ))
        })?;
        let gate = write_gate(self.home().directory());
        let _gate = enter_gate(&gate, self.home().directory(), self.gate_timeout)?;
        sweep_orphans(self.home().directory());
        let database = self.database();
        let existed = database.exists();
        let connection = open(&database)?;
        schema::refuse_legacy(&connection)?;
        switch_to_wal(&connection)?;
        if existed && schema::behind(&connection)? {
            backup_database(&database, &self.backup())?;
        }
        schema::migrate(&connection, &Actor::Human)?;
        begin_immediate(&connection)?;
        match body(&connection) {
            Ok(value) => {
                commit(&connection)?;
                Ok(value)
            }
            Err(error) => {
                let _ = connection.execute_batch("ROLLBACK");
                Err(error)
            }
        }
    }

    /// Mint an owner session: insert its digest, drop the one the browser
    /// presented (a login replaces it) and sweep every expired row.
    pub fn browser_session_open(
        &self,
        digest: &str,
        replacing: Option<&str>,
        now: i64,
    ) -> Result<()> {
        self.browser_session_open_for(digest, replacing, now, None)
            .map(|_| ())
    }

    /// Mint a session for `member` (by name), or an owner session with `None`.
    /// `false` means the named member is not live and nothing was stored, so a
    /// removal that lands between a sign-in key check and this write signs
    /// nobody in. The one function every door that signs a member in calls.
    pub fn browser_session_open_for(
        &self,
        digest: &str,
        replacing: Option<&str>,
        now: i64,
        member: Option<&str>,
    ) -> Result<bool> {
        self.browser_session_open_until(digest, replacing, now, member, None)
    }

    /// [`Store::browser_session_open_for`] with a ceiling: `ends_at` is the
    /// second the session ends whatever its use (a provider sign-in, ADR 0058).
    pub fn browser_session_open_until(
        &self,
        digest: &str,
        replacing: Option<&str>,
        now: i64,
        member: Option<&str>,
        ends_at: Option<i64>,
    ) -> Result<bool> {
        self.session_write(|connection| {
            sweep(connection, now)?;
            let member_id = match member {
                None => None,
                Some(name) => match super::members::live_member_id(connection, name)? {
                    Some(id) => Some(id),
                    None => return Ok(false),
                },
            };
            if let Some(old) = replacing {
                connection
                    .execute("DELETE FROM browser_sessions WHERE digest = ?1", [old])
                    .map_err(|error| translate(error, connection))?;
            }
            connection
                .execute(
                    "INSERT OR REPLACE INTO browser_sessions
                        (digest, created_at, last_used_at, member_id, ends_at)
                     VALUES (?1, ?2, ?2, ?3, ?4)",
                    params![digest, now, member_id, ends_at],
                )
                .map_err(|error| translate(error, connection))?;
            Ok(true)
        })
    }

    /// Look a session up. A read never migrates, so a store with no table, or
    /// no database, answers [`SessionCheck::Missing`], never an error. With
    /// `touch`, a live session last used a day or more ago is rewritten.
    pub fn browser_session_check(
        &self,
        digest: &str,
        now: i64,
        touch: bool,
    ) -> Result<SessionCheck> {
        self.browser_session_lookup(digest, now, touch)
            .map(|lookup| lookup.check)
    }

    /// [`Store::browser_session_check`] and the member the session belongs to:
    /// `None` is an owner session, including every row a v13 store holds. A
    /// session whose member is removed, or whose member tables cannot be read,
    /// is [`SessionCheck::Missing`] (fail closed).
    pub fn browser_session_lookup(
        &self,
        digest: &str,
        now: i64,
        touch: bool,
    ) -> Result<SessionLookup> {
        let found = self
            .read(|connection| {
                if !has_table(connection, "browser_sessions")? {
                    return Ok(None);
                }
                let member_column =
                    schema::has_column(connection, "browser_sessions", "member_id")?;
                let ends_column = schema::has_column(connection, "browser_sessions", "ends_at")?;
                let query = format!(
                    "SELECT last_used_at, {}, {} FROM browser_sessions WHERE digest = ?1",
                    if member_column { "member_id" } else { "NULL" },
                    if ends_column { "ends_at" } else { "NULL" },
                );
                let row = connection
                    .query_row(&query, [digest], |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, Option<i64>>(1)?,
                            row.get::<_, Option<i64>>(2)?,
                        ))
                    })
                    .optional()
                    .map_err(|error| translate(error, connection))?;
                let Some((last_used, member_id, ends_at)) = row else {
                    return Ok(None);
                };
                // A ceiling passed ends the session whatever its use.
                if ends_at.is_some_and(|end| end <= now) {
                    return Ok(None);
                }
                let member = match member_id {
                    None => None,
                    Some(id) => match super::members::live_member_by_id(connection, id) {
                        Ok(Some(member)) => Some(member),
                        // A removed member, or tables that cannot be read.
                        Ok(None) | Err(_) => return Ok(None),
                    },
                };
                Ok(Some((last_used, member, ends_at)))
            })?
            .flatten();
        let Some((last_used, member, ends_at)) = found else {
            return Ok(SessionLookup::missing());
        };
        if now - last_used > SESSION_IDLE_SECONDS {
            return Ok(SessionLookup::missing());
        }
        if !touch || now - last_used < SESSION_TOUCH_SECONDS {
            return Ok(SessionLookup {
                check: SessionCheck::Valid,
                member,
                ends_at,
            });
        }
        let touched = self.session_write(|connection| {
            connection
                .execute(
                    "UPDATE browser_sessions SET last_used_at = ?2
                     WHERE digest = ?1 AND last_used_at < ?2",
                    params![digest, now],
                )
                .map_err(|error| translate(error, connection))
        });
        // A touch that loses the lock is not a sign-out: the session is live.
        Ok(SessionLookup {
            check: match touched {
                Ok(_) => SessionCheck::Refreshed,
                Err(_) => SessionCheck::Valid,
            },
            member,
            ends_at,
        })
    }

    /// When the session behind `digest` was minted and last used, as whole
    /// seconds: `None` for no such row, a store with no table, or an expired
    /// session. A read: it never migrates and never touches the row. The Account
    /// page shows these two times to the person who holds the session.
    pub fn browser_session_times(&self, digest: &str, now: i64) -> Result<Option<(i64, i64)>> {
        let found = self
            .read(|connection| {
                if !has_table(connection, "browser_sessions")? {
                    return Ok(None);
                }
                let ceiling = if schema::has_column(connection, "browser_sessions", "ends_at")? {
                    "AND (ends_at IS NULL OR ends_at > ?2)"
                } else {
                    "AND ?2 IS NOT NULL"
                };
                connection
                    .query_row(
                        &format!(
                            "SELECT created_at, last_used_at FROM browser_sessions
                             WHERE digest = ?1 {ceiling}"
                        ),
                        params![digest, now],
                        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                    )
                    .optional()
                    .map_err(|error| translate(error, connection))
            })?
            .flatten();
        Ok(found.filter(|(_, last_used)| now - last_used <= SESSION_IDLE_SECONDS))
    }

    /// End a session: delete its row.
    pub fn browser_session_close(&self, digest: &str) -> Result<()> {
        self.session_write(|connection| {
            connection
                .execute("DELETE FROM browser_sessions WHERE digest = ?1", [digest])
                .map_err(|error| translate(error, connection))?;
            Ok(())
        })
    }

    /// Delete every expired row, when the table exists. A store with no table
    /// is left alone: a sweep never migrates a home on its own.
    pub fn browser_sessions_sweep(&self, now: i64) -> Result<usize> {
        let has = self
            .read(|connection| has_table(connection, "browser_sessions"))?
            .unwrap_or(false);
        if !has {
            return Ok(0);
        }
        self.session_write(|connection| sweep(connection, now))
    }
}

fn sweep(connection: &Connection, now: i64) -> Result<usize> {
    connection
        .execute(
            "DELETE FROM browser_sessions
             WHERE last_used_at < ?1 OR (ends_at IS NOT NULL AND ends_at <= ?2)",
            params![now - SESSION_IDLE_SECONDS, now],
        )
        .map_err(|error| translate(error, connection))
}
