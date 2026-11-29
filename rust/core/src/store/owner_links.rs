//! The one-time owner link (TAN-905, ADR 0058): a code minted on the server
//! host that signs one browser in as the owner.
//!
//! The code is 32 random bytes, base64url. Only its SHA-256 digest is stored,
//! with an expiry, and a lookup is the indexed digest of a random value. One
//! link lives at a time: issuing deletes every earlier row. Taking deletes the
//! matching unexpired row in one statement, so a code works once even under two
//! concurrent takers. Both writes record in the access record in the same
//! transaction, with no code or digest. Like every credential write they go
//! through [`Store::session_write`]: no revision move, no rolling backup.
//!
//! All SQL lives under the store module (ADR 0009).

use rusqlite::params;

use super::access_record::{AccessActor, append};
use super::members::{base64url, credential_digest};
use super::{Result, Store, StoreError, translate};

/// How long a link lives, in seconds: ten minutes.
pub const OWNER_LINK_SECONDS: i64 = 600;

/// 32 bytes, base64url without padding.
const CODE_LENGTH: usize = 43;

/// Version 17: the live owner link's digest and expiry.
pub(crate) const VERSION_SEVENTEEN: &str = "
CREATE TABLE IF NOT EXISTS owner_links (
    digest TEXT PRIMARY KEY,
    expires_at INTEGER NOT NULL
);
";

/// Whether a value is shaped like a code: exactly 43 base64url characters. A
/// value that is not is refused before any lookup.
pub fn owner_link_shape(code: &str) -> bool {
    code.len() == CODE_LENGTH
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

impl Store {
    /// Mint the owner link: drop every earlier one, store the new code's digest
    /// with `expires_at = now + 600` and record `owner link issued` (actor
    /// `owner`, door `cli`), in one transaction. Returns the code, once.
    pub fn owner_link_issue(&self, now: i64) -> Result<String> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)
            .map_err(|_| StoreError::Io("the system random source is unavailable".to_string()))?;
        let code = base64url(&bytes);
        let digest = credential_digest(&code);
        self.session_write(|connection| {
            connection
                .execute("DELETE FROM owner_links", [])
                .map_err(|error| translate(error, connection))?;
            connection
                .execute(
                    "INSERT INTO owner_links (digest, expires_at) VALUES (?1, ?2)",
                    params![digest, now + OWNER_LINK_SECONDS],
                )
                .map_err(|error| translate(error, connection))?;
            append(
                connection,
                &AccessActor::owner(),
                "owner link issued",
                None,
                None,
                Some("cli"),
                now,
            )?;
            Ok(())
        })?;
        Ok(code)
    }

    /// Spend a code: `true` when it matched a live row, which one statement
    /// deletes (so it works once), with `owner link used` recorded in the same
    /// transaction. Expired rows are swept here too. A code of the wrong shape
    /// is `false` without a lookup.
    pub fn owner_link_take(&self, code: &str, now: i64) -> Result<bool> {
        if !owner_link_shape(code) {
            return Ok(false);
        }
        let digest = credential_digest(code);
        self.session_write(|connection| {
            connection
                .execute("DELETE FROM owner_links WHERE expires_at <= ?1", [now])
                .map_err(|error| translate(error, connection))?;
            let taken = connection
                .execute("DELETE FROM owner_links WHERE digest = ?1", [&digest])
                .map_err(|error| translate(error, connection))?;
            if taken == 0 {
                return Ok(false);
            }
            append(
                connection,
                &AccessActor::owner(),
                "owner link used",
                None,
                None,
                Some("board"),
                now,
            )?;
            Ok(true)
        })
    }
}
