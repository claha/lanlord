use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;
use rusqlite::OptionalExtension;
use thiserror::Error;

use crate::model;

const MIGRATIONS: &[(&str, &str)] = &[
    ("0001", include_str!("../migrations/0001_init.sql")),
    ("0002", include_str!("../migrations/0002_history.sql")),
];

/// One Device's ARP reply, ready to persist alongside its Scan: which Device
/// answered and how quickly the reply came back.
pub struct Observed<'a> {
    pub mac: &'a model::Mac,
    pub rtt_us: Option<u32>,
}

/// An open SQLite database, with migrations applied and WAL mode on.
///
/// All access goes through a single connection guarded by a mutex; SQLite is
/// fast enough for this single-writer service that a pool is unnecessary.
pub struct Db {
    conn: Mutex<Connection>,
}

#[derive(Debug, Error)]
pub enum DbError {
    #[error("failed to open database at {0}: {1}")]
    Open(String, #[source] rusqlite::Error),
    #[error("failed to run database migrations: {0}")]
    Migration(#[source] rusqlite::Error),
    #[error("failed to read the inventory: {0}")]
    Query(#[source] rusqlite::Error),
    #[error("failed to write to the inventory: {0}")]
    Write(#[source] rusqlite::Error),
}

impl Db {
    /// Open (creating when absent) the database at `path`, apply every
    /// embedded migration, and switch the database to WAL mode.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DbError> {
        let path = path.as_ref();
        let mut conn =
            Connection::open(path).map_err(|error| DbError::Open(path_display(path), error))?;
        Self::migrate(&mut conn)?;
        conn.execute_batch("PRAGMA journal_mode = WAL")
            .map_err(DbError::Migration)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Run every embedded migration in order, inside one transaction.
    fn migrate(conn: &mut Connection) -> Result<(), DbError> {
        let tx = conn.transaction().map_err(DbError::Migration)?;
        for (_name, sql) in MIGRATIONS {
            tx.execute_batch(sql).map_err(DbError::Migration)?;
        }
        tx.commit().map_err(DbError::Migration)
    }

    /// Return every known Device, most recently seen first.
    pub fn list_devices(&self) -> Result<Vec<model::Device>, DbError> {
        let conn = self
            .conn
            .lock()
            .expect("database connection mutex is not poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT mac, ip, hostname, first_seen, last_seen FROM devices ORDER BY last_seen DESC",
            )
            .map_err(DbError::Query)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(model::Device {
                    mac: row.get::<_, String>(0)?.into(),
                    ip: row.get(1)?,
                    hostname: row.get(2)?,
                    first_seen: row.get::<_, i64>(3)? as u64,
                    last_seen: row.get::<_, i64>(4)? as u64,
                    present: false, // derived at render time from the last scan start
                })
            })
            .map_err(DbError::Query)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::Query)
    }

    /// Upsert a Device observed in a Scan: insert a new Device with First seen
    /// and Last seen set to `now`; on an existing MAC, refresh the IP, the
    /// hostname and Last seen but never touch First seen. A `None` hostname
    /// (failed reverse lookup) stores nothing and leaves the other fields as
    /// they were.
    pub fn upsert_device(
        &self,
        mac: &model::Mac,
        ip: &str,
        hostname: Option<&str>,
        now: u64,
    ) -> Result<(), DbError> {
        let conn = self
            .conn
            .lock()
            .expect("database connection mutex is not poisoned");
        // A failed reverse lookup (NULL hostname) must not wipe a previously
        // resolved name; only store a hostname when the new observation
        // actually resolved one.
        conn.execute(
            "INSERT INTO devices (mac, ip, hostname, first_seen, last_seen)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(mac) DO UPDATE SET
                 ip = excluded.ip,
                 hostname = CASE WHEN excluded.hostname IS NOT NULL
                             THEN excluded.hostname
                             ELSE devices.hostname END,
                 last_seen = excluded.last_seen",
            (mac.as_ref(), ip, hostname, now),
        )
        .map_err(DbError::Write)?;
        Ok(())
    }

    /// Record one completed Scan: its start time, how long it took, and which
    /// Devices answered. History older than [`model::HISTORY_RETENTION_SECONDS`]
    /// is pruned in the same transaction, so the history tables stay bounded
    /// without a separate maintenance job.
    pub fn record_scan(
        &self,
        started_at: u64,
        duration_ms: u64,
        responses: &[Observed<'_>],
    ) -> Result<(), DbError> {
        let mut conn = self
            .conn
            .lock()
            .expect("database connection mutex is not poisoned");
        let tx = conn.transaction().map_err(DbError::Write)?;
        tx.execute(
            "INSERT OR REPLACE INTO scans (started_at, duration_ms) VALUES (?1, ?2)",
            (started_at as i64, duration_ms as i64),
        )
        .map_err(DbError::Write)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO responses (mac, seen_at, rtt_us) VALUES (?1, ?2, ?3)",
                )
                .map_err(DbError::Write)?;
            for response in responses {
                stmt.execute((
                    response.mac.as_ref(),
                    started_at as i64,
                    response.rtt_us.map(|rtt_us| rtt_us as i64),
                ))
                .map_err(DbError::Write)?;
            }
        }
        let cutoff = started_at.saturating_sub(model::HISTORY_RETENTION_SECONDS) as i64;
        tx.execute("DELETE FROM responses WHERE seen_at < ?1", [cutoff])
            .map_err(DbError::Write)?;
        tx.execute("DELETE FROM scans WHERE started_at < ?1", [cutoff])
            .map_err(DbError::Write)?;
        tx.commit().map_err(DbError::Write)
    }

    /// Every Scan start time at or after `since`, oldest first. The denominator
    /// for a Device's presence: a Scan that ran and drew no reply is absence.
    pub fn scan_starts(&self, since: u64) -> Result<Vec<u64>, DbError> {
        let conn = self
            .conn
            .lock()
            .expect("database connection mutex is not poisoned");
        let mut stmt = conn
            .prepare("SELECT started_at FROM scans WHERE started_at >= ?1 ORDER BY started_at")
            .map_err(DbError::Query)?;
        let rows = stmt
            .query_map([since as i64], |row| row.get::<_, i64>(0))
            .map_err(DbError::Query)?;
        rows.map(|row| row.map(|started_at| started_at as u64))
            .collect::<Result<Vec<_>, _>>()
            .map_err(DbError::Query)
    }

    /// The responses recorded for `mac` at or after `since`, oldest first.
    pub fn responses_for(
        &self,
        mac: &model::Mac,
        since: u64,
    ) -> Result<Vec<model::Response>, DbError> {
        let conn = self
            .conn
            .lock()
            .expect("database connection mutex is not poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT seen_at, rtt_us FROM responses
                 WHERE mac = ?1 AND seen_at >= ?2 ORDER BY seen_at",
            )
            .map_err(DbError::Query)?;
        let rows = stmt
            .query_map((mac.as_ref(), since as i64), |row| {
                Ok(model::Response {
                    seen_at: row.get::<_, i64>(0)? as u64,
                    rtt_us: row.get::<_, Option<i64>>(1)?.map(|rtt_us| rtt_us as u32),
                })
            })
            .map_err(DbError::Query)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DbError::Query)
    }

    /// Record the start time of the most recent Scan in the `meta` table.
    pub fn set_last_scan_start(&self, now: u64) -> Result<(), DbError> {
        let conn = self
            .conn
            .lock()
            .expect("database connection mutex is not poisoned");
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('last_scan_start', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [now.to_string()],
        )
        .map_err(DbError::Write)?;
        Ok(())
    }

    /// Return the start time of the most recent Scan, if any scan has run.
    pub fn last_scan_start(&self) -> Result<Option<u64>, DbError> {
        let conn = self
            .conn
            .lock()
            .expect("database connection mutex is not poisoned");
        let value: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'last_scan_start'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(DbError::Query)?;
        Ok(value.map(|text| {
            text.parse::<u64>()
                .expect("meta value is a valid epoch seconds")
        }))
    }

    /// Record the outcome of the most recent Scan ("success" or "failure") in
    /// the `meta` table, alongside `last_scan_start`. A failed Scan does not
    /// update `last_scan_start`, but it does record that the last attempt
    /// failed, so the UI can tell a healthy quiet segment from a broken scan.
    pub fn set_last_scan_outcome(&self, outcome: &str) -> Result<(), DbError> {
        let conn = self
            .conn
            .lock()
            .expect("database connection mutex is not poisoned");
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('last_scan_outcome', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [outcome],
        )
        .map_err(DbError::Write)?;
        Ok(())
    }

    /// Return the outcome of the most recent Scan, if any scan has run.
    pub fn last_scan_outcome(&self) -> Result<Option<String>, DbError> {
        let conn = self
            .conn
            .lock()
            .expect("database connection mutex is not poisoned");
        let value: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'last_scan_outcome'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(DbError::Query)?;
        Ok(value)
    }
}

fn path_display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_test_db(name: &str) -> Db {
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&path); // ignore missing
        Db::open(&path).expect("test database opens")
    }

    #[test]
    fn upsert_device_inserts_new_device_with_first_and_last_seen() {
        let db = open_test_db("lanlord.test.db.upsert-insert.sqlite");
        let now = model::now_epoch_seconds();
        db.upsert_device(&model::Mac::new("aa:bb:cc:dd:ee:ff"), "10.0.0.1", None, now)
            .expect("insert succeeds");
        let devices = db.list_devices().expect("list succeeds");
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].mac, model::Mac::new("aa:bb:cc:dd:ee:ff"));
        assert_eq!(devices[0].ip, "10.0.0.1");
        assert_eq!(devices[0].hostname, None);
        assert_eq!(devices[0].first_seen, now);
        assert_eq!(devices[0].last_seen, now);
    }

    #[test]
    fn upsert_device_stores_hostname_on_insert() {
        let db = open_test_db("lanlord.test.db.hostname-insert.sqlite");
        let now = model::now_epoch_seconds();
        db.upsert_device(
            &model::Mac::new("aa:bb:cc:dd:ee:ff"),
            "10.0.0.1",
            Some("gateway.home.arpa"),
            now,
        )
        .expect("insert succeeds");
        let devices = db.list_devices().expect("list succeeds");
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].mac, model::Mac::new("aa:bb:cc:dd:ee:ff"));
        assert_eq!(devices[0].ip, "10.0.0.1");
        assert_eq!(
            devices[0].hostname.as_deref(),
            Some("gateway.home.arpa"),
            "resolved hostname is stored"
        );
    }

    #[test]
    fn upsert_device_repeat_updates_ip_and_last_seen_keeps_first_seen() {
        let db = open_test_db("lanlord.test.db.upsert-repeat.sqlite");
        let now = model::now_epoch_seconds();
        db.upsert_device(&model::Mac::new("aa:bb:cc:dd:ee:ff"), "10.0.0.1", None, now)
            .expect("first insert succeeds");
        let later = now + 10;
        db.upsert_device(
            &model::Mac::new("aa:bb:cc:dd:ee:ff"),
            "10.0.0.2",
            None,
            later,
        )
        .expect("repeat upsert succeeds");
        let devices = db.list_devices().expect("list succeeds");
        assert_eq!(devices.len(), 1, "no duplicate device is created");
        assert_eq!(devices[0].mac, model::Mac::new("aa:bb:cc:dd:ee:ff"));
        assert_eq!(devices[0].ip, "10.0.0.2", "most recent IP wins");
        assert_eq!(
            devices[0].first_seen, now,
            "first seen is never overwritten"
        );
        assert_eq!(devices[0].last_seen, later, "last seen is refreshed");
    }

    #[test]
    fn upsert_device_refreshes_hostname_when_it_changes() {
        let db = open_test_db("lanlord.test.db.hostname-refresh.sqlite");
        let now = model::now_epoch_seconds();
        db.upsert_device(
            &model::Mac::new("aa:bb:cc:dd:ee:ff"),
            "10.0.0.1",
            Some("old.home.arpa"),
            now,
        )
        .expect("first upsert succeeds");
        let first_seen = db.list_devices().expect("list succeeds")[0].first_seen;
        let later = now + 10;
        db.upsert_device(
            &model::Mac::new("aa:bb:cc:dd:ee:ff"),
            "10.0.0.2",
            Some("new.home.arpa"),
            later,
        )
        .expect("repeat upsert succeeds");
        let devices = db.list_devices().expect("list succeeds");
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].ip, "10.0.0.2", "most recent IP wins");
        assert_eq!(
            devices[0].hostname.as_deref(),
            Some("new.home.arpa"),
            "hostname is refreshed"
        );
        assert_eq!(
            devices[0].first_seen, first_seen,
            "first seen is never overwritten"
        );
    }

    #[test]
    fn upsert_device_without_hostname_keeps_existing_hostname() {
        let db = open_test_db("lanlord.test.db.hostname-none.sqlite");
        let now = model::now_epoch_seconds();
        db.upsert_device(
            &model::Mac::new("aa:bb:cc:dd:ee:ff"),
            "10.0.0.1",
            Some("gateway.home.arpa"),
            now,
        )
        .expect("first upsert succeeds");
        let later = now + 10;
        db.upsert_device(
            &model::Mac::new("aa:bb:cc:dd:ee:ff"),
            "10.0.0.2",
            None,
            later,
        )
        .expect("repeat upsert without hostname succeeds");
        let devices = db.list_devices().expect("list succeeds");
        assert_eq!(devices.len(), 1);
        assert_eq!(
            devices[0].hostname.as_deref(),
            Some("gateway.home.arpa"),
            "existing hostname is preserved when the lookup fails"
        );
        assert_eq!(devices[0].ip, "10.0.0.2", "ip is still refreshed");
        assert_eq!(devices[0].last_seen, later, "last seen is still refreshed");
    }

    #[test]
    fn record_scan_keeps_responses_and_prunes_only_history_past_retention() {
        let db = open_test_db("lanlord.test.db.record-scan.sqlite");
        let mac = model::Mac::new("aa:bb:cc:dd:ee:ff");
        let now = 1_700_000_000;
        db.record_scan(
            now,
            120,
            &[Observed {
                mac: &mac,
                rtt_us: Some(420),
            }],
        )
        .expect("scan is recorded");

        assert_eq!(
            db.scan_starts(now).expect("scan starts read"),
            vec![now],
            "the scan timeline records when the scan ran"
        );
        let responses = db.responses_for(&mac, now).expect("responses read");
        assert_eq!(responses.len(), 1, "one reply is recorded");
        assert_eq!(responses[0].seen_at, now);
        assert_eq!(
            responses[0].rtt_us,
            Some(420),
            "the measured round trip is kept"
        );

        // A scan far enough in the future prunes both tables in one go.
        let later = now + model::HISTORY_RETENTION_SECONDS + 1;
        db.record_scan(later, 90, &[])
            .expect("later scan is recorded");
        assert_eq!(
            db.scan_starts(0).expect("scan starts read"),
            vec![later],
            "scans older than the retention window are pruned"
        );
        assert!(
            db.responses_for(&mac, 0)
                .expect("responses read")
                .is_empty(),
            "responses older than the retention window are pruned"
        );
    }

    #[test]
    fn record_scan_keeps_a_reply_that_measured_no_round_trip() {
        let db = open_test_db("lanlord.test.db.record-scan-no-rtt.sqlite");
        let mac = model::Mac::new("aa:bb:cc:dd:ee:ff");
        let now = 1_700_000_000;
        db.record_scan(
            now,
            80,
            &[Observed {
                mac: &mac,
                rtt_us: None,
            }],
        )
        .expect("scan is recorded");
        let responses = db.responses_for(&mac, now).expect("responses read");
        assert_eq!(responses[0].rtt_us, None, "an unmeasured reply stays NULL");
    }

    #[test]
    fn last_scan_start_is_none_before_any_scan() {
        let db = open_test_db("lanlord.test.db.meta-none.sqlite");
        assert_eq!(
            db.last_scan_start().expect("read succeeds"),
            None,
            "no scan start time is recorded before the first scan"
        );
    }

    #[test]
    fn last_scan_start_is_written_and_read_back() {
        let db = open_test_db("lanlord.test.db.meta-write.sqlite");
        db.set_last_scan_start(1_700_000_000)
            .expect("write succeeds");
        assert_eq!(
            db.last_scan_start().expect("read succeeds"),
            Some(1_700_000_000),
            "read back matches what was written"
        );

        db.set_last_scan_start(1_700_000_100)
            .expect("second write succeeds");
        assert_eq!(
            db.last_scan_start().expect("read succeeds"),
            Some(1_700_000_100),
            "second write overwrites the first"
        );
    }

    #[test]
    fn last_scan_outcome_is_written_and_read_back() {
        let db = open_test_db("lanlord.test.db.meta-outcome.sqlite");
        assert_eq!(
            db.last_scan_outcome().expect("read succeeds"),
            None,
            "no scan outcome is recorded before the first scan"
        );

        db.set_last_scan_outcome("success").expect("write succeeds");
        assert_eq!(
            db.last_scan_outcome().expect("read succeeds"),
            Some("success".to_string()),
            "success outcome reads back"
        );

        db.set_last_scan_outcome("failure")
            .expect("second write succeeds");
        assert_eq!(
            db.last_scan_outcome().expect("read succeeds"),
            Some("failure".to_string()),
            "failure outcome overwrites success"
        );
    }
}
