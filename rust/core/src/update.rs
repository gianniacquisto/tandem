//! The release a newer `tandem` comes from: the lookup, the apply and the
//! once-a-day notice (TAN-968).
//!
//! One module serves the three doors that ask "is there a newer release?": the
//! `tandem update` verb, the CLI's new-version notice and the board's header
//! notice (TAN-970). They share [`latest`] and one cache, so the answer cannot
//! differ between them.
//!
//! - **The lookup** follows `<base>/latest` to its `/tag/vX.Y.Z` redirect, the
//!   way `install.sh` does, and never calls the GitHub API (its budget is 60
//!   requests an hour). `<base>` is `TANDEM_BASE_URL`, else the project's
//!   releases page, the same name and default the installers read.
//! - **The apply** downloads this platform's archive and `SHA256SUMS`, checks
//!   the archive's own digest line, takes only the `tandem` member, writes it to
//!   a temp file beside the target, runs it with `--version`, and only then
//!   renames it over the target. Every failure before the rename removes the
//!   temp file and leaves the target as it was.
//! - **The notice** is a pure decision over the cached answer
//!   (`<home>/update-check.json`), the running version, the clock and the
//!   suppressions, so the CLI only gathers the facts and prints the line.

use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ureq::ResponseExt;

use crate::store;

/// The variable that names where releases live; the installers read it too.
pub const BASE_URL_VARIABLE: &str = "TANDEM_BASE_URL";

/// The project's releases page, the default `<base>`.
pub const DEFAULT_BASE_URL: &str = "https://github.com/gianniacquisto/tandem/releases";

/// Set to any non-empty value, it stops the notice and its network check.
pub const NO_CHECK_VARIABLE: &str = "TANDEM_NO_UPDATE_CHECK";

/// The cached answer of the last lookup, in the home.
pub const CACHE_FILE: &str = "update-check.json";

/// How old the cached answer may be before a new check runs.
pub const CHECK_INTERVAL_SECONDS: i64 = 86_400;

/// The lookup's timeout for the background check: the command never waits on
/// it, so this only bounds how long the check's own process lives.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(5);

/// The ceiling on a downloaded archive and on the unpacked binary.
const ARCHIVE_CAP: u64 = 256 * 1024 * 1024;

/// The ceiling on the digest manifest.
const SUMS_CAP: u64 = 1024 * 1024;

/// The timeout on each download: an archive is tens of megabytes.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

// MARK: - Versions

/// A release version: the `X.Y.Z` triple a tag names, compared numerically.
/// Nothing else is a release version here: no pre-release suffix, no build
/// metadata, so no semver crate is needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
}

impl Version {
    /// `X.Y.Z` or `vX.Y.Z`, three runs of ASCII digits; anything else is `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let mut parts = text.split('.');
        let mut next = || -> Option<u64> {
            let part = parts.next()?;
            if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            part.parse().ok()
        };
        let version = Self {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The release this build was stamped with, or `None` for a build from
/// source: the release workflow sets `TANDEM_VERSION` at compile time, and a
/// dev build has nothing to update from.
pub fn stamped() -> Option<Version> {
    option_env!("TANDEM_VERSION").and_then(Version::parse)
}

// MARK: - Where releases live

/// `<base>`: the variable's value without a trailing slash, else the default.
pub fn base_url(variable: Option<&str>) -> String {
    match variable.map(str::trim) {
        Some(value) if !value.is_empty() => value.trim_end_matches('/').to_string(),
        _ => DEFAULT_BASE_URL.to_string(),
    }
}

/// The archive suffix for an OS and architecture as Rust names them
/// (`std::env::consts`), mapped the way `install.sh` maps `uname`. Windows and
/// every other pair have no `.tar.gz` and answer `None`.
pub fn platform(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("darwin-arm64"),
        ("macos", "x86_64") => Some("darwin-x86_64"),
        ("linux", "x86_64") => Some("linux-x86_64"),
        ("linux", "aarch64") => Some("linux-arm64"),
        _ => None,
    }
}

/// The release asset name, as `Scripts/stage-release-assets.sh` publishes it.
pub fn archive_name(version: Version, platform: &str) -> String {
    format!("tandem-{version}-{platform}.tar.gz")
}

// MARK: - Failures

/// Why an update did not happen. Each carries the detail its message names;
/// none of them has touched the installed binary.
#[derive(Debug)]
pub enum UpdateError {
    /// `<base>/latest` did not lead to a release tag.
    Lookup(String),
    /// A release asset could not be fetched.
    Download(String),
    /// `SHA256SUMS` has no line for the archive.
    DigestMissing(String),
    /// The archive's line is not 64 lowercase hex.
    DigestMalformed(String),
    /// The archive's bytes do not match its line.
    DigestMismatch(String),
    /// The archive is unreadable, or its `tandem` member is missing, doubled,
    /// not a regular file, or beside a member with an unsafe path.
    Archive(String),
    /// The new binary did not answer `--version` with the target.
    SmokeTest(String),
    /// The temp file or the rename failed.
    Write(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lookup(detail) => {
                write!(formatter, "could not find the latest release: {detail}")
            }
            Self::Download(detail) => write!(formatter, "the download failed: {detail}"),
            Self::DigestMissing(name) => write!(
                formatter,
                "SHA256SUMS has no digest line for {name}; refusing"
            ),
            Self::DigestMalformed(name) => write!(
                formatter,
                "the digest for {name} is not 64 lowercase hex; refusing"
            ),
            Self::DigestMismatch(name) => write!(
                formatter,
                "checksum mismatch for {name}; refusing before anything is written"
            ),
            Self::Archive(detail) => write!(formatter, "the archive is not usable: {detail}"),
            Self::SmokeTest(detail) => write!(
                formatter,
                "the new binary failed its smoke test, so it was not installed: {detail}"
            ),
            Self::Write(detail) => write!(formatter, "could not replace the binary: {detail}"),
        }
    }
}

// MARK: - The lookup

/// The newest release: `<base>/latest` followed through its redirects, and the
/// tag read off the last path segment of where it landed.
pub fn latest(base: &str, timeout: Duration) -> Result<Version, UpdateError> {
    let url = format!("{base}/latest");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .build()
        .into();
    let response = agent
        .get(&url)
        .call()
        .map_err(|error| UpdateError::Lookup(format!("{url}: {error}")))?;
    let landed = response.get_uri().path().trim_end_matches('/');
    let tag = landed
        .rsplit_once("/tag/")
        .map(|(_, tag)| tag)
        .filter(|tag| tag.starts_with('v'))
        .and_then(Version::parse);
    tag.ok_or_else(|| UpdateError::Lookup(format!("{url} did not redirect to a release tag")))
}

// MARK: - The apply

/// Replace `target` with release `version` for `platform`, from `base`.
///
/// The order is the contract: download, verify the digest, unpack the one
/// member, write it beside the target, smoke-test it, rename. Nothing is written
/// beside the target before the digest has matched, and the target is touched
/// only by the final rename.
pub fn apply(
    base: &str,
    version: Version,
    platform: &str,
    target: &Path,
) -> Result<(), UpdateError> {
    let name = archive_name(version, platform);
    let folder = format!("{base}/download/v{version}");
    let sums = download(&format!("{folder}/SHA256SUMS"), SUMS_CAP)?;
    let archive = download(&format!("{folder}/{name}"), ARCHIVE_CAP)?;
    verify(&String::from_utf8_lossy(&sums), &name, &archive)?;
    let binary = extract(&archive)?;
    install(&binary, version, target)
}

/// One asset's bytes, capped.
fn download(url: &str, cap: u64) -> Result<Vec<u8>, UpdateError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .build()
        .into();
    let mut response = agent
        .get(url)
        .call()
        .map_err(|error| UpdateError::Download(format!("{url}: {error}")))?;
    response
        .body_mut()
        .with_config()
        .limit(cap)
        .read_to_vec()
        .map_err(|error| UpdateError::Download(format!("{url}: {error}")))
}

/// The archive's own line in `sums`, and only it: the manifest also covers
/// assets that are not on this machine, so the whole file cannot be checked.
fn verify(sums: &str, name: &str, archive: &[u8]) -> Result<(), UpdateError> {
    let digest = sums
        .lines()
        .find_map(|line| {
            let mut fields = line.split_whitespace();
            let digest = fields.next()?;
            (fields.next()? == name).then_some(digest)
        })
        .ok_or_else(|| UpdateError::DigestMissing(name.to_string()))?;
    let well_formed = digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    if !well_formed {
        return Err(UpdateError::DigestMalformed(name.to_string()));
    }
    let actual: String = Sha256::digest(archive)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual != digest {
        return Err(UpdateError::DigestMismatch(name.to_string()));
    }
    Ok(())
}

/// The bytes of the archive's one `tandem` member. The archive's paths never
/// name a destination: the member is read into memory and the caller decides
/// where it goes. A member with an absolute or `..` path is a malformed
/// archive and refuses the whole of it, as does a second `tandem`.
fn extract(archive: &[u8]) -> Result<Vec<u8>, UpdateError> {
    let unreadable = |error: io::Error| UpdateError::Archive(error.to_string());
    let mut reader = tar::Archive::new(GzDecoder::new(archive));
    let mut found: Option<Vec<u8>> = None;
    for entry in reader.entries().map_err(unreadable)? {
        let mut entry = entry.map_err(unreadable)?;
        let path = entry.path().map_err(unreadable)?.into_owned();
        let safe = path
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)));
        if !safe {
            return Err(UpdateError::Archive(format!(
                "a member has an unsafe path: {}",
                path.display()
            )));
        }
        if path != Path::new("tandem") {
            continue;
        }
        if found.is_some() {
            return Err(UpdateError::Archive(
                "it carries more than one `tandem`".to_string(),
            ));
        }
        if entry.header().entry_type() != tar::EntryType::Regular {
            return Err(UpdateError::Archive(
                "its `tandem` is not a regular file".to_string(),
            ));
        }
        let mut bytes = Vec::new();
        (&mut entry)
            .take(ARCHIVE_CAP + 1)
            .read_to_end(&mut bytes)
            .map_err(unreadable)?;
        if bytes.len() as u64 > ARCHIVE_CAP {
            return Err(UpdateError::Archive(
                "its `tandem` is too large".to_string(),
            ));
        }
        found = Some(bytes);
    }
    found.ok_or_else(|| UpdateError::Archive("it carries no `tandem`".to_string()))
}

/// Removes the temp file when dropped, unless the rename consumed it.
struct TempFile {
    path: PathBuf,
    armed: bool,
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Write `binary` to a temp file beside `target`, smoke-test it, and rename it
/// over `target`.
fn install(binary: &[u8], version: Version, target: &Path) -> Result<(), UpdateError> {
    let directory = target
        .parent()
        .ok_or_else(|| UpdateError::Write(format!("{} has no directory", target.display())))?;
    let mut temp = create_temp(directory)?;
    let written = (|| -> io::Result<()> {
        let mut file = fs::OpenOptions::new().write(true).open(&temp.path)?;
        file.write_all(binary)?;
        file.sync_all()
    })();
    written.map_err(|error| UpdateError::Write(format!("{}: {error}", temp.path.display())))?;
    smoke_test(&temp.path, version)?;
    fs::rename(&temp.path, target)
        .map_err(|error| UpdateError::Write(format!("{}: {error}", target.display())))?;
    temp.armed = false;
    Ok(())
}

/// A new, empty, executable file in `directory`, named so it cannot collide
/// with another run's.
fn create_temp(directory: &Path) -> Result<TempFile, UpdateError> {
    let mut last = None;
    for attempt in 0..16u32 {
        let mut nonce = [0u8; 8];
        let _ = getrandom::fill(&mut nonce);
        let nonce: String = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
        let path = directory.join(format!(
            ".tandem-update-{}-{attempt}-{nonce}",
            std::process::id()
        ));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o755);
        }
        match options.open(&path) {
            Ok(_) => {
                #[cfg(unix)]
                {
                    // The mode above is masked by the umask; the binary is 0755
                    // whatever it is.
                    use std::os::unix::fs::PermissionsExt;
                    let set = fs::set_permissions(&path, fs::Permissions::from_mode(0o755));
                    if let Err(error) = set {
                        let _ = fs::remove_file(&path);
                        return Err(UpdateError::Write(format!("{}: {error}", path.display())));
                    }
                }
                return Ok(TempFile { path, armed: true });
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = Some(error),
            Err(error) => {
                return Err(UpdateError::Write(format!(
                    "{}: {error}",
                    directory.display()
                )));
            }
        }
    }
    Err(UpdateError::Write(format!(
        "{}: {}",
        directory.display(),
        last.map_or_else(|| "no temp name was free".to_string(), |e| e.to_string())
    )))
}

/// Run `path --version` (an argument list, never a shell string) and require
/// `tandem <version>`.
fn smoke_test(path: &Path, version: Version) -> Result<(), UpdateError> {
    let want = format!("tandem {version}");
    let mut attempts = 0;
    let output = loop {
        let run = Command::new(path)
            .arg("--version")
            .env(NO_CHECK_VARIABLE, "1")
            .stdin(Stdio::null())
            .output();
        match run {
            // Another thread of this process may hold the fresh file open for
            // the instant between its fork and exec ("text file busy"); a
            // moment later the exec goes through.
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy && attempts < 20 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(UpdateError::SmokeTest(error.to_string())),
            Ok(output) => break output,
        }
    };
    let answered = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if output.status.success() && answered == want {
        return Ok(());
    }
    Err(UpdateError::SmokeTest(format!(
        "it answered `{answered}`, expected `{want}`"
    )))
}

/// Whether a new file can be created in `directory`: a probe file is made and
/// removed. The verb asks before it downloads, so an install it cannot replace
/// refuses at once.
pub fn writable(directory: &Path) -> bool {
    match create_temp(directory) {
        Ok(temp) => {
            drop(temp);
            true
        }
        Err(_) => false,
    }
}

// MARK: - The cache

/// The last lookup's answer, as `<home>/update-check.json` holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cache {
    /// When the last lookup ran, answered or not, seconds since the Unix
    /// epoch: a failed lookup is stamped too, so the next one waits a day.
    pub checked_at: i64,
    /// The newest release a lookup found, kept across a failed one; `None`
    /// when no lookup has answered yet.
    pub latest: Option<Version>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CacheFile {
    checked_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    latest: Option<String>,
}

/// The cached answer, or `None` when the file is absent or unreadable in any
/// way: a bad cache only means the next check runs.
pub fn read_cache(home: &Path) -> Option<Cache> {
    let text = fs::read_to_string(home.join(CACHE_FILE)).ok()?;
    let file: CacheFile = serde_json::from_str(&text).ok()?;
    Some(Cache {
        checked_at: store::decode(&file.checked_at)?,
        latest: match file.latest {
            Some(text) => Some(Version::parse(&text)?),
            None => None,
        },
    })
}

/// Write the cache atomically (a temp file renamed over it). A home that does
/// not exist is left absent and answers `false`: the check never creates a
/// home, so `import` still finds it empty.
pub fn write_cache(home: &Path, cache: &Cache) -> io::Result<bool> {
    if !home.is_dir() {
        return Ok(false);
    }
    let text = serde_json::to_string(&CacheFile {
        checked_at: store::encode(cache.checked_at),
        latest: cache.latest.map(|latest| latest.to_string()),
    })
    .map_err(io::Error::other)?;
    let temp = home.join(format!(".{CACHE_FILE}.{}", std::process::id()));
    let written = fs::write(&temp, text).and_then(|()| fs::rename(&temp, home.join(CACHE_FILE)));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written.map(|()| true)
}

/// Look the latest release up and cache it, stamped `now`. A failed lookup is
/// stamped as well, keeping the last release found, so an offline machine
/// tries once a day rather than on every run; its error is still answered.
pub fn refresh(home: &Path, base: &str, timeout: Duration, now: i64) -> Result<(), UpdateError> {
    let found = latest(base, timeout);
    let kept = || read_cache(home).and_then(|cache| cache.latest);
    let latest = match &found {
        Ok(version) => Some(*version),
        Err(_) => kept(),
    };
    write_cache(
        home,
        &Cache {
            checked_at: now,
            latest,
        },
    )
    .map_err(|error| UpdateError::Write(error.to_string()))?;
    found.map(|_| ())
}

// MARK: - The notice

/// What the notice decision reads, gathered by the CLI.
#[derive(Clone, Debug)]
pub struct NoticeFacts {
    /// The cache as read at the start of the run.
    pub cache: Option<Cache>,
    /// The running release, `None` for a build from source.
    pub running: Option<Version>,
    /// The clock, seconds since the Unix epoch.
    pub now: i64,
    /// `CI` is set.
    pub ci: bool,
    /// `TANDEM_NO_UPDATE_CHECK` is set to a non-empty value.
    pub opted_out: bool,
    /// Stderr is a terminal.
    pub terminal: bool,
}

/// What the run does about a newer release: start a check, print a line, both
/// or neither.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notice {
    /// Start a background lookup: the cache is missing or older than a day.
    pub check: bool,
    /// The stderr line to print after the verb's own output.
    pub line: Option<String>,
}

/// The notice for one run. Every suppression answers neither a check nor a
/// line; otherwise the line comes from the cache as it was at the start, so a
/// release found by this run's check shows from the next run.
pub fn notice(facts: &NoticeFacts) -> Notice {
    let Some(running) = facts.running else {
        return Notice::default();
    };
    if facts.ci || facts.opted_out || !facts.terminal {
        return Notice::default();
    }
    let check = check_due(facts.cache.as_ref(), facts.now);
    let line = facts
        .cache
        .as_ref()
        .and_then(|cache| cache.latest)
        .filter(|latest| *latest > running)
        .map(|latest| {
            format!("tandem {latest} is available (you have {running}). Run: tandem update")
        });
    Notice { check, line }
}

/// Whether a lookup is due: the cache is missing, or its last check, answered
/// or not, is at least [`CHECK_INTERVAL_SECONDS`] old. The CLI's notice and the
/// serve's background check share it, so neither fetches while the other's
/// answer is fresh.
pub fn check_due(cache: Option<&Cache>, now: i64) -> bool {
    cache.is_none_or(|cache| now - cache.checked_at >= CHECK_INTERVAL_SECONDS)
}

// MARK: - The board notice

/// What the board's header notice says (TAN-970): the release the cache names,
/// the one serving the page, and where that release's notes are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardNotice {
    pub latest: Version,
    pub running: Version,
    /// `<base>/tag/v<latest>`, built from the parsed version and the configured
    /// base, never from request input.
    pub notes_url: String,
}

impl BoardNotice {
    /// The CLI's line, word for word, so the two doors read the same.
    pub fn line(&self) -> String {
        format!(
            "tandem {} is available (you have {}). Run: tandem update",
            self.latest, self.running
        )
    }
}

/// The board's notice, or `None`: shown only when the cache names a release
/// newer than `running`, the serve is not opted out, and this browser has not
/// dismissed that exact release. A dismissal of an older release does not
/// hide a newer one. Unlike the CLI's notice it does not need a stamped build:
/// a build from source compares its crate version, so the e2e suite has a
/// seam, and it never checks the network itself.
pub fn board_notice(
    cache: Option<&Cache>,
    running: Version,
    opted_out: bool,
    dismissed: Option<Version>,
    base: &str,
) -> Option<BoardNotice> {
    if opted_out {
        return None;
    }
    let latest = cache?.latest.filter(|latest| *latest > running)?;
    if dismissed == Some(latest) {
        return None;
    }
    Some(BoardNotice {
        latest,
        running,
        notes_url: format!("{base}/tag/v{latest}"),
    })
}

/// The version the board compares against: the release stamp, else the crate
/// version a build from source carries.
pub fn running() -> Option<Version> {
    stamped().or_else(|| Version::parse(crate::release_version()))
}

/// `TANDEM_NO_UPDATE_CHECK`'s reading: any non-empty value opts out.
pub fn opted_out(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.is_empty())
}

#[cfg(test)]
mod tests;
