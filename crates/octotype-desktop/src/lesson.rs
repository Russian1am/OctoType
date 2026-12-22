use crate::{
    Result,
    config::{Config, Rules, dir},
    now,
};
use octotype_core::{adaptive::Selector, corpus::Corpus, learner::Model, typing::Session, *};
pub fn corpus(ru: bool) -> Corpus {
    let file = if ru { "ru.vtc" } else { "en.vtc" };
    let local = std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name("corpus"));
    std::iter::once(dir("DATA").join("corpus"))
        .chain(local)
        .chain([std::path::PathBuf::from("assets/corpus/compiled")])
        .find_map(|p| Corpus::open(&p.join(file), ru).filter(|c| c.word(0).is_some()))
        .unwrap_or_else(|| Corpus::builtin(ru))
}
pub fn selector(c: &Config, m: &Model) -> Selector {
    let mut sel = Selector::new(
        corpus(c.ru),
        c.seed ^ m.skills().values().map(|s| s.n as u64).sum::<u64>(),
    );
    sel.mode = MODES[c.mode];
    sel.weights = c.weights;
    sel.limit = c.vocabulary;
    sel
}
fn join_words<'a>(c: &Rules, words: impl Iterator<Item = &'a str>, capacity: usize) -> String {
    let punctuation = c.punctuation;
    let mut text = String::with_capacity(capacity);
    for (i, word) in words.enumerate() {
        if i > 0 {
            text.push(' ');
        }
        if c.capitals
            && i % 7 == 0
            && let Some(ch) = word.chars().next()
        {
            text.extend(ch.to_uppercase());
            text.push_str(&word[ch.len_utf8()..]);
        } else {
            text.push_str(word);
        }
        if punctuation {
            match i % 7 {
                2 => text.push(','),
                6 => text.push('.'),
                _ => (),
            }
        }
    }
    text
}

pub fn punctuate(c: &Rules, words: String) -> String {
    if c.digits != adaptive::Digits::Only && (c.punctuation || c.capitals) {
        join_words(c, words.split_whitespace(), words.len())
    } else {
        words
    }
}
pub fn create(c: &Config, m: Model, sel: &mut Selector) -> Result<Session> {
    let mode = MODES[c.mode];
    let words = match mode {
        Mode::Practice => 30,
        Mode::Exam if c.timed() => 50,
        Mode::Exam | Mode::Weak | Mode::Rhythm | Mode::Race => c.words,
        _ => return Err("Legacy exercises can only be resumed".into()),
    };
    let mut text = if mode == Mode::Practice {
        let first = punctuate(&c.rules(), sel.practice(&m, &[], c.ru, words, c.digits));
        let second = sel.practice(
            &m,
            &first.chars().collect::<Vec<_>>(),
            c.ru,
            words,
            c.digits,
        );
        format!("{first} {}", punctuate(&c.rules(), second))
    } else {
        punctuate(&c.rules(), sel.with_digits(&m, now(), words, c.digits))
    };
    if mode == Mode::Exam && !c.timed() && !text.ends_with('.') {
        // Even a one-word exam includes a punctuation mark.
        if text.ends_with(',') {
            text.pop();
        }
        text.push('.');
    }
    if text.trim().is_empty() {
        return Err("No available text".into());
    }
    let mut s = Session::new(&text, c.ru, m);
    if mode == Mode::Practice {
        s.disable_speed_chart();
    }
    s.strict = matches!(mode, Mode::Rhythm | Mode::Race);
    Ok(s)
}

#[test]
fn exercises_use_the_configured_language_and_length() {
    let _guard = crate::config::isolate().unwrap();
    std::fs::create_dir_all(dir("DATA")).unwrap();
    for ru in [true, false] {
        for (mode, seconds, count) in [
            (Mode::Practice, 10, 60),
            (Mode::Weak, 10, 7),
            (Mode::Rhythm, 0, 7),
            (Mode::Race, 0, 7),
            (Mode::Exam, 0, 7),
            (Mode::Exam, 10, 50),
        ] {
            let c = Config {
                ru,
                mode: mode as usize,
                words: 7,
                seconds,
                punctuation: true,
                capitals: true,
                ..Config::default()
            };
            let m = Model::default();
            let mut sel = selector(&c, &m);
            let s = create(&c, m, &mut sel).unwrap();
            let t = s.target.iter().collect::<String>();
            assert_eq!(t.split_whitespace().count(), count);
            assert!(t.contains(',') && s.target[0].is_uppercase());
            assert_eq!(code(s.target[0]) >= 128, ru);
        }
    }
}
