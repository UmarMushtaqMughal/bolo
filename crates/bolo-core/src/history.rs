//! Everything Bolo has transcribed, in one local SQLite file.

use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::notes;
use crate::talk::{self, Overview};

pub type Result<T> = rusqlite::Result<T>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    Dictation,
    File,
    Meeting,
}

impl EntryKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Dictation => "dictation",
            Self::File => "file",
            Self::Meeting => "meeting",
        }
    }

    fn parse(text: &str) -> Self {
        match text {
            "file" => Self::File,
            "meeting" => Self::Meeting,
            _ => Self::Dictation,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimedText {
    pub start_ms: i64,
    pub end_ms: i64,
    /// "Me", "Speaker 1"…, or empty.
    #[serde(default)]
    pub speaker: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: i64,
    pub kind: EntryKind,
    pub created_ms: i64,
    pub title: String,
    pub mode: String,
    /// The app the text was inserted into.
    pub app: String,
    /// What the speech model heard, before replacements and rewriting.
    pub raw_text: String,
    pub final_text: String,
    /// Meeting notes in Markdown.
    pub notes: String,
    pub model: String,
    pub duration_ms: i64,
    /// Time spent recognising and rewriting.
    pub speech_ms: i64,
    pub rewrite_ms: i64,
    /// Why the rewrite was not used, or empty.
    pub notice: String,
    /// The transcribed file, or the folder of a meeting recording.
    pub source: String,
}

impl Entry {
    pub fn new(kind: EntryKind) -> Self {
        Self {
            id: 0,
            kind,
            created_ms: now_ms(),
            title: String::new(),
            mode: String::new(),
            app: String::new(),
            raw_text: String::new(),
            final_text: String::new(),
            notes: String::new(),
            model: String::new(),
            duration_ms: 0,
            speech_ms: 0,
            rewrite_ms: 0,
            notice: String::new(),
            source: String::new(),
        }
    }

    fn from_row(row: &Row<'_>) -> Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            kind: EntryKind::parse(&row.get::<_, String>("kind")?),
            created_ms: row.get("created_ms")?,
            title: row.get("title")?,
            mode: row.get("mode")?,
            app: row.get("app")?,
            raw_text: row.get("raw_text")?,
            final_text: row.get("final_text")?,
            notes: row.get("notes")?,
            model: row.get("model")?,
            duration_ms: row.get("duration_ms")?,
            speech_ms: row.get("speech_ms")?,
            rewrite_ms: row.get("rewrite_ms")?,
            notice: row.get("notice")?,
            source: row.get("source")?,
        })
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Statistics {
    pub dictations: i64,
    pub words: i64,
    /// Total speech dictated, for "time saved" against typing.
    pub spoken_ms: i64,
    /// Median wait between releasing the key and having the text.
    pub median_wait_ms: i64,
}

pub struct History {
    database: Connection,
}

const SCHEMA: &str = "
CREATE TABLE entries (
    id          INTEGER PRIMARY KEY,
    kind        TEXT    NOT NULL,
    created_ms  INTEGER NOT NULL,
    title       TEXT    NOT NULL,
    mode        TEXT    NOT NULL,
    app         TEXT    NOT NULL,
    raw_text    TEXT    NOT NULL,
    final_text  TEXT    NOT NULL,
    notes       TEXT    NOT NULL,
    model       TEXT    NOT NULL,
    duration_ms INTEGER NOT NULL,
    speech_ms   INTEGER NOT NULL,
    rewrite_ms  INTEGER NOT NULL,
    notice      TEXT    NOT NULL,
    source      TEXT    NOT NULL
);
CREATE INDEX entries_by_time ON entries (created_ms DESC);
CREATE TABLE segments (
    entry_id INTEGER NOT NULL REFERENCES entries (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    start_ms INTEGER NOT NULL,
    end_ms   INTEGER NOT NULL,
    speaker  TEXT    NOT NULL,
    text     TEXT    NOT NULL,
    PRIMARY KEY (entry_id, position)
) WITHOUT ROWID;
CREATE VIRTUAL TABLE entries_search USING fts5 (
    title, final_text, raw_text, notes,
    content = 'entries', content_rowid = 'id', tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER entries_added AFTER INSERT ON entries BEGIN
    INSERT INTO entries_search (rowid, title, final_text, raw_text, notes)
    VALUES (new.id, new.title, new.final_text, new.raw_text, new.notes);
END;
CREATE TRIGGER entries_removed AFTER DELETE ON entries BEGIN
    INSERT INTO entries_search (entries_search, rowid, title, final_text, raw_text, notes)
    VALUES ('delete', old.id, old.title, old.final_text, old.raw_text, old.notes);
END;
CREATE TRIGGER entries_changed AFTER UPDATE ON entries BEGIN
    INSERT INTO entries_search (entries_search, rowid, title, final_text, raw_text, notes)
    VALUES ('delete', old.id, old.title, old.final_text, old.raw_text, old.notes);
    INSERT INTO entries_search (rowid, title, final_text, raw_text, notes)
    VALUES (new.id, new.title, new.final_text, new.raw_text, new.notes);
END;
PRAGMA user_version = 1;
";

/// Since version 2. Bolo 0.3 can go on with a file that has it.
const MARKS: &str = "
CREATE TABLE marks (
    entry_id INTEGER NOT NULL REFERENCES entries (id) ON DELETE CASCADE,
    at_ms    INTEGER NOT NULL,
    PRIMARY KEY (entry_id, at_ms)
) WITHOUT ROWID;
PRAGMA user_version = 2;
";

impl History {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        Self::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut database: Connection) -> Result<Self> {
        // The CLI and the app may have the file open at the same time.
        database.busy_timeout(std::time::Duration::from_secs(5))?;
        database.pragma_update(None, "journal_mode", "WAL")?;
        database.pragma_update(None, "synchronous", "NORMAL")?;
        database.pragma_update(None, "foreign_keys", true)?;
        let version: i64 = database.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        for (since, change) in [(1, SCHEMA), (2, MARKS)] {
            if version < since {
                let transaction = database.transaction()?;
                transaction.execute_batch(change)?;
                transaction.commit()?;
            }
        }
        Ok(Self { database })
    }

    pub fn add(&mut self, entry: &Entry, segments: &[TimedText]) -> Result<i64> {
        let transaction = self.database.transaction()?;
        transaction.execute(
            "INSERT INTO entries (kind, created_ms, title, mode, app, raw_text, final_text, notes,
                                  model, duration_ms, speech_ms, rewrite_ms, notice, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                entry.kind.as_str(),
                entry.created_ms,
                entry.title,
                entry.mode,
                entry.app,
                entry.raw_text,
                entry.final_text,
                entry.notes,
                entry.model,
                entry.duration_ms,
                entry.speech_ms,
                entry.rewrite_ms,
                entry.notice,
                entry.source,
            ],
        )?;
        let id = transaction.last_insert_rowid();
        {
            let mut insert = transaction.prepare(
                "INSERT INTO segments (entry_id, position, start_ms, end_ms, speaker, text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for (position, segment) in segments.iter().enumerate() {
                insert.execute(params![
                    id,
                    position as i64,
                    segment.start_ms,
                    segment.end_ms,
                    segment.speaker,
                    segment.text
                ])?;
            }
        }
        transaction.commit()?;
        Ok(id)
    }

    /// Newest first. `search` matches word beginnings in any text field.
    pub fn list(&self, search: &str, kind: Option<EntryKind>, limit: u32, offset: u32) -> Result<Vec<Entry>> {
        let kind = kind.map_or("", EntryKind::as_str);
        let query = search_query(search);
        let sql = if query.is_empty() {
            "SELECT * FROM entries WHERE (?1 = '' OR kind = ?1) AND ?2 = ''
             ORDER BY created_ms DESC, id DESC LIMIT ?3 OFFSET ?4"
        } else {
            "SELECT entries.* FROM entries_search
             JOIN entries ON entries.id = entries_search.rowid
             WHERE (?1 = '' OR kind = ?1) AND entries_search MATCH ?2
             ORDER BY created_ms DESC, id DESC LIMIT ?3 OFFSET ?4"
        };
        self.database
            .prepare_cached(sql)?
            .query_map(params![kind, query, limit, offset], Entry::from_row)?
            .collect()
    }

    pub fn get(&self, id: i64) -> Result<Option<Entry>> {
        self.database
            .query_row("SELECT * FROM entries WHERE id = ?1", [id], Entry::from_row)
            .optional()
    }

    pub fn segments(&self, id: i64) -> Result<Vec<TimedText>> {
        self.database
            .prepare_cached(
                "SELECT start_ms, end_ms, speaker, text FROM segments
                 WHERE entry_id = ?1 ORDER BY position",
            )?
            .query_map([id], |row| {
                Ok(TimedText {
                    start_ms: row.get(0)?,
                    end_ms: row.get(1)?,
                    speaker: row.get(2)?,
                    text: row.get(3)?,
                })
            })?
            .collect()
    }

    /// Who speaks when in each meeting, by the id of its entry.
    pub fn overviews(&self) -> Result<HashMap<i64, Overview>> {
        let mut statement = self.database.prepare_cached(
            "SELECT id, duration_ms, start_ms, end_ms, speaker FROM entries
             JOIN segments ON segments.entry_id = entries.id
             WHERE kind = 'meeting' ORDER BY id, position",
        )?;
        let mut rows = statement.query([])?;
        let mut meetings: HashMap<i64, (i64, Vec<TimedText>)> = HashMap::new();
        while let Some(row) = rows.next()? {
            let (_, segments) = meetings.entry(row.get(0)?).or_insert((row.get(1)?, Vec::new()));
            segments.push(TimedText {
                start_ms: row.get(2)?,
                end_ms: row.get(3)?,
                speaker: row.get(4)?,
                text: String::new(),
            });
        }
        Ok(meetings
            .into_iter()
            .map(|(id, (duration_ms, segments))| (id, talk::overview(&segments, duration_ms)))
            .collect())
    }

    /// Moments of a recording that the user marked, in milliseconds.
    pub fn marks(&self, id: i64) -> Result<Vec<i64>> {
        self.database
            .prepare_cached("SELECT at_ms FROM marks WHERE entry_id = ?1 ORDER BY at_ms")?
            .query_map([id], |row| row.get(0))?
            .collect()
    }

    pub fn add_marks(&mut self, id: i64, marks: &[i64]) -> Result<()> {
        let transaction = self.database.transaction()?;
        for at_ms in marks {
            transaction.execute(
                "INSERT OR IGNORE INTO marks (entry_id, at_ms) VALUES (?1, ?2)",
                params![id, at_ms],
            )?;
        }
        transaction.commit()
    }

    /// Give a voice its name, in the transcript and in the notes.
    pub fn rename_speaker(&mut self, id: i64, from: &str, to: &str) -> Result<()> {
        let transaction = self.database.transaction()?;
        transaction.execute(
            "UPDATE segments SET speaker = ?3 WHERE entry_id = ?1 AND speaker = ?2",
            params![id, from, to],
        )?;
        let written: String =
            transaction.query_row("SELECT notes FROM entries WHERE id = ?1", [id], |row| row.get(0))?;
        transaction.execute(
            "UPDATE entries SET notes = ?2 WHERE id = ?1",
            params![id, notes::renamed(&written, from, to)],
        )?;
        transaction.commit()
    }

    pub fn set_notes(&self, id: i64, notes: &str) -> Result<()> {
        self.database
            .execute("UPDATE entries SET notes = ?2 WHERE id = ?1", params![id, notes])?;
        Ok(())
    }

    pub fn set_title(&self, id: i64, title: &str) -> Result<()> {
        self.database
            .execute("UPDATE entries SET title = ?2 WHERE id = ?1", params![id, title])?;
        Ok(())
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.database.execute("DELETE FROM entries WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Delete everything and shrink the file, so the text is really gone.
    pub fn clear(&self) -> Result<()> {
        self.database.execute_batch(
            "DELETE FROM entries;
             INSERT INTO entries_search (entries_search) VALUES ('rebuild');
             VACUUM;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )
    }

    /// Apply the "delete dictations after N days" setting. Files and meetings stay.
    pub fn delete_older_than(&self, days: u32) -> Result<usize> {
        if days == 0 {
            return Ok(0);
        }
        self.database.execute(
            "DELETE FROM entries WHERE kind = 'dictation' AND created_ms < ?1",
            [now_ms() - i64::from(days) * 86_400_000],
        )
    }

    pub fn statistics(&self) -> Result<Statistics> {
        let mut statement = self.database.prepare_cached(
            "SELECT final_text, duration_ms, speech_ms + rewrite_ms FROM entries
             WHERE kind = 'dictation'",
        )?;
        let mut statistics = Statistics::default();
        let mut waits = Vec::new();
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let text: String = row.get(0)?;
            statistics.dictations += 1;
            statistics.words += text.split_whitespace().count() as i64;
            statistics.spoken_ms += row.get::<_, i64>(1)?;
            waits.push(row.get::<_, i64>(2)?);
        }
        waits.sort_unstable();
        statistics.median_wait_ms = waits.get(waits.len() / 2).copied().unwrap_or(0);
        Ok(statistics)
    }
}

/// Quote each word so characters with meaning in FTS5 syntax are just text.
fn search_query(search: &str) -> String {
    search
        .split_whitespace()
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictation(text: &str, created_ms: i64) -> Entry {
        Entry {
            created_ms,
            raw_text: text.to_lowercase(),
            final_text: text.into(),
            duration_ms: 3_000,
            speech_ms: 700,
            rewrite_ms: 300,
            ..Entry::new(EntryKind::Dictation)
        }
    }

    #[test]
    fn entries_can_be_searched_and_paged() {
        let mut history = History::in_memory().unwrap();
        history
            .add(&dictation("Kal Lahore ja raha hoon.", 1), &[])
            .unwrap();
        history
            .add(&dictation("Review the pull request.", 2), &[])
            .unwrap();
        history
            .add(&dictation("Karachi mein barish hai.", 3), &[])
            .unwrap();

        let all = history.list("", None, 10, 0).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].final_text, "Karachi mein barish hai.", "newest first");
        assert_eq!(
            history.list("", None, 1, 1).unwrap()[0].final_text,
            "Review the pull request."
        );
        assert_eq!(
            history.list("laho", None, 10, 0).unwrap().len(),
            1,
            "word beginnings match"
        );
        assert!(history.list("lahore karachi", None, 10, 0).unwrap().is_empty());
        for odd in ["\"", "a* OR b", "NEAR(", "pull-request", "'"] {
            history
                .list(odd, None, 10, 0)
                .unwrap_or_else(|error| panic!("{odd}: {error}"));
        }
    }

    #[test]
    fn segments_follow_their_entry() {
        let mut history = History::in_memory().unwrap();
        let segment = |start: i64, text: &str| TimedText {
            start_ms: start,
            end_ms: start + 900,
            speaker: "Me".into(),
            text: text.into(),
        };
        let id = history
            .add(
                &Entry::new(EntryKind::Meeting),
                &[segment(0, "salam"), segment(1_000, "ji")],
            )
            .unwrap();
        assert_eq!(history.segments(id).unwrap().len(), 2);
        assert_eq!(history.segments(id).unwrap()[1].text, "ji");
        history.delete(id).unwrap();
        assert!(history.get(id).unwrap().is_none());
        assert!(history.segments(id).unwrap().is_empty());
    }

    #[test]
    fn a_voice_gets_its_name_everywhere() {
        let mut history = History::in_memory().unwrap();
        let segment = |speaker: &str| TimedText {
            end_ms: 900,
            speaker: speaker.into(),
            text: "salam".into(),
            ..TimedText::default()
        };
        let mut meeting = Entry::new(EntryKind::Meeting);
        meeting.notes = "- [ ] **Speaker 1**: Call Speaker 10".into();
        let id = history
            .add(&meeting, &[segment("Speaker 1"), segment("Speaker 10")])
            .unwrap();
        history.rename_speaker(id, "Speaker 1", "Bilal").unwrap();
        let speakers: Vec<String> = history
            .segments(id)
            .unwrap()
            .into_iter()
            .map(|segment| segment.speaker)
            .collect();
        assert_eq!(speakers, ["Bilal", "Speaker 10"]);
        assert_eq!(
            history.get(id).unwrap().unwrap().notes,
            "- [ ] **Bilal**: Call Speaker 10"
        );
        assert_eq!(history.overviews().unwrap()[&id].voices, ["Bilal", "Speaker 10"]);
    }

    #[test]
    fn marks_belong_to_their_entry() {
        let mut history = History::in_memory().unwrap();
        let id = history.add(&Entry::new(EntryKind::Meeting), &[]).unwrap();
        history.add_marks(id, &[9_000, 2_000, 9_000]).unwrap();
        assert_eq!(history.marks(id).unwrap(), [2_000, 9_000]);
        history.delete(id).unwrap();
        assert!(history.marks(id).unwrap().is_empty());
    }

    #[test]
    fn a_history_of_version_0_3_goes_on() {
        let path = std::env::temp_dir().join(format!("bolo-history-old-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let old = Connection::open(&path).unwrap();
        old.execute_batch(SCHEMA).unwrap();
        drop(old);
        let mut history = History::open(&path).unwrap();
        let id = history.add(&dictation("purana", 5), &[]).unwrap();
        history.add_marks(id, &[1]).unwrap();
        drop(history);
        assert_eq!(History::open(&path).unwrap().marks(id).unwrap(), [1]);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn notes_become_searchable() {
        let mut history = History::in_memory().unwrap();
        let id = history.add(&Entry::new(EntryKind::Meeting), &[]).unwrap();
        history.set_notes(id, "Decided to ship on Friday").unwrap();
        assert_eq!(
            history
                .list("friday", Some(EntryKind::Meeting), 5, 0)
                .unwrap()
                .len(),
            1
        );
        assert!(history
            .list("friday", Some(EntryKind::File), 5, 0)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn old_dictations_expire_but_meetings_stay() {
        let mut history = History::in_memory().unwrap();
        history.add(&dictation("purani baat", 1_000), &[]).unwrap();
        history.add(&dictation("nayi baat", now_ms()), &[]).unwrap();
        let mut meeting = Entry::new(EntryKind::Meeting);
        meeting.created_ms = 1_000;
        history.add(&meeting, &[]).unwrap();
        assert_eq!(history.delete_older_than(0).unwrap(), 0, "0 keeps everything");
        assert_eq!(history.delete_older_than(30).unwrap(), 1);
        assert_eq!(history.list("", None, 10, 0).unwrap().len(), 2);
    }

    #[test]
    fn statistics_and_clearing() {
        let mut history = History::in_memory().unwrap();
        history.add(&dictation("ek do teen", 1), &[]).unwrap();
        let statistics = history.statistics().unwrap();
        assert_eq!((statistics.dictations, statistics.words), (1, 3));
        assert_eq!(statistics.median_wait_ms, 1_000);
        history.clear().unwrap();
        assert!(history.list("", None, 10, 0).unwrap().is_empty());
        assert!(history.list("teen", None, 10, 0).unwrap().is_empty());
    }

    #[test]
    fn the_file_reopens_with_its_content() {
        let path = std::env::temp_dir().join(format!("bolo-history-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        History::open(&path)
            .unwrap()
            .add(&dictation("yaad rakhna", 5), &[])
            .unwrap();
        assert_eq!(
            History::open(&path)
                .unwrap()
                .list("yaad", None, 5, 0)
                .unwrap()
                .len(),
            1
        );
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }
}
