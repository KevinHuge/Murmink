//! Optional local text history. The usage counters and credentials live elsewhere.
use anyhow::Result;
use rusqlite::{params, Connection, TransactionBehavior};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};
use voice::writing::Draft;

const PAGE_SIZE: usize = 40;

#[derive(Clone)]
pub struct Store {
    path: PathBuf,
    generation: Arc<AtomicU64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    id: i64,
    created: i64,
    text: String,
    raw: String,
    engine: String,
    fallback: bool,
}

#[derive(Serialize)]
pub struct Page {
    rows: Vec<Row>,
    more: bool,
}

pub struct Pending {
    generation: u64,
    text: String,
    raw: String,
    engine: String,
    fallback: bool,
}

impl Store {
    pub fn new(root: &Path) -> Self {
        Self {
            path: root.join("history.db"),
            generation: Default::default(),
        }
    }

    fn open(&self) -> Result<Connection> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .mode(0o600)
                .open(&self.path)?;
        }
        let db = Connection::open(&self.path)?;
        db.busy_timeout(std::time::Duration::from_millis(3000))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
        PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS dictations(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            created INTEGER NOT NULL DEFAULT (unixepoch()),
            text TEXT NOT NULL, raw TEXT, engine TEXT NOT NULL, fallback INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS by_date ON dictations(created);",
        )?;
        Ok(db)
    }

    pub fn pending(&self, enabled: bool, draft: Draft, engine: &str) -> Option<Pending> {
        enabled.then(|| Pending {
            generation: self.generation.load(Ordering::SeqCst),
            text: draft.text,
            raw: draft.raw,
            engine: engine.into(),
            fallback: draft.fallback.is_some(),
        })
    }

    pub fn append(&self, item: Pending, days: u32) -> Result<()> {
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Do not restore a queued result after the user has cleared history.
        if item.generation != self.generation.load(Ordering::SeqCst) {
            return Ok(());
        }
        prune(&tx, days)?;
        tx.execute(
            "INSERT INTO dictations(text,raw,engine,fallback) VALUES(?1,NULLIF(?2,?1),?3,?4)",
            params![item.text, item.raw, item.engine, item.fallback],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn expire(&self, days: u32) -> Result<usize> {
        if days == 0 || !self.path.exists() {
            return Ok(0);
        }
        prune(&self.open()?, days)
    }

    pub fn page(&self, days: u32, query: &str, before: Option<i64>) -> Result<Page> {
        if !self.path.exists() {
            return Ok(Page {
                rows: vec![],
                more: false,
            });
        }
        let db = self.open()?;
        prune(&db, days)?;
        let mut stmt=db.prepare(
            "SELECT id,created,text,COALESCE(raw,text),engine,fallback FROM dictations
            WHERE id < ?1 AND (?2='' OR instr(lower(text),lower(?2))>0 OR instr(lower(raw),lower(?2))>0)
            ORDER BY id DESC LIMIT ?3")?;
        let mut rows = stmt
            .query_map(
                params![before.unwrap_or(i64::MAX), query.trim(), PAGE_SIZE + 1],
                |r| {
                    Ok(Row {
                        id: r.get(0)?,
                        created: r.get(1)?,
                        text: r.get(2)?,
                        raw: r.get(3)?,
                        engine: r.get(4)?,
                        fallback: r.get(5)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let more = rows.len() > PAGE_SIZE;
        rows.truncate(PAGE_SIZE);
        Ok(Page { rows, more })
    }

    pub fn remove(&self, id: Option<i64>) -> Result<()> {
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(id) = id {
            tx.execute("DELETE FROM dictations WHERE id=?1", [id])?;
        } else {
            tx.execute("DELETE FROM dictations", [])?;
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        tx.commit()?;
        Ok(())
    }
}

fn prune(db: &Connection, days: u32) -> Result<usize> {
    if days == 0 {
        return Ok(0);
    }
    Ok(db.execute(
        "DELETE FROM dictations WHERE created <= unixepoch()-?1*86400",
        [days],
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draft() -> Draft {
        Draft {
            text: "周三开会 100%".into(),
            raw: "周二不对周三开会 Project_X".into(),
            fallback: None,
        }
    }

    #[test]
    fn retention_search_and_deletion() -> Result<()> {
        let root = std::env::temp_dir().join(format!("vi-history-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let store = Store::new(&root);
        assert!(store.pending(false, draft(), "apple").is_none());
        assert!(store.page(7, "", None)?.rows.is_empty() && !store.path.exists());
        store.append(store.pending(true, draft(), "apple").unwrap(), 7)?;
        let store = Store::new(&root);
        let first = store.page(7, "project_x", None)?.rows.remove(0);
        assert_eq!(first.raw, draft().raw);
        assert_eq!(store.page(7, "100%", None)?.rows.len(), 1);
        assert!(store.page(7, "project%x", None)?.rows.is_empty());
        let raw = "保留原文".to_string();
        store.append(
            store
                .pending(
                    true,
                    Draft {
                        text: raw.clone(),
                        raw: raw.clone(),
                        fallback: Some("error".into()),
                    },
                    "qwen",
                )
                .unwrap(),
            7,
        )?;
        let latest = store.page(7, "", None)?.rows.remove(0);
        assert!(latest.fallback && latest.raw == raw && latest.text == raw);
        assert_eq!(store.page(7, "", Some(latest.id))?.rows[0].id, first.id);
        let db = store.open()?;
        db.execute(
            "UPDATE dictations SET created=unixepoch()-604800 WHERE id=?1",
            [first.id],
        )?;
        assert_eq!(store.expire(0)?, 0);
        assert_eq!(store.expire(7)?, 1);
        assert_eq!(store.page(7, "", None)?.rows.len(), 1);
        store.remove(Some(latest.id))?;
        assert!(store.page(7, "", None)?.rows.is_empty());
        db.execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<41)
          INSERT INTO dictations(text,engine,fallback) SELECT 'hello','qwen',0 FROM n;",
        )?;
        let page = store.page(7, "", None)?;
        assert!(page.more && page.rows.len() == PAGE_SIZE);
        assert_eq!(
            store
                .page(7, "", Some(page.rows.last().unwrap().id))?
                .rows
                .len(),
            1
        );
        let pending = store.pending(true, draft(), "qwen").unwrap();
        store.remove(None)?;
        store.append(pending, 7)?;
        assert!(store.page(7, "", None)?.rows.is_empty());
        drop(db);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
