//! What a text was before plugins changed it, so a bad plugin can't take away
//! what was said.
//!
//! It's in a table of its own, which an older Yappr doesn't notice. The
//! trigger makes sure that one deletes it all the same.

use super::History;
use anyhow::Result;
use rusqlite::{Connection, params};

pub(super) fn create(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS original (
             id INTEGER PRIMARY KEY,
             text TEXT NOT NULL
         );
         CREATE TRIGGER IF NOT EXISTS forget_original AFTER DELETE ON dictation
         BEGIN
             DELETE FROM original WHERE id = OLD.id;
         END;",
    )?;
    Ok(())
}

impl History {
    /// Keeps `text` beside an entry, if the entry is there and says something
    /// else.
    pub fn set_original(&self, id: i64, text: &str) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO original (id, text)
             SELECT id, ?2 FROM dictation WHERE id = ?1 AND text IS NOT ?2",
            params![id, text],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::testing::Temp;

    fn count(h: &History) -> i64 {
        h.db.query_row("SELECT COUNT(*) FROM original", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn a_changed_text_keeps_what_it_was() {
        let temp = Temp::new();
        let h = History::open(&temp.paths()).unwrap();
        let id = h.add(1, &[0.; 800], "HELLO", true).unwrap().unwrap();
        h.set_original(id, "HELLO").unwrap();
        assert_eq!(h.get(id).unwrap().unwrap().original, None);
        h.set_original(id, "hello").unwrap();
        let entry = h.get(id).unwrap().unwrap();
        assert_eq!(entry.original.as_deref(), Some("hello"));

        let deleted = h.delete(id).unwrap().unwrap();
        assert_eq!(count(&h), 0);
        h.restore(&deleted).unwrap();
        assert_eq!(h.get(id).unwrap(), Some(entry));

        h.clear_transcribed().unwrap();
        assert_eq!(count(&h), 0);
        // Deleted while the plugins still had it.
        h.set_original(id, "hello").unwrap();
        assert_eq!(count(&h), 0);
    }

    #[test]
    fn a_history_from_before_plugins_is_still_read() {
        let temp = Temp::new();
        let paths = temp.paths();
        let h = History::open(&paths).unwrap();
        h.add(1, &[0.; 800], "hello", true).unwrap();
        h.db.execute_batch("DROP TRIGGER forget_original; DROP TABLE original;")
            .unwrap();
        drop(h);
        let h = History::open(&paths).unwrap();
        assert_eq!(h.list("", 9).unwrap()[0].text.as_deref(), Some("hello"));
    }
}
