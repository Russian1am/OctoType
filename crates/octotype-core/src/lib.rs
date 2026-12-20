pub mod adaptive;
pub mod corpus;
pub mod course;
pub mod full;
pub mod learner;
pub mod race;
pub mod rhythm;
pub mod segments;
pub mod streak;
pub mod typing;

pub const RU: &str = "йцукенгшщзхъфывапролджэячсмитьбюё";
pub const EN: &str = "qwertyuiopasdfghjklzxcvbnm";
pub fn alphabet(ru: bool) -> &'static str {
    if ru { RU } else { EN }
}
/// Bit 63 is reserved by VTC1 for characters outside the keyboard alphabet.
pub fn positions(ru: bool) -> &'static [u8; 256] {
    use std::sync::LazyLock;
    static POSITIONS: LazyLock<[[u8; 256]; 2]> = LazyLock::new(|| {
        [EN, RU].map(|letters| {
            let mut table = [63; 256];
            for (index, ch) in letters.chars().enumerate() {
                table[code(ch) as usize] = index as u8;
            }
            table
        })
    });
    &POSITIONS[ru as usize]
}

pub fn code(c: char) -> u8 {
    match c {
        'а'..='я' => 128 + (c as u32 - 'а' as u32) as u8,
        'ё' => 160,
        'А'..='Я' => 128 + (c as u32 - 'А' as u32) as u8,
        'Ё' => 160,
        c if c.is_ascii() => c.to_ascii_lowercase() as u8,
        _ => 0,
    }
}
pub fn decode(id: u32) -> String {
    id.to_be_bytes()
        .into_iter()
        .filter(|&x| x != 0)
        .map(|x| match x {
            128..=159 => char::from_u32('а' as u32 + u32::from(x - 128)).unwrap(),
            160 => 'ё',
            _ => x as char,
        })
        .collect()
}
pub fn grams(bytes: &[u8]) -> impl Iterator<Item = u32> + '_ {
    (1..=3).flat_map(move |k| {
        bytes
            .windows(k)
            .map(|w| w.iter().fold(0, |v, &c| v << 8 | u32::from(c)))
    })
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Mode {
    Adaptive,
    Drill,
    Accuracy,
    Speed,
    Smooth,
    Review,
    Transfer,
    Code,
    Numbers,
    Learn,
    Retrain,
    Benchmark,
    Free,
    Full,
    Practice,
    Exam,
    Weak,
    Rhythm,
    Race,
}
pub const MODES: [Mode; 19] = {
    use Mode::*;
    [
        Adaptive, Drill, Accuracy, Speed, Smooth, Review, Transfer, Code, Numbers, Learn, Retrain,
        Benchmark, Free, Full, Practice, Exam, Weak, Rhythm, Race,
    ]
};
