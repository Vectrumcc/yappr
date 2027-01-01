//! An entry that was tried again with another model has two texts until someone
//! decides. The entry itself stays as it is meanwhile, so an older Yappr shows
//! it as before.

use super::History;
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

/// The text of another model, next to the one of the entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Second {
    pub model: String,
    pub text: String,
}

/// What became of a text from another model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attempted {
    /// It waits next to the entry's text, or is the first one it has.
    Written,
    Same,
    /// The entry was deleted meanwhile.
    Gone,
}

/// Adds what an older history doesn't have yet. The version stays the same,
/// because an older Yappr gets along with it: it names the columns it wants,
/// and the trigger works there as well.
pub(super) fn prepare(db: &Connection) -> rusqlite::Result<()> {
    let has = |what: &str| -> rusqlite::Result<bool> {
        db.query_row(what, [], |r| r.get::<_, i64>(0))
            .map(|n| n > 0)
    };
    if !has("SELECT COUNT(*) FROM pragma_table_info('dictation') WHERE name = 'model'")? {
        db.execute_batch("ALTER TABLE dictation ADD COLUMN model TEXT")?;
    }
    if !has("SELECT COUNT(*) FROM sqlite_master WHERE name = 'forget_attempt'")? {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS attempt (
                 id INTEGER PRIMARY KEY,
                 model TEXT NOT NULL,
                 text TEXT NOT NULL
             );
             CREATE TRIGGER forget_attempt AFTER DELETE ON dictation
             BEGIN DELETE FROM attempt WHERE id = OLD.id; END",
        )?;
    }
    Ok(())
}

impl History {
    /// Remembers which model wrote an entry's text, if that is known.
    pub fn note_model(&self, id: i64, model: Option<&str>) {
        let noted = self.db.execute(
            "UPDATE dictation SET model = ? WHERE id = ?",
            params![model, id],
        );
        // The text is in there, and that is what counts.
        if let Err(e) = noted {
            log::warn!("the model can't be written down: {e}");
        }
    }

    /// Puts another model's text next to the one that is there. A failed entry
    /// has none, so it simply gets this one.
    pub fn attempted(&self, id: i64, model: &str, text: &str) -> Result<Attempted> {
        let change = self.db.unchecked_transaction()?;
        let now: Option<Option<String>> = self
            .db
            .query_row("SELECT text FROM dictation WHERE id = ?", [id], |r| {
                r.get(0)
            })
            .optional()?;
        let Some(now) = now else {
            return Ok(Attempted::Gone);
        };
        if now.as_deref() == Some(text) {
            return Ok(Attempted::Same);
        }
        if now.is_some() {
            self.db.execute(
                "INSERT OR REPLACE INTO attempt (id, model, text) VALUES (?, ?, ?)",
                params![id, model, text],
            )?;
        } else {
            self.db.execute(
                "UPDATE dictation SET text = ?, problem = NULL, model = ? WHERE id = ?",
                params![text, model, id],
            )?;
        }
        change.commit()?;
        if now.is_none()
            && let Err(e) = self.prune()
        {
            log::warn!("old recordings can't be deleted: {e:#}");
        }
        Ok(Attempted::Written)
    }

    /// Keeps one of the two texts and forgets the other.
    pub fn settle(&self, id: i64, take_new: bool) -> Result<()> {
        let change = self.db.unchecked_transaction()?;
        if take_new {
            self.db.execute(
                "UPDATE dictation SET text = attempt.text, model = attempt.model, problem = NULL
                 FROM attempt WHERE attempt.id = dictation.id AND dictation.id = ?",
                [id],
            )?;
        }
        self.db.execute("DELETE FROM attempt WHERE id = ?", [id])?;
        change.commit()?;
        Ok(())
    }

    /// Brings back what [`Self::restore`] needs besides the entry.
    pub(super) fn restore_attempt(&self, id: i64, second: &Second) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO attempt (id, model, text) VALUES (?, ?, ?)",
            params![id, second.model, second.text],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::{Paths, testing::Temp};

    /// The history as Yappr 1.0 made it.
    const BEFORE: &str = "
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
        PRAGMA user_version = 1;";

    fn pcm() -> Vec<f32> {
        vec![0.25; 8000]
    }

    fn open() -> (Temp, Paths, History) {
        let temp = Temp::new();
        let paths = temp.paths();
        let history = History::open(&paths).unwrap();
        (temp, paths, history)
    }

    fn second(h: &History, id: i64) -> Option<(String, String)> {
        let second = h.get(id).unwrap().unwrap().second;
        second.map(|s| (s.model, s.text))
    }

    fn text(h: &History, id: i64) -> (Option<String>, Option<String>) {
        let entry = h.get(id).unwrap().unwrap();
        (entry.text, entry.model)
    }

    #[test]
    fn both_texts_stay_until_someone_decides() {
        let (_temp, paths, h) = open();
        let id = h.add(1, &pcm(), "wreck a nice beach").unwrap();
        h.note_model(id, Some("small"));
        for take_new in [false, true] {
            let done = h.attempted(id, "large", "recognise speech").unwrap();
            assert_eq!(done, Attempted::Written);
            // Also if Yappr ends in between.
            let h = History::open(&paths).unwrap();
            assert_eq!(text(&h, id).0.unwrap(), "wreck a nice beach");
            let new = ("large".to_owned(), "recognise speech".to_owned());
            assert_eq!(second(&h, id), Some(new));
            h.settle(id, take_new).unwrap();
            assert_eq!(second(&h, id), None);
            let (words, model) = if take_new {
                ("recognise speech", "large")
            } else {
                ("wreck a nice beach", "small")
            };
            assert_eq!(text(&h, id), (Some(words.into()), Some(model.into())));
        }
    }

    #[test]
    fn a_failed_entry_gets_the_text_right_away() {
        let (_temp, _, h) = open();
        let id = h.add_failed(1, &pcm(), "Desktop is off").unwrap();
        assert_eq!(h.attempted(id, "large", "hi").unwrap(), Attempted::Written);
        assert_eq!(text(&h, id), (Some("hi".into()), Some("large".into())));
        let entry = h.get(id).unwrap().unwrap();
        assert_eq!((entry.problem, entry.second), (None, None));
    }

    #[test]
    fn the_same_text_or_no_entry_changes_nothing() {
        let (_temp, _, h) = open();
        let id = h.add(1, &pcm(), "hi").unwrap();
        let before = h.get(id).unwrap();
        assert_eq!(h.attempted(id, "large", "hi").unwrap(), Attempted::Same);
        assert_eq!(h.get(id).unwrap(), before);
        assert_eq!(h.attempted(99, "large", "hi").unwrap(), Attempted::Gone);
        h.settle(99, true).unwrap();
        assert_eq!(h.count().unwrap(), 1);
    }

    #[test]
    fn deleting_takes_both_texts_and_undo_brings_both_back() {
        let (_temp, _, h) = open();
        let left = || -> i64 {
            h.db.query_row("SELECT COUNT(*) FROM attempt", [], |r| r.get(0))
                .unwrap()
        };
        let id = h.add(1, &pcm(), "one").unwrap();
        h.note_model(id, Some("small"));
        h.attempted(id, "large", "two").unwrap();
        let before = h.get(id).unwrap();
        let deleted = h.delete(id).unwrap().unwrap();
        assert_eq!(left(), 0);
        h.restore(&deleted).unwrap();
        assert_eq!(h.get(id).unwrap(), before);
        h.clear().unwrap();
        assert_eq!(left(), 0);
    }

    #[test]
    fn an_old_history_gets_what_is_missing_and_stays_as_it_was() {
        let temp = Temp::new();
        let paths = temp.paths();
        paths.create().unwrap();
        let old = Connection::open(paths.database()).unwrap();
        old.execute_batch(BEFORE).unwrap();
        old.execute_batch(
            "INSERT INTO dictation (created, seconds, text) VALUES (5, 1.5, 'from before')",
        )
        .unwrap();
        drop(old);
        for _ in 0..2 {
            let h = History::open(&paths).unwrap();
            let entry = h.list("", 9).unwrap().remove(0);
            assert_eq!(entry.text.as_deref(), Some("from before"));
            assert_eq!((entry.model, entry.second), (None, None));
        }
    }

    /// What Yappr 1.0 does with the list after going back to it.
    #[test]
    fn an_older_yappr_gets_along_with_the_new_history() {
        let (_temp, paths, h) = open();
        let id = h.add(1, &pcm(), "one").unwrap();
        h.attempted(id, "large", "two").unwrap();
        drop(h);
        let old = Connection::open(paths.database()).unwrap();
        let version: i64 = old
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, 1);
        let columns = "id, created, seconds, text, problem, recording";
        let words: String = old
            .query_row(&format!("SELECT {columns} FROM dictation"), [], |r| {
                r.get(3)
            })
            .unwrap();
        assert_eq!(words, "one");
        old.execute(
            "INSERT INTO dictation (created, seconds, text, problem, recording)
             VALUES (2, 0.5, 'from the old one', NULL, 0)",
            [],
        )
        .unwrap();
        old.execute("DELETE FROM dictation WHERE id = ?", [id])
            .unwrap();
        drop(old);
        // And forward again. Nothing is left of the one that was deleted.
        let h = History::open(&paths).unwrap();
        let entry = h.list("", 9).unwrap().remove(0);
        assert_eq!(entry.text.as_deref(), Some("from the old one"));
        assert_eq!((entry.model, entry.second), (None, None));
        let left: i64 =
            h.db.query_row("SELECT COUNT(*) FROM attempt", [], |r| r.get(0))
                .unwrap();
        assert_eq!(left, 0);
    }
}
