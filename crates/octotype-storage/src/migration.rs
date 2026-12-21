use super::*;
const MIGRATIONS: [&str; 4] = [
    include_str!("schema.sql"),
    include_str!("resume.sql"),
    include_str!("runs.sql"),
    include_str!("diagnostics.sql"),
];

fn save(db: &Connection, path: &Path) -> Result<()> {
    let parent = path.parent().ok_or(rusqlite::Error::InvalidQuery)?;
    let file = tempfile::Builder::new()
        .prefix("before-update-")
        .suffix(".db")
        .tempfile_in(parent)
        .map_err(|_| rusqlite::Error::InvalidPath(parent.into()))?;
    backup(db, file.path())?;
    let check =
        Connection::open_with_flags(file.path(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if check.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? != "ok" {
        return Err(rusqlite::Error::InvalidQuery);
    }
    drop(check);
    file.as_file()
        .sync_all()
        .map_err(|_| rusqlite::Error::InvalidPath(file.path().into()))?;
    file.keep()
        .map_err(|_| rusqlite::Error::InvalidPath(parent.into()))?;
    Ok(())
}

/// VACUUM INTO includes committed changes still in the WAL.
pub fn snapshot(path: &Path) -> Result<()> {
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    save(&db, path)
}

pub(super) fn migrate(db: &mut Connection, path: &Path) -> Result<()> {
    let version = db.pragma_query_value(None, "user_version", |r| r.get::<_, usize>(0))?;
    if version == MIGRATIONS.len() {
        return Ok(());
    }
    if version > MIGRATIONS.len() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    if version > 0
        || db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [], |r| {
            r.get::<_, bool>(0)
        })?
    {
        save(db, path)?;
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // A concurrent export may have completed migration while we made the snapshot.
    let current = tx.pragma_query_value(None, "user_version", |r| r.get::<_, usize>(0))?;
    if current < version || current > MIGRATIONS.len() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        tx.execute_batch(sql)?;
        if tx.pragma_query_value(None, "user_version", |r| r.get::<_, usize>(0))? != i + 1 {
            return Err(rusqlite::Error::InvalidQuery);
        }
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn old(path: &Path) -> Connection {
        let db = Connection::open(path).unwrap();
        db.execute_batch("PRAGMA journal_mode=WAL;PRAGMA wal_autocheckpoint=0;")
            .unwrap();
        db.execute_batch(MIGRATIONS[0]).unwrap();
        db.execute_batch("INSERT INTO settings VALUES(1,'theme','purple');INSERT INTO sessions(id,mode,gross,accuracy) VALUES(1,0,73.2,0.98);").unwrap();
        db
    }
    fn verify(db: &Connection, version: usize) {
        assert_eq!(
            db.pragma_query_value(None, "user_version", |r| r.get::<_, usize>(0))
                .unwrap(),
            version
        );
        assert_eq!(
            db.query_row("SELECT value FROM settings WHERE key='theme'", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "purple"
        );
        assert_eq!(
            db.query_row("SELECT gross,accuracy FROM sessions", [], |r| Ok((
                r.get::<_, f64>(0)?,
                r.get::<_, f64>(1)?
            )))
            .unwrap(),
            (73.2, 0.98)
        );
    }
    fn snapshots(dir: &Path) -> Vec<std::path::PathBuf> {
        std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("before-update-")
            })
            .collect()
    }
    #[test]
    fn wal_snapshot_migrate_reopen_and_restore() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("octotype.db");
        let active = old(&path);
        assert!(tmp.path().join("octotype.db-wal").exists());
        snapshot(&path).unwrap();
        let copy = snapshots(tmp.path()).pop().unwrap();
        let restored = tmp.path().join("recovered.db");
        copy_legacy(&copy, &restored).unwrap();
        verify(&Connection::open(&restored).unwrap(), 1);
        drop(active);
        for _ in 0..2 {
            verify(&open(&path, false).unwrap(), 4)
        }
        assert_eq!(snapshots(tmp.path()).len(), 2);
        verify(&open(&restored, false).unwrap(), 4);
    }
    #[test]
    fn failed_ddl_rolls_back_every_step_and_can_retry() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("octotype.db");
        let db = old(&path);
        db.execute_batch("CREATE TABLE exam_history(bad INTEGER);")
            .unwrap();
        assert!(open(&path, false).is_err());
        verify(&db, 1);
        assert!(db.prepare("SELECT * FROM resume").is_err());
        db.execute_batch("DROP TABLE exam_history;").unwrap();
        verify(&open(&path, false).unwrap(), 4);
    }
    #[test]
    fn refuses_future_schema_and_missing_backup_source() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("octotype.db");
        assert!(snapshot(&path).is_err());
        let db = old(&path);
        db.pragma_update(None, "user_version", 99).unwrap();
        assert!(open(&path, false).is_err());
        verify(&db, 99);
    }
}
