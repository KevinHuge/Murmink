//! Aggregate counters are independent of optional transcript history.
use rusqlite::{params, Connection, Result};
use serde::Serialize;
use std::path::Path;

#[derive(Default, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    characters: u64,
    duration_ms: u64,
    sessions: u64,
}

#[derive(Default, Debug, Serialize)]
pub struct Usage {
    today: Counts,
    total: Counts,
}

pub struct Dictation {
    characters: usize,
    duration_ms: usize,
}

impl Dictation {
    pub fn completed(text: &str, samples: usize, imported: bool) -> Option<Self> {
        if imported || samples == 0 {
            return None;
        }
        let characters = text.chars().filter(|c| c.is_alphanumeric()).count();
        (characters > 0).then_some(Self {
            characters,
            duration_ms: samples * 1000 / crate::mic::PCM_RATE,
        })
    }
}

fn open(root: &Path) -> Result<Connection> {
    let db = Connection::open(root.join("settings.db"))?;
    db.busy_timeout(std::time::Duration::from_millis(3000))?;
    db.execute_batch(
        "PRAGMA journal_mode=WAL;
        CREATE TABLE IF NOT EXISTS dictation_usage (
            scope TEXT PRIMARY KEY CHECK(scope IN ('today','total')),
            day TEXT NOT NULL,
            characters INTEGER NOT NULL,
            duration_ms INTEGER NOT NULL,
            sessions INTEGER NOT NULL
        );",
    )?;
    Ok(db)
}

pub fn record(root: &Path, entry: Dictation) -> Result<()> {
    // A single atomic statement updates both counters. Only the daily row
    // changes date, so the first new dictation each day replaces yesterday.
    open(root)?.execute(
        "INSERT INTO dictation_usage (scope, day, characters, duration_ms, sessions)
         VALUES ('today', date('now','localtime'), ?1, ?2, 1),
                ('total', '', ?1, ?2, 1)
         ON CONFLICT(scope) DO UPDATE SET
            day = excluded.day,
            characters = IIF(day = excluded.day, characters, 0) + excluded.characters,
            duration_ms = IIF(day = excluded.day, duration_ms, 0) + excluded.duration_ms,
            sessions = IIF(day = excluded.day, sessions, 0) + 1",
        params![entry.characters, entry.duration_ms],
    )?;
    Ok(())
}

pub fn read(root: &Path) -> Result<Usage> {
    let db = open(root)?;
    let mut query = db.prepare(
        "SELECT scope, characters, duration_ms, sessions FROM dictation_usage
         WHERE scope = 'total' OR day = date('now','localtime')",
    )?;
    let mut rows = query.query([])?;
    let mut usage = Usage::default();
    while let Some(row) = rows.next()? {
        let counts = Counts {
            characters: row.get(1)?,
            duration_ms: row.get(2)?,
            sessions: row.get(3)?,
        };
        if row.get::<_, String>(0)? == "today" {
            usage.today = counts;
        } else {
            usage.total = counts;
        }
    }
    Ok(usage)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_and_empty_results_do_not_count() {
        assert!(Dictation::completed("导入", 16000, true).is_none());
        assert!(Dictation::completed("  …。", 16000, false).is_none());
        assert!(Dictation::completed("test", 0, false).is_none());
    }

    #[test]
    fn persists_only_two_counters_and_resets_the_day() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "voice-usage-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        assert_eq!(read(&root)?.total, Counts::default());
        record(
            &root,
            Dictation::completed("你好，GitHub 42！", 24000, false).unwrap(),
        )?;
        record(&root, Dictation::completed("OK", 8000, false).unwrap())?;
        let first = read(&root)?;
        assert_eq!(
            first.today,
            Counts {
                characters: 12,
                duration_ms: 2000,
                sessions: 2
            }
        );
        assert_eq!(first.today, first.total);
        open(&root)?.execute(
            "UPDATE dictation_usage SET day='2000-01-01' WHERE scope='today'",
            [],
        )?;
        assert_eq!(read(&root)?.today, Counts::default());
        record(
            &root,
            Dictation::completed("新的一天", 16000, false).unwrap(),
        )?;
        let next = read(&root)?;
        assert_eq!(
            next.today,
            Counts {
                characters: 4,
                duration_ms: 1000,
                sessions: 1
            }
        );
        assert_eq!(
            next.total,
            Counts {
                characters: 16,
                duration_ms: 3000,
                sessions: 3
            }
        );
        assert_eq!(
            open(&root)?.query_row("SELECT COUNT(*) FROM dictation_usage", [], |r| r
                .get::<_, u64>(0))?,
            2
        );
        std::fs::remove_dir_all(root).unwrap();
        Ok(())
    }
}
