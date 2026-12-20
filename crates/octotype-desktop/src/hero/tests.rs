use super::*;
use course::{Line, Score};

fn typed(c: &Course, t: Task, errors: usize, pace: u64) -> Line {
    let text = &t.exercise(c).text;
    let mut line = Line::new(text);
    for _ in 0..errors {
        line.input('~', 1);
    }
    for (i, ch) in text.chars().enumerate() {
        line.input(ch, i as u64 * pace + 1);
    }
    line
}

#[test]
fn both_courses_can_be_completed_from_their_actual_texts() {
    for (ru, count, exercises) in [(true, 81, 519), (false, 79, 507)] {
        let c = load(ru);
        let mut state = Progress::default();
        assert_eq!(c.levels.len(), 12);
        assert_eq!(c.lessons().count(), count);
        let mut seen = HashSet::new();
        for (loc, l) in c.lessons() {
            assert_eq!(state.next(&c), Some(loc));
            for e in &l.exercises {
                assert!(seen.insert(&e.id));
                assert!(e.text.chars().all(|ch| c.keyboard.keys.contains_key(&ch)));
            }
            if l.exercises[0].role == Role::Exam {
                for day in [5, 6] {
                    let t = state.task(&c, loc, 0);
                    let prior = state.exam.begin(day, t.index, l.exercises.len()).unwrap();
                    let line = typed(&c, t, 0, 320_000);
                    let result = state.finish(&c, t, &line, true, day, prior);
                    assert_eq!(
                        result,
                        if day == 5 {
                            Outcome::Exam(true)
                        } else {
                            Outcome::Passed
                        }
                    );
                }
            } else {
                for i in 0..l.exercises.len() {
                    let t = state.task(&c, loc, 0);
                    assert_eq!(t.index, i);
                    let line = typed(&c, t, 0, 900_000);
                    let result = state.finish(&c, t, &line, true, 4, 0);
                    assert_eq!(
                        result,
                        if i + 1 == l.exercises.len() {
                            Outcome::Passed
                        } else {
                            Outcome::Next
                        }
                    );
                }
            }
            assert!(state.passed(l));
        }
        assert_eq!(seen.len(), exercises);
        assert_eq!(state.next(&c), None);
    }
}
#[test]
fn exact_input_and_short_text_exception() {
    let mut line = Line::new("Ё Я");
    for ch in ['ё', 'е', '\x08', '\n'] {
        line.input(ch, 10);
    }
    assert_eq!(line.current(), Some('Ё'));
    for ch in ['Ё', ' ', 'Я'] {
        line.input(ch, 800);
    }
    assert_eq!(
        line.score,
        Score {
            accepted: 3,
            errors: 2,
            us: 790
        }
    );
    assert!(!line.score.qualifies(95));
    assert!(
        Score {
            accepted: 10,
            errors: 1,
            us: 0
        }
        .qualifies(98)
    );
    assert!(
        !Score {
            accepted: 50,
            errors: 2,
            us: 0
        }
        .qualifies(98)
    );
}

#[test]
fn retry_and_spaced_review_preserve_pass_and_exclude_checks() {
    let c = load(true);
    let mut p = Progress::default();
    let loc = (0, 0);
    let lesson = c.lesson(loc);
    let step = |p: &mut Progress, blind, errors| {
        let t = p.task(&c, loc, 0);
        p.finish(&c, t, &typed(&c, t, errors, 400_000), blind, 1, 0)
    };
    for _ in 0..5 {
        assert_eq!(step(&mut p, true, 0), Outcome::Next);
    }
    assert_eq!(step(&mut p, true, 5), Outcome::Next);
    let mut p: Progress = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(p.task(&c, loc, 0).index, 6);
    assert_eq!(step(&mut p, true, 0), Outcome::Retry);
    assert!(!p.passed(lesson));
    for blind in [false, true] {
        let repair = p.task(&c, loc, 0);
        assert_eq!(repair.purpose, Purpose::Repair);
        assert!(repair.exercise(&c).role.training());
        assert_eq!(step(&mut p, true, 0), Outcome::Next);
        assert_eq!(p.task(&c, loc, 0).index, 5);
        assert_eq!(step(&mut p, true, 0), Outcome::Next);
        assert_eq!(
            step(&mut p, blind, 0),
            if blind {
                Outcome::Passed
            } else {
                Outcome::Retry
            }
        );
    }
    assert!(p.passed(lesson));
    assert!(p.weak(&c).unwrap().exercise(&c).role.training());
    for (day, errors) in [(2, 0), (5, 9), (6, 0), (9, 0), (16, 0), (30, 0), (60, 0)] {
        assert!(p.due(&c, day - 1).is_none());
        let t = p.due(&c, day).unwrap();
        assert!(t.exercise(&c).role.training());
        assert_eq!(
            p.finish(&c, t, &typed(&c, t, errors, 400_000), true, day, 0),
            Outcome::Reviewed(errors == 0)
        );
    }
    assert!(p.due(&c, 200).is_none());
    assert!(p.passed(lesson));
}

#[test]
fn exam_limits_draws_and_resets_streak() {
    let c = load(false);
    let mut p = Progress::default();
    let loc = (11, 0);
    let mut seen = HashSet::new();
    let mut last = None;
    for day in 1..=8 {
        let t = p.task(&c, loc, 0);
        assert_ne!(Some(t.index), last);
        last = Some(t.index);
        if day <= 6 {
            assert!(seen.insert(t.index));
        }
        assert_eq!(p.exam.reused(6), day > 6);
        let prior = p.exam.begin(day, t.index, 6).unwrap();
        assert!(p.exam.begin(day, t.index, 6).is_none());
        let line = typed(
            &c,
            t,
            if day == 4 { 12 } else { 0 },
            if day == 2 { 500_000 } else { 350_000 },
        );
        let outcome = p.finish(&c, t, &line, day != 6, day, prior);
        assert_eq!(
            outcome,
            if day == 8 {
                Outcome::Passed
            } else {
                Outcome::Exam(day % 2 == 1)
            }
        );
        assert_eq!(p.passed(c.lesson(loc)), day == 8);
    }
}
