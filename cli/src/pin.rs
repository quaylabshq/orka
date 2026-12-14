//! The pinned copy of thencee in `~/.thencee/bin`. Prompt hooks and
//! background sync run it rather than the copy npm ran, so they start without
//! the network and keep working when npm moves or removes its copy.
//!
//! `thencee install`, `hook install` and `daemon enable` pin the running
//! thencee, with its engine when it has one. A newer thencee that npm starts
//! replaces the copy; an older one never does, unless `thencee install
//! --force`. The same version replaces a copy that is missing or damaged.
//! Each file goes in whole: it is written beside its place, flushed and
//! renamed over it. `version.json`, written last, records what is there. One
//! thencee changes the folder at a time, through a lock on
//! `~/.thencee/bin.lock`.

use crate::{
    error::{Error, Result},
    exclude, files, paths,
};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

/// Set to `npm` by the npm launcher, so the binary it starts updates the
/// pinned copy.
pub const LAUNCHER: &str = "THENCEE_LAUNCHER";
const BINARY: &str = if cfg!(windows) {
    "thencee.exe"
} else {
    "thencee"
};
const ENGINE: &str = if cfg!(windows) {
    "thencee-engine.exe"
} else {
    "thencee-engine"
};
const RECORD: &str = "version.json";
const BUSY: &str = "Another thencee is updating the pinned copy in ~/.thencee/bin. Try again.";

/// One pinned file: the version it came with, and what it holds.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Entry {
    pub version: String,
    pub sha256: String,
    pub size: u64,
}

/// What `version.json` records.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Record {
    pub thencee: Entry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<Entry>,
}

/// What pinning did to one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Nothing was pinned.
    Installed,
    /// A newer version replaced it.
    Updated,
    /// The same version replaced a missing or damaged copy.
    Repaired,
    /// `--force` replaced it, whatever its version.
    Replaced,
}

impl Change {
    pub fn key(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Updated => "updated",
            Self::Repaired => "repaired",
            Self::Replaced => "replaced",
        }
    }
}

/// The pinned copy after pinning.
pub struct Pinned {
    /// The pinned thencee, as hooks and the scheduler name it.
    pub binary: PathBuf,
    /// The pinned engine, when there is one.
    pub engine: Option<PathBuf>,
    pub record: Record,
    pub change: Option<Change>,
    pub engine_change: Option<Change>,
    /// The version pinned before.
    pub previous: Option<String>,
    /// The pinned copy is damaged, and only the same version or a newer one
    /// replaces it without `--force`.
    pub damaged: bool,
}

/// A thencee to pin.
pub struct Source {
    pub version: String,
    /// The file to copy.
    pub binary: PathBuf,
    pub engine: Option<PathBuf>,
}

impl Source {
    /// The running thencee, and the engine beside it.
    fn running() -> Result<Self> {
        let path = std::env::current_exe()
            .and_then(|path| paths::canonical(&path))
            .map_err(|error| Error::failed(format!("Can't find this thencee: {error}")))?;
        let engine = path.with_file_name(ENGINE);
        // Linux reads the running program itself, which an npm update can't
        // change under it.
        let image = Path::new("/proc/self/exe");
        let binary = if cfg!(target_os = "linux") && fs::File::open(image).is_ok() {
            image.to_owned()
        } else {
            path
        };
        Ok(Self {
            version: version(),
            binary,
            engine: engine.is_file().then_some(engine),
        })
    }
}

/// This thencee's version. Debug builds use `THENCEE_TEST_VERSION` when it
/// holds one, so tests can play an older or newer release.
pub fn version() -> String {
    #[cfg(any(debug_assertions, test))]
    if let Some(version) = std::env::var("THENCEE_TEST_VERSION")
        .ok()
        .filter(|version| parse(version).is_some())
    {
        return version;
    }
    env!("CARGO_PKG_VERSION").to_owned()
}

/// `~/.thencee/bin`.
pub fn folder() -> Result<PathBuf> {
    Ok(paths::state_root()?.join("bin"))
}

/// Where the pinned thencee is, as hooks and the scheduler name it.
pub fn binary() -> Result<PathBuf> {
    let folder = folder()?;
    Ok(paths::canonical(&folder).unwrap_or(folder).join(BINARY))
}

fn lock_file() -> Result<PathBuf> {
    Ok(paths::state_root()?.join("bin.lock"))
}

/// Whether the npm launcher started this thencee.
pub fn launched_by_npm() -> bool {
    std::env::var_os(LAUNCHER).is_some_and(|launcher| launcher == "npm")
}

/// Pins the running thencee for `thencee install`, `hook install` and
/// `daemon enable`, checking the pinned files' checksums.
pub fn install(force: bool) -> Result<Pinned> {
    let source = Source::running()?;
    let folder = folder()?;
    if paths::canonical(&source.binary).ok() == paths::canonical(&folder.join(BINARY)).ok() {
        // This is the pinned copy: there is nothing to copy.
        let pinned = place(&folder, &lock_file()?, None, false, true, exclude::WAIT)?;
        return pinned.ok_or_else(|| Error::failed(BUSY));
    }
    place(
        &folder,
        &lock_file()?,
        Some(&source),
        force,
        true,
        exclude::WAIT,
    )?
    .ok_or_else(|| Error::failed(BUSY))
}

/// Pins the running thencee, as `install` does without `--force`, for a
/// prompt hook or background sync to run. Fails while the pinned copy is
/// damaged and only a newer thencee or `--force` replaces it.
pub fn ensure() -> Result<Pinned> {
    let pinned = install(false)?;
    if pinned.damaged {
        let version = &pinned.record.thencee.version;
        return Err(Error::failed(format!(
            "The pinned thencee {version} in {} is damaged. Run `thencee install` with thencee {version} or later, or `thencee install --force`.",
            paths::display(&pinned.binary)
        )));
    }
    Ok(pinned)
}

/// For the binary that npm started: updates the pinned copy, if there is
/// one, when this thencee is newer, or repairs it when it is missing or the
/// wrong size. Says what it did on stderr; never stops the command.
pub fn refresh_from_npm() {
    if !launched_by_npm() {
        return;
    }
    let outcome = Source::running().and_then(|source| {
        let folder = folder()?;
        if !folder.join(RECORD).exists() && !folder.join(BINARY).exists() {
            return Ok(None);
        }
        // Another thencee holding the lock is updating it already.
        place(
            &folder,
            &lock_file()?,
            Some(&source),
            false,
            false,
            Duration::from_millis(500),
        )
    });
    match outcome {
        Ok(Some(pinned)) if pinned.change.is_some() || pinned.engine_change.is_some() => {
            eprintln!(
                "thencee: the copy in {} that prompt hooks and background sync run is now {}.",
                paths::display(&pinned.binary),
                pinned.record.thencee.version
            );
        }
        Ok(_) => {}
        Err(error) => eprintln!(
            "thencee: couldn't update the copy in ~/.thencee/bin that prompt hooks and background sync run: {}",
            error.message
        ),
    }
}

/// Pins `source` in `folder`, or with no source reads what is pinned. `None`
/// when another thencee held `lock` for all of `wait`. `thorough` checks
/// each pinned file's checksum, not only its size.
fn place(
    folder: &Path,
    lock: &Path,
    source: Option<&Source>,
    force: bool,
    thorough: bool,
    wait: Duration,
) -> Result<Option<Pinned>> {
    paths::private_dir(folder)?;
    let _lock = match exclude::Lock::on(lock, wait, false, BUSY) {
        Ok(lock) => lock,
        Err(error) if error.message == BUSY => return Ok(None),
        Err(error) => return Err(error),
    };
    clean(folder);
    let record = read_record(folder);
    let binary = folder.join(BINARY);
    let engine = folder.join(ENGINE);
    let pinned = record.as_ref().map(|record| &record.thencee);
    let pinned_engine = record.as_ref().and_then(|record| record.engine.as_ref());
    let intact_binary = pinned.is_some_and(|entry| intact(&binary, entry, thorough));
    let intact_engine = pinned_engine.is_some_and(|entry| intact(&engine, entry, thorough));
    let (change, engine_change) = match source {
        Some(source) => (
            decide(&source.version, pinned, intact_binary, force),
            source
                .engine
                .as_ref()
                .and_then(|_| decide(&source.version, pinned_engine, intact_engine, force)),
        ),
        None => (None, None),
    };
    let previous = pinned.map(|entry| entry.version.clone());
    let mut next = record.clone();
    if let (Some(_), Some(source)) = (change, source) {
        let entry = put(folder, BINARY, &source.binary, &source.version)?;
        next = Some(Record {
            thencee: entry,
            engine: next.and_then(|record| record.engine),
        });
    }
    let Some(mut next) = next else {
        return Err(Error::failed(format!(
            "Nothing is pinned in {}. Run thencee install.",
            paths::display(folder)
        )));
    };
    if let (Some(_), Some(source)) = (engine_change, source) {
        if let Some(engine) = &source.engine {
            next.engine = Some(put(folder, ENGINE, engine, &source.version)?);
        }
    }
    if change.is_some() || engine_change.is_some() {
        let mut bytes = serde_json::to_vec_pretty(&next).map_err(|error| error.to_string())?;
        bytes.push(b'\n');
        paths::write_private(&folder.join(RECORD), &bytes)?;
        sync_folder(folder);
    }
    let folder = paths::canonical(folder).unwrap_or_else(|_| folder.to_owned());
    Ok(Some(Pinned {
        binary: folder.join(BINARY),
        engine: next.engine.as_ref().map(|_| folder.join(ENGINE)),
        damaged: change.is_none() && !intact_binary,
        record: next,
        change,
        engine_change,
        previous,
    }))
}

/// What to do with a pinned file, given the version on offer.
fn decide(offered: &str, pinned: Option<&Entry>, intact: bool, force: bool) -> Option<Change> {
    let Some(pinned) = pinned else {
        return Some(Change::Installed);
    };
    if force {
        return Some(Change::Replaced);
    }
    match compare(offered, &pinned.version) {
        Some(Ordering::Greater) => Some(Change::Updated),
        // A version the record can't tell is a damaged record.
        None => Some(Change::Repaired),
        Some(Ordering::Equal) if !intact => Some(Change::Repaired),
        _ => None,
    }
}

/// Whether the file at `path` is what `entry` records: its size, and with
/// `thorough` its checksum.
fn intact(path: &Path, entry: &Entry, thorough: bool) -> bool {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && metadata.len() == entry.size => {
            !thorough || fs::read(path).is_ok_and(|bytes| files::digest(&bytes) == entry.sha256)
        }
        _ => false,
    }
}

fn read_record(folder: &Path) -> Option<Record> {
    let bytes = fs::read(folder.join(RECORD)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Copies `from` to `name` in `folder` whole, and says what it holds.
fn put(folder: &Path, name: &str, from: &Path, version: &str) -> Result<Entry> {
    let bytes = fs::read(from).map_err(|error| {
        Error::failed(format!(
            "Can't read {}: {}",
            paths::display(from),
            paths::said(&error)
        ))
    })?;
    let target = folder.join(name);
    let failed = |error: &io::Error| {
        Error::failed(format!(
            "Can't write {}: {}",
            paths::display(&target),
            paths::said(error)
        ))
    };
    let mut staged = tempfile::Builder::new()
        .prefix(".thencee-")
        .suffix(".tmp")
        .tempfile_in(folder)
        .map_err(|error| failed(&error))?;
    io::Write::write_all(&mut staged, &bytes).map_err(|error| failed(&error))?;
    staged
        .as_file()
        .sync_all()
        .map_err(|error| failed(&error))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(staged.path(), fs::Permissions::from_mode(0o755))
            .map_err(|error| failed(&error))?;
    }
    // Closed before it takes the copy's place: Linux won't start a program
    // that is open for writing, and Windows one that is open at all.
    swap(staged.into_temp_path(), &target).map_err(|error| failed(&error))?;
    Ok(Entry {
        version: version.to_owned(),
        sha256: files::digest(&bytes),
        size: bytes.len() as u64,
    })
}

/// Renames `staged` over `target`. A process running the old copy keeps it.
#[cfg(not(windows))]
fn swap(staged: tempfile::TempPath, target: &Path) -> io::Result<()> {
    staged.persist(target).map_err(|error| error.error)
}

/// Windows can't replace a program that is running, but it can rename it:
/// the old copy moves aside and goes once nothing runs it.
#[cfg(windows)]
fn swap(staged: tempfile::TempPath, target: &Path) -> io::Result<()> {
    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("thencee");
    let aside = target.with_file_name(format!(".{name}.{}.old", uuid::Uuid::new_v4()));
    let moved = match fs::rename(target, &aside) {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    if let Err(error) = staged.persist_noclobber(target) {
        if moved {
            let _ = fs::rename(&aside, target);
        }
        return Err(error.error);
    }
    if moved {
        let _ = fs::remove_file(&aside);
    }
    Ok(())
}

/// Flushes `folder`'s entries, so a rename survives a crash. Windows has no
/// handle on a folder to flush.
fn sync_folder(folder: &Path) {
    #[cfg(unix)]
    if let Ok(folder) = fs::File::open(folder) {
        let _ = folder.sync_all();
    }
    #[cfg(not(unix))]
    let _ = folder;
}

/// Removes what an interrupted thencee left: staged files, and on Windows
/// old copies that nothing runs any more.
fn clean(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(".tmp")
            || (name.starts_with('.') && (name.ends_with(".tmp") || name.ends_with(".old")))
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// What `thencee uninstall` did.
pub struct Removed {
    pub folder: PathBuf,
    /// Whether there was a pinned copy.
    pub found: bool,
    /// Files that stayed, as a running program on Windows does.
    pub left: Vec<PathBuf>,
}

/// Removes the pinned files and `~/.thencee/bin`, if nothing else is in it.
pub fn remove() -> Result<Removed> {
    remove_in(&folder()?, &lock_file()?)
}

fn remove_in(folder: &Path, lock: &Path) -> Result<Removed> {
    let mut removed = Removed {
        folder: folder.to_owned(),
        found: false,
        left: Vec::new(),
    };
    if !folder.is_dir() {
        return Ok(removed);
    }
    let _lock = exclude::Lock::on(lock, exclude::WAIT, false, BUSY)?;
    for name in [BINARY, ENGINE, RECORD] {
        let path = folder.join(name);
        match fs::remove_file(&path) {
            Ok(()) => removed.found = true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            // A program that is running on Windows can only move aside.
            Err(_) if cfg!(windows) => {
                removed.found = true;
                let aside = folder.join(format!(".{name}.{}.old", uuid::Uuid::new_v4()));
                if fs::rename(&path, &aside).is_err() {
                    removed.left.push(path);
                } else if fs::remove_file(&aside).is_err() {
                    removed.left.push(aside);
                }
            }
            Err(error) => {
                return Err(Error::failed(format!(
                    "Can't remove {}: {}",
                    paths::display(&path),
                    paths::said(&error)
                )))
            }
        }
    }
    clean(folder);
    // The folder goes only when it holds nothing else.
    let _ = fs::remove_dir(folder);
    Ok(removed)
}

/// What `thencee status` shows about the pinned copy.
pub struct Status {
    pub binary: PathBuf,
    /// What `version.json` records, unless it is missing or damaged.
    pub record: Option<Record>,
    /// Every pinned file matches the record.
    pub intact: bool,
    /// This thencee's version.
    pub running: String,
    /// `thencee install` would update or repair the copy.
    pub pending: bool,
}

/// The pinned copy, or `None` when nothing is pinned.
pub fn status() -> Result<Option<Status>> {
    let folder = folder()?;
    let binary = folder.join(BINARY);
    let record = read_record(&folder);
    if record.is_none() && !binary.exists() {
        return Ok(None);
    }
    let running = version();
    let intact_binary = record
        .as_ref()
        .is_some_and(|record| intact(&binary, &record.thencee, true));
    let intact_engine = record
        .as_ref()
        .and_then(|record| record.engine.as_ref())
        .is_none_or(|entry| intact(&folder.join(ENGINE), entry, true));
    let pinned = record.as_ref().map(|record| &record.thencee);
    Ok(Some(Status {
        pending: decide(&running, pinned, intact_binary, false).is_some(),
        binary: paths::canonical(&folder).unwrap_or(folder).join(BINARY),
        intact: intact_binary && intact_engine,
        record,
        running,
    }))
}

/// The pinned copy as a process first saw it, to tell when another lands.
pub struct Watch(Option<Vec<u8>>);

impl Watch {
    pub fn start() -> Self {
        Self(Self::read())
    }

    fn read() -> Option<Vec<u8>> {
        fs::read(folder().ok()?.join(RECORD)).ok()
    }

    /// Whether thencee pinned another copy, or removed it, since `start`.
    pub fn changed(&self) -> bool {
        Self::read() != self.0
    }
}

/// A version as semver orders it: its numbers, then whether it is a
/// prerelease and which. `None` for text that isn't a version.
fn parse(version: &str) -> Option<([u64; 3], Vec<&str>)> {
    let version = version
        .split_once('+')
        .map_or(version, |(version, _)| version);
    let (core, prerelease) = match version.split_once('-') {
        Some((core, prerelease)) => (core, Some(prerelease)),
        None => (version, None),
    };
    let mut numbers = [0; 3];
    let mut parts = core.split('.');
    for number in &mut numbers {
        let part = parts.next()?;
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        *number = part.parse().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    let identifiers: Vec<&str> = prerelease.map_or_else(Vec::new, |text| text.split('.').collect());
    if identifiers.iter().any(|identifier| {
        identifier.is_empty()
            || !identifier
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    }) {
        return None;
    }
    Some((numbers, identifiers))
}

/// Orders two versions as semver does. `None` when either isn't one.
pub fn compare(left: &str, right: &str) -> Option<Ordering> {
    let (left, right) = (parse(left)?, parse(right)?);
    Some(left.0.cmp(&right.0).then_with(|| {
        match (left.1.is_empty(), right.1.is_empty()) {
            (true, true) => Ordering::Equal,
            // A release comes after its prereleases.
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (a, b) in left.1.iter().zip(&right.1) {
                    let order = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(a), Ok(b)) => a.cmp(&b),
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        (Err(_), Err(_)) => a.cmp(b),
                    };
                    if order != Ordering::Equal {
                        return order;
                    }
                }
                left.1.len().cmp(&right.1.len())
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        _folder: tempfile::TempDir,
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let root = paths::canonical(folder.path()).unwrap();
            Self {
                _folder: folder,
                root,
            }
        }

        fn bin(&self) -> PathBuf {
            self.root.join("bin")
        }

        fn lock(&self) -> PathBuf {
            self.root.join("bin.lock")
        }

        /// A thencee of `version` whose binary holds `text`.
        fn source(&self, version: &str, text: &str, engine: Option<&str>) -> Source {
            let folder = self
                .root
                .join("npm")
                .join(version)
                .join(&files::digest(text.as_bytes())[..12]);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(BINARY), text).unwrap();
            if let Some(engine) = engine {
                fs::write(folder.join(ENGINE), engine).unwrap();
            }
            Source {
                version: version.to_owned(),
                binary: folder.join(BINARY),
                engine: engine.map(|_| folder.join(ENGINE)),
            }
        }

        fn pin(&self, source: &Source, force: bool, thorough: bool) -> Pinned {
            place(
                &self.bin(),
                &self.lock(),
                Some(source),
                force,
                thorough,
                Duration::ZERO,
            )
            .unwrap()
            .unwrap()
        }

        fn pinned(&self) -> String {
            fs::read_to_string(self.bin().join(BINARY)).unwrap()
        }

        fn record(&self) -> Record {
            read_record(&self.bin()).unwrap()
        }
    }

    #[test]
    fn versions_order_as_semver_does() {
        let ordered = [
            "0.1.0",
            "0.2.0-alpha",
            "0.2.0-alpha.1",
            "0.2.0-alpha.beta",
            "0.2.0-beta.2",
            "0.2.0-beta.11",
            "0.2.0-rc.1",
            "0.2.0",
            "0.10.0",
            "1.0.0",
        ];
        for pair in ordered.windows(2) {
            assert_eq!(compare(pair[0], pair[1]), Some(Ordering::Less), "{pair:?}");
            assert_eq!(
                compare(pair[1], pair[0]),
                Some(Ordering::Greater),
                "{pair:?}"
            );
        }
        assert_eq!(compare("1.2.3+build.5", "1.2.3"), Some(Ordering::Equal));
        for invalid in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "v1.2.3",
            "1.2.x",
            "1.2.3-",
            "1.2.3-a..b",
        ] {
            assert_eq!(compare(invalid, "1.2.3"), None, "{invalid}");
        }
    }

    #[test]
    fn a_newer_version_replaces_the_copy_and_an_older_one_never_does() {
        let fixture = Fixture::new();
        let first = fixture.pin(&fixture.source("0.2.0", "two", None), false, true);
        assert_eq!(first.change, Some(Change::Installed));
        assert_eq!(fixture.pinned(), "two");
        assert_eq!(fixture.record().thencee.version, "0.2.0");
        assert_eq!(fixture.record().thencee.sha256, files::digest(b"two"));

        let same = fixture.pin(&fixture.source("0.2.0", "two", None), false, true);
        assert_eq!(same.change, None);

        let older = fixture.pin(&fixture.source("0.1.0", "one", None), false, true);
        assert_eq!(older.change, None);
        assert!(!older.damaged);
        assert_eq!(fixture.pinned(), "two");

        let newer = fixture.pin(&fixture.source("0.3.0-beta.1", "three", None), false, true);
        assert_eq!(newer.change, Some(Change::Updated));
        assert_eq!(newer.previous.as_deref(), Some("0.2.0"));
        assert_eq!(fixture.pinned(), "three");
        assert_eq!(fixture.record().thencee.version, "0.3.0-beta.1");

        let forced = fixture.pin(&fixture.source("0.1.0", "one", None), true, true);
        assert_eq!(forced.change, Some(Change::Replaced));
        assert_eq!(fixture.pinned(), "one");
        assert_eq!(fixture.record().thencee.version, "0.1.0");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(fixture.bin().join(BINARY))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o755);
            let mode = fs::metadata(fixture.bin()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        // Nothing staged is left behind.
        let mut names: Vec<_> = fs::read_dir(fixture.bin())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, [BINARY, RECORD]);
    }

    #[test]
    fn a_damaged_copy_is_repaired_by_the_same_version_but_not_an_older_one() {
        let fixture = Fixture::new();
        fixture.pin(&fixture.source("0.2.0", "two", None), false, true);
        // The same size, other bytes: only the checksum tells.
        fs::write(fixture.bin().join(BINARY), "TWO").unwrap();
        let quick = fixture.pin(&fixture.source("0.2.0", "two", None), false, false);
        assert_eq!(quick.change, None);
        let checked = fixture.pin(&fixture.source("0.2.0", "two", None), false, true);
        assert_eq!(checked.change, Some(Change::Repaired));
        assert_eq!(fixture.pinned(), "two");

        // A missing copy shows by its size too.
        fs::remove_file(fixture.bin().join(BINARY)).unwrap();
        let older = fixture.pin(&fixture.source("0.1.0", "one", None), false, false);
        assert_eq!(older.change, None);
        assert!(older.damaged);
        let repaired = fixture.pin(&fixture.source("0.2.0", "two", None), false, false);
        assert_eq!(repaired.change, Some(Change::Repaired));
        assert_eq!(fixture.pinned(), "two");

        // A damaged record is repaired by any version.
        fs::write(fixture.bin().join(RECORD), "{").unwrap();
        let rewritten = fixture.pin(&fixture.source("0.1.0", "one", None), false, false);
        assert_eq!(rewritten.change, Some(Change::Installed));
        assert_eq!(fixture.record().thencee.version, "0.1.0");
    }

    #[test]
    fn the_engine_is_pinned_beside_thencee_and_kept_by_a_thencee_without_one() {
        let fixture = Fixture::new();
        let full = fixture.pin(
            &fixture.source("0.2.0", "two", Some("engine two")),
            false,
            true,
        );
        assert_eq!(full.engine_change, Some(Change::Installed));
        assert_eq!(full.engine, Some(fixture.bin().join(ENGINE)));
        assert_eq!(
            fs::read_to_string(fixture.bin().join(ENGINE)).unwrap(),
            "engine two"
        );
        let engine = fixture.record().engine.unwrap();
        assert_eq!(engine.version, "0.2.0");
        assert_eq!(engine.sha256, files::digest(b"engine two"));

        // A newer thencee without the engine leaves it.
        let lite = fixture.pin(&fixture.source("0.3.0", "three", None), false, true);
        assert_eq!(lite.change, Some(Change::Updated));
        assert_eq!(lite.engine_change, None);
        assert_eq!(fixture.record().engine.unwrap().version, "0.2.0");

        // The same version with the engine updates only the engine.
        let both = fixture.pin(
            &fixture.source("0.3.0", "three", Some("engine three")),
            false,
            true,
        );
        assert_eq!(both.change, None);
        assert_eq!(both.engine_change, Some(Change::Updated));
        assert_eq!(
            fs::read_to_string(fixture.bin().join(ENGINE)).unwrap(),
            "engine three"
        );
    }

    #[test]
    fn another_thencee_holding_the_lock_leaves_the_copy_alone() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.bin()).unwrap();
        let held = exclude::Lock::on(&fixture.lock(), Duration::ZERO, false, BUSY)
            .unwrap()
            .unwrap();
        let source = fixture.source("0.2.0", "two", None);
        let busy = place(
            &fixture.bin(),
            &fixture.lock(),
            Some(&source),
            false,
            true,
            Duration::from_millis(50),
        )
        .unwrap();
        assert!(busy.is_none());
        assert!(!fixture.bin().join(BINARY).exists());
        drop(held);
        assert_eq!(
            fixture.pin(&source, false, true).change,
            Some(Change::Installed)
        );
    }

    #[test]
    fn concurrent_pins_leave_a_whole_copy_that_matches_its_record() {
        let fixture = Fixture::new();
        let sources: Vec<_> = (0..8)
            .map(|index| {
                fixture.source(
                    &format!("0.{index}.0"),
                    &format!("binary {index} {}", "x".repeat(index * 1000)),
                    Some(&format!("engine {index}")),
                )
            })
            .collect();
        std::thread::scope(|scope| {
            for source in &sources {
                let fixture = &fixture;
                scope.spawn(move || {
                    place(
                        &fixture.bin(),
                        &fixture.lock(),
                        Some(source),
                        true,
                        true,
                        Duration::from_secs(30),
                    )
                    .unwrap()
                    .unwrap();
                });
            }
        });
        let record = fixture.record();
        let pinned = fs::read(fixture.bin().join(BINARY)).unwrap();
        assert_eq!(files::digest(&pinned), record.thencee.sha256);
        let engine = fs::read(fixture.bin().join(ENGINE)).unwrap();
        assert_eq!(files::digest(&engine), record.engine.unwrap().sha256);
        assert!(String::from_utf8(pinned)
            .unwrap()
            .starts_with(&format!("binary {}", &record.thencee.version[2..3])));
    }

    #[test]
    fn removal_takes_the_pinned_files_and_their_folder_only() {
        let fixture = Fixture::new();
        fixture.pin(&fixture.source("0.2.0", "two", Some("engine")), false, true);
        fs::write(fixture.root.join("config.json"), "{}").unwrap();
        let removed = remove_in(&fixture.bin(), &fixture.lock()).unwrap();
        assert!(removed.found);
        assert!(removed.left.is_empty());
        assert!(!fixture.bin().exists());
        assert!(fixture.root.join("config.json").is_file());

        // A file of yours in the folder keeps it.
        fixture.pin(&fixture.source("0.2.0", "two", None), false, true);
        fs::write(fixture.bin().join("notes.txt"), "mine").unwrap();
        remove_in(&fixture.bin(), &fixture.lock()).unwrap();
        assert!(!fixture.bin().join(BINARY).exists());
        assert!(!fixture.bin().join(RECORD).exists());
        assert!(fixture.bin().join("notes.txt").is_file());
        assert!(
            !remove_in(&fixture.root.join("missing"), &fixture.lock())
                .unwrap()
                .found
        );
    }

    /// Windows can't replace or delete a program that is running. The new
    /// copy still takes its place, and the old one goes once it stops.
    #[cfg(windows)]
    #[test]
    fn a_running_copy_is_replaced_on_windows() {
        let fixture = Fixture::new();
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        // ping.exe runs for as long as it's asked to, and whoami.exe is
        // another program to put in its place.
        let first = fixture.source("0.1.0", "unused", None);
        fs::copy(system.join("PING.EXE"), &first.binary).unwrap();
        fixture.pin(&first, false, true);
        let mut running = std::process::Command::new(fixture.bin().join(BINARY))
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(fs::remove_file(fixture.bin().join(BINARY)).is_err());

        let second = fixture.source("0.2.0", "unused", None);
        fs::copy(system.join("whoami.exe"), &second.binary).unwrap();
        let replaced = fixture.pin(&second, false, true);
        assert_eq!(replaced.change, Some(Change::Updated));
        let pinned = fs::read(fixture.bin().join(BINARY)).unwrap();
        assert_eq!(pinned, fs::read(&second.binary).unwrap());
        assert_eq!(fixture.record().thencee.sha256, files::digest(&pinned));
        // The old copy waits aside while it runs.
        let aside = |fixture: &Fixture| {
            fs::read_dir(fixture.bin())
                .unwrap()
                .filter(|entry| {
                    entry
                        .as_ref()
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .ends_with(".old")
                })
                .count()
        };
        assert_eq!(aside(&fixture), 1);
        let output = std::process::Command::new(fixture.bin().join(BINARY))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");

        running.kill().unwrap();
        running.wait().unwrap();
        fixture.pin(&fixture.source("0.3.0", "three", None), false, true);
        assert_eq!(aside(&fixture), 0);
    }

    /// A program that is running keeps running from the old copy while the
    /// new one takes its place.
    #[cfg(unix)]
    #[test]
    fn a_running_copy_is_replaced_on_unix() {
        // A process that another test starts holds the files this test
        // writes until it starts its own program, and Linux won't run a file
        // that is open for writing.
        fn when_free<T>(mut start: impl FnMut() -> io::Result<T>) -> T {
            loop {
                match start() {
                    Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy => {
                        std::thread::sleep(Duration::from_millis(10))
                    }
                    result => return result.unwrap(),
                }
            }
        }

        let fixture = Fixture::new();
        let started = fixture.root.join("started");
        let first = fixture.source(
            "0.1.0",
            &format!("#!/bin/sh\ntouch '{}'\nexec sleep 30\n", started.display()),
            None,
        );
        fixture.pin(&first, false, true);
        // Without the test's output, so the harness needn't wait for it.
        let mut running = when_free(|| {
            std::process::Command::new(fixture.bin().join(BINARY))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        });
        // The shell opens a script by its name once it starts, unlike the
        // binary it stands for here, so the old copy has to be running first.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !started.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "the old copy never ran"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let replaced = fixture.pin(
            &fixture.source("0.2.0", "#!/bin/sh\necho two\n", None),
            false,
            true,
        );
        assert_eq!(replaced.change, Some(Change::Updated));
        let output = when_free(|| std::process::Command::new(fixture.bin().join(BINARY)).output());
        assert_eq!(output.stdout, b"two\n");
        assert!(running.try_wait().unwrap().is_none());
        running.kill().unwrap();
        running.wait().unwrap();
    }
}
