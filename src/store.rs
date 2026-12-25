use crate::changes::{Config, Snapshot};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, TransactionBehavior, params};
use std::{path::Path, time::Duration};

pub struct Store(Connection);

#[derive(Clone, Debug)]
pub struct Record {
    pub id: i64,
    pub at: i64,
    pub action: String,
    pub restoring: bool,
    pub before: Snapshot,
    pub after: Option<Config>,
    pub status: String,
    pub message: String,
    pub batch: Option<i64>,
}

impl Record {
    /// An absent marker can only undo a verified creation on this machine.
    /// For transfer, save the actual registered definition instead.
    pub fn export_snapshot(&self) -> Result<Snapshot> {
        if self.before.config != Config::Absent {
            return Ok(self.before.clone());
        }
        ensure!(
            self.status == "applied" && self.action == "register",
            "No registered configuration to export"
        );
        let config = self.after.clone().context("Missing task read-back")?;
        ensure!(
            matches!(config, Config::Task { .. }),
            "Missing task definition"
        );
        Ok(Snapshot {
            target: self.before.target.clone(),
            config,
        })
    }
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        Self::init(Connection::open(dir.join("history.sqlite3"))?)
    }

    pub fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(3))?;
        db.execute_batch(
            "PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS history(
              id INTEGER PRIMARY KEY, at INTEGER NOT NULL DEFAULT (unixepoch()),
              action TEXT NOT NULL, restoring INTEGER NOT NULL DEFAULT 0,
              snapshot TEXT NOT NULL, result TEXT, status TEXT NOT NULL,
              message TEXT NOT NULL DEFAULT '', batch INTEGER
            );",
        )?;
        if !db.column_exists(None, "history", "batch")? {
            db.execute("ALTER TABLE history ADD COLUMN batch INTEGER", [])?;
        }
        Ok(Self(db))
    }

    pub(crate) fn begin(
        &mut self,
        old: &Snapshot,
        action: &str,
        restoring: bool,
        batch: Option<i64>,
    ) -> Result<i64> {
        // Allocate the first row and its batch ID in one SQL statement.
        // Never hold a SQLite writer lock while waiting for Windows.
        self.0
            .execute(
                "INSERT INTO history (snapshot,action,restoring,status,batch)
                 VALUES(?1,?2,?3,'pending',coalesce(?4,(SELECT coalesce(max(id),0)+1 FROM history)))",
                params![serde_json::to_string(old)?, action, restoring, batch],
            )
            .context("Backup failed, operation cancelled")?;
        Ok(self.0.last_insert_rowid())
    }

    pub(crate) fn finish(
        &mut self,
        id: i64,
        after: Option<&Config>,
        error: Option<&str>,
    ) -> Result<()> {
        let status = if error.is_some() { "failed" } else { "applied" };
        let result = after.map(serde_json::to_string).transpose()?;
        let n = self.0.execute(
            "UPDATE history SET status=?1, result=?2, message=?3 WHERE id=?4 AND status='pending'",
            params![status, result, error.unwrap_or(""), id],
        ).context("Failed to record operation result. Check Windows before retrying.")?;
        ensure!(n == 1, "Missing pending history entry");
        Ok(())
    }

    pub fn save(&mut self, items: &[Snapshot], imported: bool) -> Result<()> {
        ensure!(!items.is_empty(), "No snapshots");
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // The first row ID identifies a batch, even across simultaneous
        // connections or multiple snapshots in the same second.
        let batch: i64 = tx.query_row("SELECT coalesce(max(id),0) + 1 FROM history", [], |r| {
            r.get(0)
        })?;
        let action = if imported { "import" } else { "manual" };
        {
            let mut insert = tx.prepare(
                "INSERT INTO history(snapshot,action,status,batch) VALUES(?1,?2,'saved',?3)",
            )?;
            for item in items {
                item.check()?;
                insert.execute(params![serde_json::to_string(item)?, action, batch])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn recent(&self, limit: u32) -> Result<Vec<Record>> {
        self.read(0, i64::MAX, limit)
    }

    /// Fetch a page by ID, extending the last batch to keep it intact.
    /// Older entries remain accessible without keeping every XML in memory.
    pub fn page(&self, before: Option<i64>, size: u32) -> Result<(Vec<Record>, bool)> {
        ensure!(size > 0, "Page size must be positive");
        let read = self.0.unchecked_transaction()?;
        let end = before.unwrap_or(i64::MAX);
        let start: Option<i64> = self.0.query_row(
            "SELECT min(first_id) FROM (SELECT coalesce(batch,id) first_id
                FROM history WHERE id < ?1 ORDER BY id DESC LIMIT ?2)",
            params![end, size],
            |r| r.get(0),
        )?;
        let Some(mut start) = start else {
            return Ok((vec![], false));
        };
        // Two application windows can interleave their writes. Extend the
        // lower boundary again if this page also touches an earlier batch.
        let mut upper = end;
        loop {
            let earlier: Option<i64> = read.query_row(
                "SELECT min(batch) FROM history WHERE id>=?1 AND id<?2 AND batch<?1",
                params![start, upper],
                |r| r.get(0),
            )?;
            let Some(earlier) = earlier else { break };
            upper = start;
            start = earlier;
        }
        let more: bool = self.0.query_row(
            "SELECT exists(SELECT 1 FROM history WHERE id < ?1)",
            [start],
            |r| r.get(0),
        )?;
        let rows = self.read(start, end, u32::MAX)?;
        read.commit()?;
        Ok((rows, more))
    }

    fn read(&self, start: i64, end: i64, limit: u32) -> Result<Vec<Record>> {
        let mut stmt = self.0.prepare(
            "SELECT id,at,action,restoring,snapshot,result,status,message,batch
             FROM history WHERE id>=?1 AND id<?2 ORDER BY id DESC LIMIT ?3",
        )?;
        let mut cursor = stmt.query(params![start, end, limit])?;
        let mut rows = vec![];
        while let Some(row) = cursor.next()? {
            let before = serde_json::from_str(&row.get::<_, String>(4)?)?;
            let after = row
                .get::<_, Option<String>>(5)?
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?;
            rows.push(Record {
                id: row.get(0)?,
                at: row.get(1)?,
                action: row.get(2)?,
                restoring: row.get(3)?,
                before,
                after,
                status: row.get(6)?,
                message: row.get(7)?,
                batch: row.get(8)?,
            });
        }
        Ok(rows)
    }
}
