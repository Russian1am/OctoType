use octotype_core::{
    Mode,
    typing::{Key, Session},
};
use octotype_storage::{Batch, Worker, is_locked, open, reserve, resume, runs};
use rusqlite::Connection;
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

fn with_connections(test: impl FnOnce(Connection, Connection)) {
    let path = std::env::temp_dir().join(format!(
        "octotype-lock-{}-{}.db",
        std::process::id(),
        std::thread::current().name().unwrap()
    ));
    let db = open(&path, false).unwrap();
    let other = open(&path, false).unwrap();
    test(db, other);
    std::fs::remove_file(path).unwrap();
}

fn wait_for_lock(worker: &Worker) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !worker.waiting_for_lock() {
        assert!(
            !worker.failed() && Instant::now() < deadline,
            "writer did not retry"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn reservation_waits_before_reading_counter() {
    with_connections(|mut db, other| {
        other
            .execute_batch("BEGIN IMMEDIATE; INSERT INTO settings VALUES(1,'test','9');")
            .unwrap();
        let writer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            other.execute_batch("COMMIT").unwrap();
        });
        assert_eq!(reserve(&mut db, 1, "test").unwrap(), 9);
        writer.join().unwrap();
        assert_eq!(reserve(&mut db, 1, "test").unwrap(), 10);
    });
}

#[test]
fn long_lock_keeps_autosave_and_finish_ordered_exactly_once() {
    with_connections(|db, other| {
        db.busy_timeout(Duration::from_millis(10)).unwrap();
        other.execute_batch("BEGIN IMMEDIATE;").unwrap();
        let w = Worker::start(db, 30);
        let mut s = Session::new("ab", false, Default::default());
        let (tx, rx) = mpsc::channel();
        for (i, ch) in "ab".chars().enumerate() {
            s.input(
                Key {
                    physical: i as u32,
                    ch: Some(ch),
                    us: i as u64 * 200000,
                    ..Default::default()
                },
                1,
            );
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64;
            let mut batch = Batch::take(&mut s, Mode::Adaptive, now, i == 1);
            batch.committed = Some(tx.clone());
            w.send(Box::new(batch)).unwrap();
        }
        wait_for_lock(&w);
        assert!(rx.try_recv().is_err());
        assert!(runs(&other, i64::MAX).unwrap().is_empty());
        other.execute_batch("COMMIT").unwrap();
        for _ in 0..2 {
            rx.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        assert_eq!(w.sender().reserve(0, "test").unwrap(), 0);
        assert_eq!(w.sender().reserve(0, "test").unwrap(), 1);
        assert!(!w.waiting_for_lock());
        w.close().unwrap();
        assert_eq!(runs(&other, i64::MAX).unwrap().len(), 1);
        assert!(resume(&other, 0, Mode::Adaptive).unwrap().is_none());
        for (sql, expected) in [
            ("SELECT count(*) FROM sessions", 1),
            ("SELECT count(*) FROM keystroke_events", 2),
            ("SELECT sum(blocks) FROM daily_statistics", 1),
        ] {
            assert_eq!(
                other.query_row(sql, [], |r| r.get::<_, usize>(0)).unwrap(),
                expected
            );
        }
    });
}

#[test]
fn permanent_lock_reports_failure_on_shutdown() {
    with_connections(|db, other| {
        db.busy_timeout(Duration::from_millis(10)).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let w = Worker::start(db, 30);
        let mut s = Session::new("ab", false, Default::default());
        w.send(Box::new(Batch::take(&mut s, Mode::Adaptive, 1, false)))
            .unwrap();
        wait_for_lock(&w);
        assert!(is_locked(&w.close().unwrap_err()));
        assert!(!is_locked(&rusqlite::Error::InvalidQuery));
        other.execute_batch("ROLLBACK").unwrap();
    });
}

#[test]
fn idle_cleanup_does_not_wait_for_a_competing_writer() {
    with_connections(|db, other| {
        db.execute_batch(
            "INSERT INTO sessions(id,mode,started) VALUES(1,14,1), (2,14,unixepoch());
             INSERT INTO keystroke_events(session) VALUES(1),(2);",
        )
        .unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let worker = Worker::start(db, 30);
        // Keep the lock across the initial 500 ms idle window. A cleanup
        // blocked for SQLite's 3 s busy timeout would stall the barrier.
        thread::sleep(Duration::from_millis(850));
        worker
            .barrier()
            .recv_timeout(Duration::from_secs(1))
            .unwrap();
        assert!(!worker.waiting_for_lock());
        other.execute_batch("ROLLBACK").unwrap();
        worker.close().unwrap();
        let sessions: String = other
            .query_row(
                "SELECT group_concat(session) FROM keystroke_events",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(sessions, "2");
    });
}
