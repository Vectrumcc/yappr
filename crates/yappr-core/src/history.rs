//! What was dictated on this computer, and the last few recordings.

use crate::{
    audio,
    paths::{Paths, private_dir},
};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

/// Recordings kept for playing, besides those of failed dictations.
const RECORDINGS: usize = 10;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: i64,
    /// Seconds since 1970.
    pub created: i64,
    pub seconds: f64,
    /// `None`: it couldn't be transcribed yet.
    pub text: Option<String>,
    /// What it was before clean-up, if that changed it.
    pub original: Option<String>,
    /// What to tell the user about a failed one.
    pub problem: Option<String>,
    pub has_recording: bool,
}

/// A deleted entry, for undoing.
#[derive(Debug)]
pub struct Deleted {
    entry: Entry,
    recording: Option<Vec<u8>>,
}

pub struct History {
    db: Connection,
    recordings: PathBuf,
}

const COLUMNS: &str = "id, created, seconds, text, original, problem, recording";

impl History {
    pub fn open(paths: &Paths) -> Result<Self> {
        let path = paths.database();
        let db =
            Connection::open(&path).with_context(|| format!("can't open {}", path.display()))?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "secure_delete", "ON")?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version < 1 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE dictation (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     created INTEGER NOT NULL,
                     seconds REAL NOT NULL,
                     text TEXT,
                     problem TEXT,
                     recording INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE TABLE speed (
                     model TEXT NOT NULL,
                     processor TEXT NOT NULL,
                     realtime REAL NOT NULL,
                     PRIMARY KEY (model, processor)
                 );
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        }
        // Without a new version number: an older Yappr gets along with it.
        if db.prepare("SELECT original FROM dictation").is_err() {
            db.execute_batch("ALTER TABLE dictation ADD COLUMN original TEXT")?;
        }
        private_dir(&paths.recordings())?;
        let history = Self {
            db,
            recordings: paths.recordings(),
        };
        history.sweep()?;
        Ok(history)
    }

    /// Reads along while Yappr itself has the history open.
    pub fn look(paths: &Paths) -> Result<Self> {
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
        Ok(Self {
            db: Connection::open_with_flags(paths.database(), flags)?,
            recordings: paths.recordings(),
        })
    }

    fn recording_path(&self, id: i64) -> PathBuf {
        self.recordings.join(format!("{id}.wav"))
    }

    /// Adds a finished dictation. With `keep` off nothing is stored.
    pub fn add(&self, created: i64, pcm: &[f32], text: &str, keep: bool) -> Result<Option<i64>> {
        if !keep {
            return Ok(None);
        }
        let id = self.insert(created, pcm, Some(text), None)?;
        self.prune()?;
        Ok(Some(id))
    }

    /// Keeps a recording that couldn't be transcribed, whatever the settings
    /// say about history.
    pub fn add_failed(&self, created: i64, pcm: &[f32], problem: &str) -> Result<i64> {
        self.insert(created, pcm, None, Some(problem))
    }

    fn insert(
        &self,
        created: i64,
        pcm: &[f32],
        text: Option<&str>,
        problem: Option<&str>,
    ) -> Result<i64> {
        let change = self.db.unchecked_transaction()?;
        self.db.execute(
            "INSERT INTO dictation (created, seconds, text, problem, recording)
             VALUES (?, ?, ?, ?, 1)",
            params![created, audio::seconds(pcm.len()), text, problem],
        )?;
        let id = self.db.last_insert_rowid();
        let path = self.recording_path(id);
        audio::write_wav(&path, pcm)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        change.commit()?;
        Ok(id)
    }

    /// A failed dictation was transcribed after all.
    pub fn resolve(&self, id: i64, text: &str, keep: bool) -> Result<()> {
        if keep {
            self.db.execute(
                "UPDATE dictation SET text = ?, problem = NULL WHERE id = ?",
                params![text, id],
            )?;
            self.prune()
        } else {
            self.delete(id).map(drop)
        }
    }

    /// Remembers what a text was before it was cleaned up.
    pub fn keep_original(&self, id: i64, original: &str) -> Result<()> {
        self.db.execute(
            "UPDATE dictation SET original = ? WHERE id = ?",
            params![original, id],
        )?;
        Ok(())
    }

    pub fn set_problem(&self, id: i64, problem: &str) -> Result<()> {
        self.db.execute(
            "UPDATE dictation SET problem = ? WHERE id = ? AND text IS NULL",
            params![problem, id],
        )?;
        Ok(())
    }

    /// Newest first. `search` matches anywhere in the text.
    pub fn list(&self, search: &str, limit: usize) -> Result<Vec<Entry>> {
        let search = search.trim();
        let mut query = self.db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM dictation ORDER BY created DESC, id DESC"
        ))?;
        // SQLite only ignores case for ASCII, so the comparing happens here.
        let needle = search.to_lowercase();
        let mut found = Vec::new();
        for entry in query.query_map([], read)? {
            let entry = entry?;
            let matches = needle.is_empty()
                || entry
                    .text
                    .as_ref()
                    .is_some_and(|t| t.to_lowercase().contains(&needle));
            if matches {
                found.push(entry);
                if found.len() == limit {
                    break;
                }
            }
        }
        Ok(found)
    }

    /// A complete copy of the list, without the recordings.
    pub fn copy_to(&self, file: &std::path::Path) -> Result<()> {
        self.db
            .execute("VACUUM INTO ?1", [file.to_string_lossy()])
            .context("the history can't be backed up")?;
        fs::set_permissions(file, fs::Permissions::from_mode(0o600))?;
        Ok(())
    }

    pub fn count(&self) -> Result<usize> {
        let count: i64 = self
            .db
            .query_row("SELECT COUNT(*) FROM dictation", [], |r| r.get(0))?;
        Ok(count as usize)
    }

    pub fn get(&self, id: i64) -> Result<Option<Entry>> {
        Ok(self
            .db
            .query_row(
                &format!("SELECT {COLUMNS} FROM dictation WHERE id = ?"),
                [id],
                read,
            )
            .optional()?)
    }

    /// The recording's file, for playing.
    pub fn recording_file(&self, id: i64) -> Option<PathBuf> {
        Some(self.recording_path(id)).filter(|p| p.exists())
    }

    pub fn recording(&self, id: i64) -> Result<Vec<f32>> {
        audio::read_wav(&self.recording_path(id))
    }

    pub fn delete(&self, id: i64) -> Result<Option<Deleted>> {
        let Some(entry) = self.get(id)? else {
            return Ok(None);
        };
        let path = self.recording_path(id);
        let recording = fs::read(&path).ok();
        self.db
            .execute("DELETE FROM dictation WHERE id = ?", [id])?;
        if recording.is_some() {
            fs::remove_file(&path)?;
        }
        Ok(Some(Deleted { entry, recording }))
    }

    pub fn restore(&self, deleted: &Deleted) -> Result<()> {
        let e = &deleted.entry;
        if let Some(recording) = &deleted.recording {
            crate::paths::write_private(&self.recording_path(e.id), recording)?;
        }
        self.db.execute(
            "INSERT OR IGNORE INTO dictation (id, created, seconds, text, original, problem,
                                              recording)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![
                e.id,
                e.created,
                e.seconds,
                e.text,
                e.original,
                e.problem,
                deleted.recording.is_some()
            ],
        )?;
        Ok(())
    }

    /// Deletes everything, including failed dictations.
    pub fn clear(&self) -> Result<()> {
        self.db.execute("DELETE FROM dictation", [])?;
        self.sweep()
    }

    /// Deletes everything that has been transcribed, for turning history off.
    pub fn clear_transcribed(&self) -> Result<()> {
        self.db
            .execute("DELETE FROM dictation WHERE text IS NOT NULL", [])?;
        self.sweep()
    }

    /// Drops all but the newest recordings of successful dictations.
    fn prune(&self) -> Result<()> {
        self.db.execute(
            "UPDATE dictation SET recording = 0 WHERE text IS NOT NULL AND recording = 1
             AND id NOT IN (SELECT id FROM dictation WHERE text IS NOT NULL AND recording = 1
                            ORDER BY created DESC, id DESC LIMIT ?)",
            [RECORDINGS as i64],
        )?;
        self.sweep()
    }

    /// Makes the files match the database.
    fn sweep(&self) -> Result<()> {
        let mut query = self
            .db
            .prepare_cached("SELECT id FROM dictation WHERE recording = 1")?;
        let wanted: std::collections::HashSet<i64> = query
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        for file in fs::read_dir(&self.recordings)?.flatten() {
            let path = file.path();
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse().ok());
            if path.extension().is_some_and(|e| e == "wav")
                && !id.is_some_and(|id| wanted.contains(&id))
            {
                fs::remove_file(&path)?;
            }
        }
        for id in wanted {
            if !self.recording_path(id).exists() {
                self.db
                    .execute("UPDATE dictation SET recording = 0 WHERE id = ?", [id])?;
            }
        }
        Ok(())
    }

    /// Remembers how many seconds of speech `model` handles per second.
    pub fn set_speed(&self, model: &str, processor: &str, realtime: f64) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO speed (model, processor, realtime) VALUES (?, ?, ?)",
            params![model, processor, realtime],
        )?;
        Ok(())
    }

    /// `(model, processor, realtime)` for everything measured here.
    pub fn speeds(&self) -> Result<Vec<(String, String, f64)>> {
        let mut query = self
            .db
            .prepare("SELECT model, processor, realtime FROM speed")?;
        let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

fn read(row: &Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: row.get(0)?,
        created: row.get(1)?,
        seconds: row.get(2)?,
        text: row.get(3)?,
        original: row.get(4)?,
        problem: row.get(5)?,
        has_recording: row.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::testing::Temp;

    fn open() -> (Temp, History) {
        let temp = Temp::new();
        let history = History::open(&temp.paths()).unwrap();
        (temp, history)
    }

    fn pcm() -> Vec<f32> {
        vec![0.25; audio::samples(0.5)]
    }

    fn files(history: &History) -> usize {
        fs::read_dir(&history.recordings).unwrap().count()
    }

    #[test]
    fn only_the_last_ten_recordings_are_kept() {
        let (_temp, h) = open();
        let failed = h.add_failed(0, &pcm(), "Desktop is off").unwrap();
        for n in 1..=14 {
            h.add(n, &pcm(), &format!("number {n}"), true).unwrap();
        }
        let all = h.list("", 100).unwrap();
        assert_eq!(all.len(), 15);
        assert_eq!(all[0].text.as_deref(), Some("number 14"));
        assert!(all[..10].iter().all(|e| e.has_recording));
        assert!(all[10..14].iter().all(|e| !e.has_recording));
        assert!(all[14].id == failed && all[14].has_recording);
        assert_eq!(files(&h), 11);
    }

    #[test]
    fn deleting_can_be_undone_with_text_and_recording() {
        let (_temp, h) = open();
        let id = h.add(5, &pcm(), "Grüße", true).unwrap().unwrap();
        h.keep_original(id, "Ähm, Grüße").unwrap();
        let before = h.get(id).unwrap();
        let deleted = h.delete(id).unwrap().unwrap();
        assert_eq!((h.get(id).unwrap(), files(&h)), (None, 0));
        h.restore(&deleted).unwrap();
        assert_eq!(h.get(id).unwrap(), before);
        assert_eq!(h.recording(id).unwrap().len(), pcm().len());
        assert!(h.delete(999).unwrap().is_none());
    }

    #[test]
    fn with_history_off_only_failed_dictations_stay() {
        let (_temp, h) = open();
        assert_eq!(h.add(1, &pcm(), "gone", false).unwrap(), None);
        let id = h.add_failed(2, &pcm(), "no").unwrap();
        assert_eq!(h.list("", 9).unwrap().len(), 1);
        h.resolve(id, "worked", false).unwrap();
        assert_eq!((h.list("", 9).unwrap().len(), files(&h)), (0, 0));
    }

    #[test]
    fn a_failed_dictation_can_be_resolved() {
        let (_temp, h) = open();
        let id = h.add_failed(2, &pcm(), "no").unwrap();
        h.resolve(id, "worked", true).unwrap();
        let entry = h.get(id).unwrap().unwrap();
        assert_eq!(
            (entry.text.as_deref(), entry.problem),
            (Some("worked"), None)
        );
    }

    #[test]
    fn turning_history_off_keeps_failed_dictations() {
        let (_temp, h) = open();
        h.add(1, &pcm(), "done", true).unwrap();
        h.add_failed(2, &pcm(), "no").unwrap();
        h.clear_transcribed().unwrap();
        assert_eq!((h.list("", 9).unwrap().len(), files(&h)), (1, 1));
        h.clear().unwrap();
        assert_eq!((h.list("", 9).unwrap().len(), files(&h)), (0, 0));
    }

    #[test]
    fn searching_ignores_case_in_every_language() {
        let (_temp, h) = open();
        h.add(1, &pcm(), "Über 100% Ärger", true).unwrap();
        h.add(2, &pcm(), "something else", true).unwrap();
        for (search, hits) in [
            ("über", 1),
            ("ÄRGER", 1),
            ("0% ä", 1),
            ("%", 1),
            ("_", 0),
            ("E", 2),
        ] {
            assert_eq!(h.list(search, 9).unwrap().len(), hits, "{search}");
        }
    }

    #[test]
    fn a_history_from_before_clean_up_keeps_working_both_ways() {
        let temp = Temp::new();
        let db = Connection::open(temp.paths().database()).unwrap();
        // As version 1.4.0 made it.
        db.execute_batch(
            "CREATE TABLE dictation (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, created INTEGER NOT NULL,
                 seconds REAL NOT NULL, text TEXT, problem TEXT,
                 recording INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE speed (
                 model TEXT NOT NULL, processor TEXT NOT NULL, realtime REAL NOT NULL,
                 PRIMARY KEY (model, processor)
             );
             INSERT INTO dictation (created, seconds, text) VALUES (1, 2, 'old');
             PRAGMA user_version = 1;",
        )
        .unwrap();
        for _ in 0..2 {
            let h = History::open(&temp.paths()).unwrap();
            let old = h.list("", 9).unwrap().pop().unwrap();
            assert_eq!((old.text.as_deref(), old.original), (Some("old"), None));
            h.keep_original(old.id, "um, old").unwrap();
            let old = h.get(old.id).unwrap().unwrap();
            assert_eq!(old.original.as_deref(), Some("um, old"));
            h.db.execute("UPDATE dictation SET original = NULL", [])
                .unwrap();
        }
        // What 1.4.0 does with it after going back.
        db.execute_batch(
            "INSERT INTO dictation (created, seconds, text, problem, recording)
             VALUES (3, 4, 'new', NULL, 0);",
        )
        .unwrap();
        let h = History::open(&temp.paths()).unwrap();
        assert_eq!(h.list("", 9).unwrap().len(), 2);
    }

    #[test]
    fn stray_and_missing_recordings_are_sorted_out_on_opening() {
        let (temp, h) = open();
        let id = h.add(1, &pcm(), "x", true).unwrap().unwrap();
        fs::remove_file(h.recording_path(id)).unwrap();
        fs::write(h.recording_path(77), "stray").unwrap();
        drop(h);
        let h = History::open(&temp.paths()).unwrap();
        assert!(!h.get(id).unwrap().unwrap().has_recording);
        assert_eq!(files(&h), 0);
    }
}
