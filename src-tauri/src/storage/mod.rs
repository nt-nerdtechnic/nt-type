//! Local SQLite storage: dictation history + personal dictionary.
//! All data stays on the user's machine (privacy-first).

use std::path::Path;
use std::sync::Mutex;

use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;

/// Pragmas applied at every open: WAL for faster writes + crash safety;
/// NORMAL sync is safe with WAL and cuts fsyncs; 2MB page cache for searches.
const INIT: &str = "
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
PRAGMA cache_size=-2000;
";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS history (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at    TEXT NOT NULL DEFAULT (datetime('now')),
    raw_text      TEXT NOT NULL,
    polished_text TEXT NOT NULL,
    language      TEXT,
    duration_ms   INTEGER
);
CREATE TABLE IF NOT EXISTS dictionary (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    word          TEXT NOT NULL UNIQUE,
    pronunciation TEXT,
    created_at    TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_history_created ON history(created_at DESC);
";

#[derive(Debug, Clone, Serialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub created_at: String,
    pub raw_text: String,
    pub polished_text: String,
    pub language: Option<String>,
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DictEntry {
    pub id: i64,
    pub word: String,
    pub pronunciation: Option<String>,
}

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(INIT)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn add_history(
        &self,
        raw: &str,
        polished: &str,
        language: Option<&str>,
        duration_ms: Option<i64>,
    ) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO history (raw_text, polished_text, language, duration_ms) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![raw, polished, language, duration_ms],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_history(&self, limit: i64) -> Result<Vec<HistoryEntry>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare_cached(
            "SELECT id, created_at, raw_text, polished_text, language, duration_ms
             FROM history ORDER BY created_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], Self::map_history)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn search_history(&self, query: &str, limit: i64) -> Result<Vec<HistoryEntry>> {
        let conn = self.conn.lock().unwrap();
        let like = format!("%{}%", query);
        let mut stmt = conn.prepare_cached(
            "SELECT id, created_at, raw_text, polished_text, language, duration_ms
             FROM history WHERE polished_text LIKE ?1 OR raw_text LIKE ?1
             ORDER BY created_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(rusqlite::params![like, limit], Self::map_history)?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn delete_history(&self, id: i64) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM history WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn add_word(&self, word: &str, pronunciation: Option<&str>) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO dictionary (word, pronunciation) VALUES (?1, ?2)",
            rusqlite::params![word, pronunciation],
        )?;
        Ok(())
    }

    pub fn list_words(&self) -> Result<Vec<DictEntry>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt =
            conn.prepare_cached("SELECT id, word, pronunciation FROM dictionary ORDER BY word")?;
        let rows = stmt.query_map([], |row| {
            Ok(DictEntry {
                id: row.get(0)?,
                word: row.get(1)?,
                pronunciation: row.get(2)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// Just the words, for injecting into the polish prompt.
    pub fn words(&self) -> Vec<String> {
        self.list_words()
            .map(|v| v.into_iter().map(|e| e.word).collect())
            .unwrap_or_default()
    }

    pub fn delete_word(&self, id: i64) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM dictionary WHERE id = ?1", [id])?;
        Ok(())
    }

    fn map_history(row: &rusqlite::Row) -> rusqlite::Result<HistoryEntry> {
        Ok(HistoryEntry {
            id: row.get(0)?,
            created_at: row.get(1)?,
            raw_text: row.get(2)?,
            polished_text: row.get(3)?,
            language: row.get(4)?,
            duration_ms: row.get(5)?,
        })
    }

    #[cfg(test)]
    fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_insert_and_list() {
        let db = Db::open_in_memory().unwrap();
        db.add_history("raw text", "polished text", Some("zh"), Some(1200))
            .unwrap();
        let list = db.list_history(10).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].polished_text, "polished text");
        assert_eq!(list[0].language.as_deref(), Some("zh"));
    }

    #[test]
    fn history_search_matches_both_fields() {
        let db = Db::open_in_memory().unwrap();
        db.add_history("hello world", "你好世界", None, None).unwrap();
        assert_eq!(db.search_history("世界", 10).unwrap().len(), 1);
        assert_eq!(db.search_history("hello", 10).unwrap().len(), 1);
        assert_eq!(db.search_history("nomatch", 10).unwrap().len(), 0);
    }

    #[test]
    fn dictionary_add_list_delete() {
        let db = Db::open_in_memory().unwrap();
        db.add_word("Rust", None).unwrap();
        db.add_word("GitHub", Some("git-hub")).unwrap();
        assert_eq!(db.words().len(), 2);

        let list = db.list_words().unwrap();
        let id = list[0].id;
        db.delete_word(id).unwrap();
        assert_eq!(db.list_words().unwrap().len(), 1);
    }

    #[test]
    fn dictionary_dedups_on_word() {
        let db = Db::open_in_memory().unwrap();
        db.add_word("Rust", None).unwrap();
        db.add_word("Rust", Some("rust")).unwrap();
        assert_eq!(db.words().len(), 1);
    }
}
