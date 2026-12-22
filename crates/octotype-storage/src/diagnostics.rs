use super::*;
use std::collections::HashMap;

#[derive(Default, Copy, Clone, Debug)]
pub struct Sample {
    pub n: u64,
    pub errors: u64,
    pub us: u64,
}
impl Sample {
    pub fn ms(self) -> f64 {
        self.us as f64 / self.n.max(1) as f64 / 1000.
    }
    pub fn rate(self) -> f64 {
        self.errors as f64 / self.n.max(1) as f64
    }
}
pub(super) fn aggregate(b: &Batch) -> Option<HashMap<u32, Sample>> {
    if !matches!(
        b.mode,
        Mode::Practice | Mode::Weak | Mode::Exam | Mode::Rhythm | Mode::Race
    ) {
        return None;
    }
    let mut totals = HashMap::<u32, Sample>::with_capacity(b.events.len().min(128) * 2);
    for e in &b.events {
        let t = e.sample;
        if t.gram == 0 || t.intervals[0] == 0 {
            continue;
        }
        for len in 1..=4 {
            if t.gram >> (8 * (len - 1)) == 0 {
                break;
            }
            let id = t.gram & (u32::MAX >> (8 * (4 - len)));
            let s = totals.entry(id).or_default();
            s.n += 1;
            s.errors += u64::from(t.errors & ((1 << len) - 1) != 0);
            let intervals = &t.intervals[..(len - 1).max(1)];
            s.us += u64::from(intervals.iter().sum::<u32>()) / intervals.len() as u64;
        }
    }
    Some(totals)
}

pub(super) fn save(tx: &Connection, b: &Batch, totals: &HashMap<u32, Sample>) -> Result<()> {
    if !totals.is_empty() {
        let mut write=tx.prepare_cached("INSERT INTO transitions VALUES(?,?,?,?,?)
        ON CONFLICT(profile,gram) DO UPDATE SET n=n+excluded.n, errors=errors+excluded.errors, us=us+excluded.us")?;
        for (gram, s) in totals {
            write.execute(params![b.profile, gram, s.n, s.errors, s.us])?;
        }
    }
    // Bound longer sequences and amortize pruning. Single keys and pairs
    // already have a fixed alphabet. Keep the most frequent long sequences.
    if b.finish || b.m.attempts / 256 != b.m.attempts.saturating_sub(b.events.len() as u32) / 256 {
        let count: usize = tx.query_row(
            "SELECT count(*) FROM transitions WHERE profile=? AND gram>65535",
            [b.profile],
            |r| r.get(0),
        )?;
        if count > 9000 {
            tx.execute("DELETE FROM transitions WHERE profile=? AND gram IN
            (SELECT gram FROM transitions WHERE profile=? AND gram>65535 ORDER BY n DESC,gram LIMIT -1 OFFSET 8192)",params![b.profile,b.profile])?;
        }
    }
    Ok(())
}
#[derive(Default)]
pub struct Report {
    pub coach: Option<octotype_core::rhythm::Coach>,
    pub exams: u64,
    pub performance: [Option<f64>; 5],
    pub keys: HashMap<u32, Sample>,
    pub times: HashMap<u32, Sample>,
    pub worst: [Vec<(u32, Sample)>; 2],
    pub baseline: f64,
}
pub fn report(db: &Connection, p: u8) -> Result<Report> {
    let mut out = Report {
        coach: coach(db, p)?,
        ..Report::default()
    };
    (out.exams, out.performance) = db.query_row(
        "SELECT count(*),max(net),avg(net),min(net),
        avg(CASE WHEN json_valid(mistakes) THEN json_array_length(mistakes) END),avg(accuracy)*100
        FROM sessions LEFT JOIN run_details ON session=id
        WHERE profile=? AND mode=? AND done=1 AND us>0",
        params![p, Mode::Exam as usize],
        |r| {
            Ok((
                r.get(0)?,
                [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?],
            ))
        },
    )?;
    let mut q =
        db.prepare("SELECT gram,n,errors FROM skill_states WHERE profile=? AND gram<256")?;
    let mut rows = q.query([p])?;
    while let Some(r) = rows.next()? {
        out.keys.insert(
            r.get(0)?,
            Sample {
                n: r.get(1)?,
                errors: r.get(2)?,
                us: 0,
            },
        );
    }
    let mut q = db.prepare(
        "SELECT gram,n,errors,us FROM transitions WHERE profile=? AND (gram<256 OR n>=5) ORDER BY gram",
    )?;
    let mut rows = q.query([p])?;
    // The (profile,gram) primary key gives us all single-key observations
    // before any multi-key sequence. Keep only the six leaders per group.
    let mut scores = [[0.; 6]; 2];
    let mut base = Sample::default();
    while let Some(r) = rows.next()? {
        let gram: u32 = r.get(0)?;
        let s = Sample {
            n: r.get(1)?,
            errors: r.get(2)?,
            us: r.get(3)?,
        };
        if gram < 256 {
            out.times.insert(gram, s);
            base.n += s.n;
            base.us += s.us;
            if base.n >= 20 {
                out.baseline = base.ms();
            }
        } else if out.baseline > 0. {
            let group = usize::from(gram > 65535);
            let len = (gram.ilog2() / 8 + 1) as f64;
            let risk = 1. - (1. - s.rate()).powf(1. / len);
            let score =
                ((s.ms() / out.baseline - 1.).max(0.) + 3. * risk) * s.n as f64 / (s.n + 8) as f64;
            let top = &mut scores[group];
            if score > top[5] {
                // Insert after ties to preserve the stable order by gram.
                let at = top.partition_point(|&other| other >= score);
                top.copy_within(at..5, at + 1);
                top[at] = score;
                let list = &mut out.worst[group];
                list.truncate(5);
                list.insert(at, (gram, s));
            }
        }
    }
    Ok(out)
}

#[test]
fn report_ranks_six_per_group_with_stable_ties_and_a_minimum_baseline() {
    let cx = open(Path::new(":memory:"), false).unwrap();
    cx.execute_batch(
        "INSERT INTO profiles VALUES(0);
        INSERT INTO transitions VALUES(0,97,19,0,1900000);",
    )
    .unwrap();
    for prefix in [256, 65536] {
        for i in (0..100).rev() {
            cx.execute(
                "INSERT INTO transitions VALUES(0,?,10,0,?)",
                params![prefix + i, 1_000_000 + (i % 9) * 5000],
            )
            .unwrap();
        }
    }
    assert!(report(&cx, 0).unwrap().worst.iter().all(Vec::is_empty));
    cx.execute("INSERT INTO transitions VALUES(0,98,1,0,100000)", [])
        .unwrap();
    let result = report(&cx, 0).unwrap();
    assert_eq!(result.baseline, 100.);
    for (group, prefix) in result.worst.iter().zip([256, 65536]) {
        assert_eq!(
            group.iter().map(|(g, _)| g - prefix).collect::<Vec<_>>(),
            [8, 17, 26, 35, 44, 53]
        );
    }
}
