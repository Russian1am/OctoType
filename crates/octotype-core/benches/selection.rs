use criterion::{Criterion, criterion_group, criterion_main};
use octotype_core::{
    Mode,
    adaptive::{Digits, Selector},
    corpus::Corpus,
    learner::Model,
};
fn bench(c: &mut Criterion) {
    let mut sel = Selector::new(Corpus::builtin(true), 123);
    let m = Model::default();
    c.bench_function("adaptive_14", |b| b.iter(|| sel.block(&m, 1, 14)));
    for (lang, ru) in [("en", false), ("ru", true)] {
        let mut sel = Selector::new(Corpus::builtin(ru), 8765);
        sel.mode = Mode::Practice;
        let mut model = Model::default();
        for i in 0..sel.corpus.size() {
            let word = sel.corpus.word(i).unwrap();
            for gram in octotype_core::grams(word.ids) {
                model.observe(gram, i % 17 != 0, 180., 1000);
            }
        }
        let queued: Vec<_> = sel
            .practice(&model, &[], ru, 30, Digits::Off)
            .chars()
            .collect();
        c.bench_function(&format!("practice_30_{lang}"), |b| {
            b.iter(|| sel.practice(&model, &queued, ru, 30, Digits::Off))
        });
    }
}
criterion_group!(benches, bench);
criterion_main!(benches);
