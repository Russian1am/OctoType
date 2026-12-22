//! Reclaim expired raw events between foreground jobs. The final sweep still
//! uses the exact shutdown cutoff, including sessions that aged during play.
use super::*;
use std::time::Duration;

const CHUNK: usize = 4096;

pub(super) fn next_job(
    queue: &mpsc::Receiver<Job>,
    db: &mut Connection,
    days: u32,
    start: &mut Option<i64>,
) -> Option<Job> {
    while let Some(first) = *start {
        // Leave startup alone. After the first idle period, give queued work
        // priority between chunks without waking a sleeping thread forever.
        let delay = if first == i64::MIN { 500 } else { 2 };
        match queue.recv_timeout(Duration::from_millis(delay)) {
            Ok(job) => return Some(job),
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // A competing writer or interrupted cleanup must not prevent
                // autosaves. The mandatory sweep at close reports any failure.
                *start = step(db, days, first).unwrap_or_else(|e| {
                    if !is_locked(&e) {
                        eprintln!("Deferring raw event cleanup until close: {e}");
                    }
                    None
                });
            }
        }
    }
    queue.recv().ok()
}

fn step(db: &mut Connection, days: u32, first: i64) -> Result<Option<i64>> {
    // Pin a WAL read snapshot before trying to upgrade it. A busy upgrade
    // fails immediately, without spending the autosave busy timeout here.
    let tx = db.transaction()?;
    let oldest: Option<i64> = tx.query_row(
        "SELECT min(session) FROM keystroke_events WHERE session>=?",
        [first],
        |r| r.get(0),
    )?;
    let Some(oldest) = oldest else {
        return Ok(None);
    };
    // Drive the join by increasing session id. Bound *events*, including the
    // case of a single very long session. RETURNING order is unspecified.
    let mut last = oldest;
    let mut count = 0;
    {
        let mut stmt = tx.prepare_cached(
            "DELETE FROM keystroke_events WHERE rowid IN (
             SELECT e.rowid FROM sessions s CROSS JOIN keystroke_events e ON e.session=s.id
             WHERE s.id>=? AND s.started < unixepoch()-?*86400
             ORDER BY s.id LIMIT ?
             ) RETURNING session",
        )?;
        let mut rows = stmt.query(params![oldest, days, CHUNK])?;
        while let Some(row) = rows.next()? {
            last = last.max(row.get(0)?);
            count += 1;
        }
    }
    tx.commit()?;
    Ok((count == CHUNK).then_some(last))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queued_work_and_shutdown_take_priority_over_another_chunk() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("schema.sql")).unwrap();
        db.execute_batch(
            "INSERT INTO sessions(id,mode,started) VALUES(1,14,1);
                          INSERT INTO keystroke_events(session) VALUES(1);",
        )
        .unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        let mut cursor = Some(1);
        tx.send(Job::Barrier(mpsc::channel().0)).unwrap();
        assert!(matches!(
            next_job(&rx, &mut db, 30, &mut cursor),
            Some(Job::Barrier(_))
        ));
        drop(tx);
        assert!(next_job(&rx, &mut db, 30, &mut cursor).is_none());
        assert_eq!(cursor, Some(1));
        assert_eq!(prune(&db, 30).unwrap(), 1);
    }

    #[test]
    fn bounded_sweep_preserves_recent_sessions_and_resumes_after_interruption() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("schema.sql")).unwrap();
        db.execute_batch(
            "INSERT INTO sessions(id,mode,started) VALUES
          (1,14,unixepoch()), (2,14,1), (3,15,NULL), (4,14,2);
          INSERT INTO keystroke_events(session) VALUES(1),(3),(4);
          WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<5000)
          INSERT INTO keystroke_events(session) SELECT 2 FROM n;",
        )
        .unwrap();
        assert_eq!(step(&mut db, 30, i64::MIN).unwrap(), Some(2));
        let remaining = |db: &Connection| {
            db.query_row("SELECT count(*) FROM keystroke_events", [], |r| {
                r.get::<_, usize>(0)
            })
            .unwrap()
        };
        assert_eq!(remaining(&db), 5003 - CHUNK);
        assert_eq!(step(&mut db, 30, i64::MIN).unwrap(), None);
        assert_eq!(remaining(&db), 2);
        db.execute_batch("UPDATE sessions SET started=1 WHERE id=1;")
            .unwrap();
        assert_eq!(prune(&db, 30).unwrap(), 1);
        assert_eq!(
            db.query_row("SELECT session FROM keystroke_events", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            3
        );
    }
}
