mod migration;
mod retention;
pub use migration::snapshot;
mod rhythm;
pub use rhythm::{CalibrationWrite, coach, draft};
mod diagnostics;
pub use diagnostics::{Report, Sample, report};
mod runs;
use octotype_core::{
    Mode,
    learner::{Model, Skill},
    typing::{Event, Metrics, Progress, Session},
};
use octotype_core::{course::Progress as CourseProgress, streak::Streak};
pub use runs::{Details, Parameters, Run, Summary, run, runs, summaries};
use rusqlite::{Connection, ErrorCode, OptionalExtension, Result, TransactionBehavior, params};
use std::{
    path::Path,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender, TrySendError},
    },
    thread,
};
pub fn open(path: &Path, full: bool) -> Result<Connection> {
    let mut db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(3))?;
    db.execute_batch("PRAGMA journal_mode=WAL;PRAGMA foreign_keys=ON;PRAGMA cache_size=-2048;PRAGMA wal_autocheckpoint=500;")?;
    db.pragma_update(None, "synchronous", if full { "FULL" } else { "NORMAL" })?;
    migration::migrate(&mut db, path)?;
    Ok(db)
}
pub fn load(db: &Connection, p: u8) -> Result<Model> {
    let mut m = Model::default();
    let mut stmt = db.prepare(
        "SELECT gram,n,errors,mean,variance,last,fixes FROM skill_states WHERE profile=?",
    )?;
    for row in stmt.query_map([p], |r| {
        Ok((
            r.get(0)?,
            Skill {
                n: r.get(1)?,
                errors: r.get(2)?,
                mean: r.get(3)?,
                var: r.get(4)?,
                last: r.get(5)?,
                fixes: r.get(6)?,
            },
        ))
    })? {
        let (id, s) = row?;
        m.restore_skill(id, s);
    }
    Ok(m)
}
pub fn reserve(db: &mut Connection, p: u8, name: &str) -> Result<usize> {
    // A deferred read followed by a write can fail with BUSY_SNAPSHOT
    // immediately, even when busy_timeout is set. Lock before reading the ID.
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id = tx
        .query_row(
            "SELECT CAST(value AS INTEGER) FROM settings WHERE profile=? AND key=?",
            params![p, name],
            |r| r.get::<_, usize>(0),
        )
        .optional()?
        .unwrap_or(0);
    tx.execute(
        "INSERT OR REPLACE INTO settings VALUES(?,?,?)",
        params![p, name, id + 1],
    )?;
    tx.commit()?;
    Ok(id)
}
fn hash(s: &str) -> u64 {
    s.bytes()
        .fold(0u64, |a, x| a.wrapping_mul(131).wrapping_add(x as u64))
}
pub fn cached(db: &Connection, p: u8) -> Result<Option<String>> {
    let raw = db
        .query_row(
            "SELECT value FROM settings WHERE profile=? AND key='next1'",
            [p],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    Ok(raw.and_then(|x| {
        let (a, b) = x.split_once(' ')?;
        (b.len() < 4096 && !b.is_empty() && a.parse().ok() == Some(hash(b))).then(|| b.to_owned())
    }))
}
pub struct Resume {
    pub id: i64,
    pub started: i64,
    pub state: Progress,
}
pub fn resume(db: &Connection, p: u8, mode: Mode) -> Result<Option<Resume>> {
    let row = db
        .query_row(
            "SELECT s.id,s.started,r.state FROM resume r
         JOIN sessions s ON s.id=r.session
         WHERE r.slot=1 AND s.profile=? AND s.mode=? AND s.done=0 AND length(r.state)<1000000",
            params![p, mode as usize],
            |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, Vec<u8>>(2)?)),
        )
        .optional()?;
    Ok(row.and_then(|(id, started, bytes)| {
        let state: Progress = serde_json::from_slice(&bytes).ok()?;
        state.valid().then_some(Resume { id, started, state })
    }))
}
pub struct Batch {
    pub coach: Option<Box<octotype_core::rhythm::Coach>>,
    pub game_accuracy: Option<f64>,
    pub profile: u8,
    pub mode: Mode,
    pub started: i64,
    pub m: Metrics,
    pub events: Vec<Event>,
    pub keep_raw: bool,
    pub skills: Vec<(u32, Skill)>,
    pub finish: bool,
    pub done: bool,
    pub next: Option<String>,
    pub progress: Option<Progress>,
    pub details: Option<Details>,
    pub committed: Option<mpsc::Sender<()>>,
}
impl Batch {
    pub fn take(s: &mut Session, mode: Mode, started: i64, finish: bool) -> Self {
        // Match the last 200 ms burst, without retaining an oversized backlog.
        let capacity = s.events.len().clamp(32, 256);
        let events = std::mem::replace(&mut s.events, Vec::with_capacity(capacity));
        Self {
            coach: None,
            game_accuracy: None,
            profile: s.ru as u8 + 2 * (mode == Mode::Retrain) as u8,
            mode,
            started,
            m: s.m,
            events,
            keep_raw: true,
            skills: s.model.changes(),
            finish,
            done: s.complete() && mode != Mode::Practice,
            next: None,
            committed: None,
            details: (finish && s.complete() && mode != Mode::Practice)
                .then(|| Details::capture(s, mode != Mode::Free)),
            progress: (!finish
                && !matches!(mode, Mode::Free | Mode::Exam | Mode::Rhythm | Mode::Race))
            .then(|| s.checkpoint_with_speed(mode != Mode::Practice)),
        }
    }
}
pub fn write(db: &mut Connection, current: &mut Option<i64>, b: &Batch) -> Result<()> {
    write_prepared(db, current, b, &Prepared::new(b)?)
}

// Retain immutable encodings for the head of the queue only. Busy retries
// repeat the transaction, not the JSON encoding or diagnostic aggregation.
struct Prepared {
    progress: Option<Vec<u8>>,
    diagnostics: Option<std::collections::HashMap<u32, Sample>>,
    details: Option<[String; 3]>,
}
impl Prepared {
    fn new(b: &Batch) -> Result<Self> {
        Ok(Self {
            progress: b
                .progress
                .as_ref()
                .map(serde_json::to_vec)
                .transpose()
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?,
            diagnostics: diagnostics::aggregate(b),
            details: b.details.as_ref().map(Details::encode).transpose()?,
        })
    }
}
fn write_prepared(
    db: &mut Connection,
    current: &mut Option<i64>,
    b: &Batch,
    prepared: &Prepared,
) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let p = b.profile;
    let id = if let Some(i) = *current {
        i
    } else {
        tx.execute("INSERT OR IGNORE INTO profiles VALUES(?)", [p])?;
        tx.execute(
            "INSERT INTO sessions(profile,mode,started) VALUES(?,?,?)",
            params![p, b.mode as usize, b.started],
        )?;
        tx.last_insert_rowid()
    };
    let m = b.m;
    let bins = m.bins.map(u32::to_le_bytes);
    tx.prepare_cached(
        "UPDATE sessions SET us=?,gross=?,net=?,cpm=?,first_pass=?,accuracy=?,
         corrections=?,kspc=?,rhythm=?,fatigue=?,rollover=?,hold_us=?,done=?,chars=?,bins=?
         WHERE id=?",
    )?
    .execute(params![
        m.elapsed,
        m.gross(),
        m.net(),
        m.cpm(),
        m.first_pass(),
        b.game_accuracy.unwrap_or_else(|| m.accuracy()),
        m.corrections(),
        m.kspc(),
        m.consistency,
        m.fatigue,
        m.overlaps,
        m.hold as f64 / m.releases.max(1) as f64,
        b.done && b.finish,
        m.correct,
        bins.as_flattened(),
        id,
    ])?;
    if let Some(totals) = &prepared.diagnostics {
        diagnostics::save(&tx, b, totals)?;
    }
    if b.keep_raw && !b.events.is_empty() {
        let mut stmt =
            tx.prepare_cached("INSERT INTO keystroke_events VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)")?;
        for e in &b.events {
            let k = e.key;
            stmt.execute(params![
                id,
                k.us,
                k.physical,
                k.logical,
                k.ch.map(u32::from),
                k.mods,
                k.up,
                e.at,
                e.expected.map(u32::from),
                e.repeat,
                e.overlap,
                e.interruption,
                e.hold,
                e.iki
            ])?;
        }
    }
    if !b.skills.is_empty() {
        let mut stmt =
            tx.prepare_cached("INSERT OR REPLACE INTO skill_states VALUES(?,?,?,?,?,?,?,?)")?;
        for (g, s) in &b.skills {
            stmt.execute(params![p, g, s.n, s.errors, s.mean, s.var, s.last, s.fixes])?;
        }
    }
    if let Some(bytes) = &prepared.progress {
        tx.prepare_cached("INSERT OR REPLACE INTO resume(slot,session,state) VALUES(1,?,?)")?
            .execute(params![id, bytes])?;
    } else {
        tx.prepare_cached("DELETE FROM resume WHERE slot=1")?
            .execute([])?;
    }
    if let Some(c) = &b.coach {
        rhythm::save(&tx, p, c)?;
    }
    if let (Some(details), Some([mistakes, parameters, speed])) = (&b.details, &prepared.details) {
        tx.prepare_cached("INSERT INTO run_details VALUES(?,?,?,?,?)")?
            .execute(params![id, details.target, mistakes, parameters, speed])?;
    }
    if b.finish {
        let transfer = b.done && b.mode == Mode::Transfer;
        let practice = b.done
            && !transfer
            && !matches!(
                b.mode,
                Mode::Benchmark | Mode::Exam | Mode::Rhythm | Mode::Race
            );
        tx.execute("INSERT INTO daily_statistics VALUES(?,date(?,'unixepoch','localtime'),1,?,?,?,?,?,?)
ON CONFLICT(profile,day) DO UPDATE SET blocks=blocks+1,us=us+excluded.us,chars=chars+excluded.chars,practice=practice+excluded.practice,practice_n=practice_n+excluded.practice_n,transfer=transfer+excluded.transfer,transfer_n=transfer_n+excluded.transfer_n",
params![p,b.started,m.elapsed,m.correct,m.net()*practice as u8 as f64,practice,m.net()*transfer as u8 as f64,transfer])?;
    }
    if let Some(s) = &b.next {
        tx.execute(
            "INSERT OR REPLACE INTO settings VALUES(?,'next1',?)",
            params![p, format!("{} {}", hash(s), s)],
        )?;
    }
    tx.commit()?;
    if let Some(signal) = &b.committed {
        let _ = signal.send(());
    }
    *current = if b.finish { None } else { Some(id) };
    Ok(())
}
pub fn prune(db: &Connection, days: u32) -> Result<usize> {
    db.execute("DELETE FROM keystroke_events WHERE session IN (SELECT id FROM sessions WHERE id>=(SELECT min(session) FROM keystroke_events) AND started<unixepoch()-?*86400)",[days])
}
/// Only performance data is erased. Keep user preferences and unseen-passage counters.
pub fn reset_statistics(db: &mut Connection) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "DELETE FROM keystroke_events;
        DELETE FROM resume;
        DELETE FROM run_details;
        DELETE FROM sessions;
        DELETE FROM daily_statistics;
        DELETE FROM skill_states;
        DELETE FROM transitions;
        DELETE FROM settings WHERE key IN ('next1','hero.v1','streak.v1');",
    )?;
    for p in 0..=1 {
        if let Some(c) = coach(&tx, p)? {
            rhythm::save(&tx, p, &octotype_core::rhythm::Coach::new(c.baseline))?;
        }
    }
    tx.commit()
}
pub fn is_locked(error: &(dyn std::error::Error + 'static)) -> bool {
    matches!(
        error
            .downcast_ref::<rusqlite::Error>()
            .and_then(|e| e.sqlite_error_code()),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}

// The current job stays at the head of the queue. Retry only after SQLite
// has rolled back, before acknowledging a commit. Dropping the owner on
// shutdown bounds waiting even when another process never releases the DB.
fn run_job<T>(
    db: &mut Connection,
    waiting: &Weak<AtomicBool>,
    mut operation: impl FnMut(&mut Connection) -> Result<T>,
) -> Result<T> {
    loop {
        let result = operation(db);
        let Some(flag) = waiting.upgrade() else {
            return result;
        };
        if !result.as_ref().is_err_and(|e| is_locked(e)) || !db.is_autocommit() {
            flag.store(false, Ordering::Relaxed);
            return result;
        }
        flag.store(true, Ordering::Relaxed);
        drop(flag);
        // SQLITE_LOCKED can bypass SQLite's busy timeout.
        thread::sleep(std::time::Duration::from_millis(100));
    }
}

pub fn course(db: &Connection, profile: u8) -> Result<CourseProgress> {
    Ok(rhythm::get(db, profile, "hero.v1")?.unwrap_or_default())
}
pub fn streak(db: &Connection) -> Result<Streak> {
    Ok(rhythm::get(db, 0, "streak.v1")?.unwrap_or_default())
}
enum Job {
    Streak(Streak),
    Course(u8, Box<CourseProgress>),
    Calibration(Box<CalibrationWrite>, mpsc::Sender<Result<()>>),
    Barrier(mpsc::Sender<()>),
    Save(Box<Batch>),
    Reset(mpsc::Sender<Result<()>>),
    Reserve(u8, &'static str, mpsc::Sender<Result<usize>>),
}
pub struct Writer(SyncSender<Job>);
impl Writer {
    pub fn send(&self, b: Box<Batch>) -> Result<()> {
        self.0
            .send(Job::Save(b))
            .map_err(|_| rusqlite::Error::InvalidQuery)
    }
    /// Reserve unseen passages on the same connection as saves and resets.
    pub fn reserve(&self, profile: u8, name: &'static str) -> Result<usize> {
        let (tx, rx) = mpsc::channel();
        self.0
            .send(Job::Reserve(profile, name, tx))
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        rx.recv().map_err(|_| rusqlite::Error::InvalidQuery)?
    }

    /// Serialize a reset behind every previously queued autosave.
    pub fn reset(&self) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.0
            .send(Job::Reset(tx))
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        rx.recv().map_err(|_| rusqlite::Error::InvalidQuery)?
    }
}
pub struct Worker {
    waiting: Option<Arc<AtomicBool>>,
    tx: SyncSender<Job>,
    handle: thread::JoinHandle<Result<()>>,
}
impl Worker {
    pub fn start(db: Connection, days: u32) -> Self {
        Self::continuing(db, days, None)
    }
    pub fn continuing(mut db: Connection, days: u32, session: Option<i64>) -> Self {
        let (tx, rx) = mpsc::sync_channel::<Job>(16);
        let waiting = Arc::new(AtomicBool::new(false));
        let active = Arc::downgrade(&waiting);
        let handle = thread::spawn(move || {
            let mut current = session;
            let mut sweep = Some(i64::MIN);
            while let Some(job) = retention::next_job(&rx, &mut db, days, &mut sweep) {
                match job {
                    Job::Streak(state) => run_job(&mut db, &active, |db| {
                        rhythm::put(db, 0, "streak.v1", &state)
                    })?,
                    Job::Course(profile, state) => run_job(&mut db, &active, |db| {
                        rhythm::put(db, profile, "hero.v1", &*state)
                    })?,
                    Job::Calibration(change, reply) => {
                        let result =
                            run_job(&mut db, &active, |db| rhythm::calibration(db, &change));
                        if let Err(mpsc::SendError(Err(error))) = reply.send(result)
                            && active.upgrade().is_none()
                        {
                            return Err(error);
                        }
                    }
                    Job::Barrier(reply) => {
                        let _ = reply.send(());
                    }
                    Job::Save(b) => {
                        let prepared = Prepared::new(&b)?;
                        run_job(&mut db, &active, |db| {
                            write_prepared(db, &mut current, &b, &prepared)
                        })?
                    }
                    Job::Reserve(profile, name, reply) => {
                        let result = run_job(&mut db, &active, |db| reserve(db, profile, name));
                        let _ = reply.send(result);
                    }
                    Job::Reset(reply) => {
                        let result = run_job(&mut db, &active, reset_statistics);
                        if result.is_ok() {
                            current = None;
                        }
                        let _ = reply.send(result);
                    }
                }
            }
            prune(&db, days)?;
            Ok(())
        });
        Self {
            tx,
            handle,
            waiting: Some(waiting),
        }
    }
    /// Fence for a separate read connection. Enqueue without blocking GTK.
    /// A full or stopped queue drops the sender, so the reader cannot report
    /// an older snapshot as current.
    pub fn barrier(&self) -> mpsc::Receiver<()> {
        let (tx, rx) = mpsc::channel();
        let _ = self.tx.try_send(Job::Barrier(tx));
        rx
    }
    // A full queue leaves the latest snapshot dirty in the UI for retry.
    pub fn save_course(&self, profile: u8, state: &CourseProgress) -> bool {
        self.snapshot(Job::Course(profile, Box::new(state.clone())))
    }
    pub fn save_streak(&self, state: Streak) -> bool {
        self.snapshot(Job::Streak(state))
    }
    fn snapshot(&self, job: Job) -> bool {
        if self.waiting.is_none() {
            self.tx.send(job).is_ok()
        } else {
            self.tx.try_send(job).is_ok()
        }
    }
    pub fn calibration(&self, change: CalibrationWrite) -> mpsc::Receiver<Result<()>> {
        let (tx, rx) = mpsc::channel();
        let job = Job::Calibration(Box::new(change), tx);
        if self.waiting.is_none() {
            // After begin_shutdown the GTK loop is stopped and SQLite retries are bounded.
            let _ = self.tx.send(job);
        } else {
            // Disconnection of the reply channel signals backpressure to the UI.
            let _ = self.tx.try_send(job);
        }
        rx
    }
    pub fn waiting_for_lock(&self) -> bool {
        self.waiting
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }

    /// Call before a blocking final send, which could find the queue full.
    pub fn begin_shutdown(&mut self) {
        self.waiting.take();
    }
    pub fn sender(&self) -> Writer {
        Writer(self.tx.clone())
    }
    pub fn send(&self, b: Box<Batch>) -> Result<(), TrySendError<Box<Batch>>> {
        self.tx.try_send(Job::Save(b)).map_err(|e| match e {
            TrySendError::Full(Job::Save(b)) => TrySendError::Full(b),
            TrySendError::Disconnected(Job::Save(b)) => TrySendError::Disconnected(b),
            _ => unreachable!("only save jobs are submitted here"),
        })
    }
    pub fn close(mut self) -> Result<()> {
        self.begin_shutdown();
        drop(self.tx);
        self.handle
            .join()
            .map_err(|_| rusqlite::Error::UnwindingPanic)?
    }
}
#[derive(Default)]
pub struct Stats {
    pub periods: [(i64, f64, i64); 3],
    pub practice: f64,
    pub transfer: f64,
    pub history: Vec<[f64; 10]>,
    pub bins: [u64; 8],
}
pub fn stats(db: &Connection, p: u8) -> Result<Stats> {
    let mut s = Stats::default();
    for (i, days) in [0, 6, 29].iter().enumerate() {
        s.periods[i]=db.query_row("SELECT coalesce(sum(blocks),0),coalesce(sum(us),0)/60e6,coalesce(sum(chars),0) FROM daily_statistics WHERE profile=? AND day>=date('now','localtime',?)",params![p,format!("-{days} days")],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    }
    (s.practice,s.transfer)=db.query_row("SELECT coalesce(sum(practice)/sum(practice_n),0),coalesce(sum(transfer)/sum(transfer_n),0) FROM daily_statistics WHERE profile=?",[p],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let mut q=db.prepare("SELECT net,cpm,first_pass,accuracy,rhythm,gross,kspc,hold_us,rollover,fatigue,bins FROM sessions WHERE profile=? ORDER BY id DESC LIMIT 30")?;
    let mut rows = q.query([p])?;
    while let Some(r) = rows.next()? {
        let mut a = [0.; 10];
        for (i, x) in a.iter_mut().enumerate() {
            *x = r.get(i)?
        }
        s.history.push(a);
        for (v, b) in s
            .bins
            .iter_mut()
            .zip(r.get::<_, Vec<u8>>(10)?.as_chunks::<4>().0.iter())
        {
            *v += u32::from_le_bytes(*b) as u64
        }
    }
    Ok(s)
}
pub fn backup(db: &Connection, path: &Path) -> Result<()> {
    db.execute("VACUUM INTO ?", [path.to_string_lossy().as_ref()])?;
    Ok(())
}
pub fn export(
    db: &Connection,
    out: &mut impl std::io::Write,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut stmt = db.prepare("SELECT * FROM sessions ORDER BY id")?;
    let n = stmt.column_count() - 1;
    writeln!(out, "{}", stmt.column_names()[..n].join(","))?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        for i in 0..n {
            use rusqlite::types::ValueRef::*;
            if i > 0 {
                write!(out, ",")?
            }
            match r.get_ref(i)? {
                Integer(x) => write!(out, "{x}")?,
                Real(x) => write!(out, "{x}")?,
                _ => (),
            }
        }
        writeln!(out)?
    }
    Ok(())
}
impl Worker {
    pub fn drain(&self, b: Box<Batch>) -> Result<()> {
        self.sender().send(b)
    }
    pub fn failed(&self) -> bool {
        self.handle.is_finished()
    }
}
#[test]
fn backpressure() {
    let (tx, rx) = mpsc::sync_channel(1);
    let worker = Worker {
        waiting: None,
        tx,
        handle: thread::spawn(move || {
            drop(rx.recv().unwrap());
            Ok(())
        }),
    };
    let mut s = Session::new("test", false, Model::default());
    let b = || {
        Box::new(Batch::take(
            &mut Session::new("test", false, Model::default()),
            Mode::Adaptive,
            1,
            true,
        ))
    };
    let (tx, _rx) = mpsc::sync_channel(1);
    let blocked = Worker {
        waiting: None,
        tx,
        handle: thread::spawn(|| Ok(())),
    };
    blocked.send(b()).unwrap();
    s.events.push(Event::default());
    match blocked.send(Box::new(Batch::take(&mut s, Mode::Adaptive, 1, true))) {
        Err(TrySendError::Full(b)) => {
            assert_eq!(b.events.len(), 1);
            worker.drain(b).unwrap()
        }
        _ => panic!(),
    }
    blocked.close().unwrap();
    worker.close().unwrap()
}

pub fn copy_legacy(source: &Path, target: &Path) -> Result<()> {
    let db = Connection::open_with_flags(source, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    backup(&db, target)
}

#[test]
fn legacy_streak_calendar_keeps_known_days_and_rescues_after_expiry() {
    use octotype_core::streak::Credit::*;
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("schema.sql")).unwrap();
    db.execute(
        "INSERT INTO settings VALUES(0,'streak.v1',?1)",
        [r#"{"last":50,"days":7,"practice_day":null,"words":0}"#],
    )
    .unwrap();
    let mut state = streak(&db).unwrap();
    use octotype_core::streak::Flame;
    let last = 51 * 86400 - 1;
    assert!(state.migrate(last + 1, |day| (i64::from(day) + 1) * 86400 - 1));
    assert_eq!(state.credited(50), Some(false));
    assert_eq!(state.credited(49), None);
    assert_eq!(state.flame(last + 1), Flame::Burning);
    rhythm::put(&db, 0, "streak.v1", &state).unwrap();
    let mut state = streak(&db).unwrap();
    assert!(!state.migrate(last + 86401, |_| unreachable!()));
    assert_eq!(
        state.flame(last + 86401),
        Flame::Frozen { remaining: 43199 }
    );
    state.update(52, last + 86401, Finish);
    assert_eq!(state.days, 8);
    assert_eq!(state.flame(last + 86402), Flame::Burning);
    state.update(54, last + 86401 + 129600, Tick);
    assert_eq!(state.days, 0);
    rhythm::put(&db, 0, "streak.v1", &state).unwrap();
    let reloaded = streak(&db).unwrap();
    assert_eq!(reloaded.credited(50), Some(false));
    assert_eq!(reloaded.credited(51), None);
    assert_eq!(reloaded.credited(52), Some(true));
    assert_eq!(reloaded.credited(54), None);
}
