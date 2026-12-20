use crate::{alphabet, code, grams};
use memmap2::Mmap;
use std::{
    collections::{BTreeMap, HashSet},
    fs::File,
    path::Path,
};

const HEADER: usize = 24;
const ROW: usize = 24;
pub struct Word<'a> {
    pub text: &'a str,
    pub ids: &'a [u8],
    pub mask: u64,
    pub frequency: f32,
    pub transfer: f32,
    pub difficulty: f32,
    pub punctuation: bool,
}
pub fn compile(src: &str, ru: bool) -> Result<Vec<u8>, String> {
    let mut words = Vec::new();
    let mut seen = HashSet::new();
    let mut index = BTreeMap::<u32, Vec<u32>>::new();
    for w in src.split_whitespace() {
        if !seen.insert(w) {
            continue;
        }
        let ids: Vec<_> = w.chars().map(code).collect();
        if ids.len() > 64
            || !w
                .chars()
                .all(|c| alphabet(ru).contains(c) || matches!(c, '-' | '\''))
        {
            return Err(format!("invalid word: {w}"));
        }
        let id = words.len() as u32;
        for g in grams(&ids) {
            let list = index.entry(g).or_default();
            if list.last() != Some(&id) {
                list.push(id)
            }
        }
        words.push((w, ids));
    }
    let n = words.len();
    if n == 0 {
        return Err("empty corpus".into());
    }
    let mut out = vec![0; HEADER + ROW * n];
    out[..4].copy_from_slice(b"VTC1");
    out[4] = ru as u8;
    fn put(data: &mut [u8], i: usize, x: usize) {
        data[i..i + 4].copy_from_slice(&(x as u32).to_le_bytes())
    }
    put(&mut out, 8, n);
    let positions = crate::positions(ru);
    let normalizer = ((n + 1) as f32).ln();
    for (i, (w, ids)) in words.iter().enumerate() {
        let at = HEADER + ROW * i;
        let off = out.len();
        put(&mut out, at, off);
        out[at + 4] = w.len() as u8;
        out[at + 5] = ids.len() as u8;
        out[at + 6] = (ids.len() * 4).min(255) as u8;
        out[at + 7] = w.contains(['-', '\'']) as u8;
        let mask = ids
            .iter()
            .fold(0u64, |m, &id| m | 1 << positions[id as usize]);
        out[at + 8..at + 16].copy_from_slice(&mask.to_le_bytes());
        let freq = ((n - i + 1) as f32).ln() / normalizer;
        let mut sum = 0_f32;
        let mut count = 0;
        for g in grams(ids) {
            sum += (index[&g].len() as f32).ln();
            count += 1;
        }
        let share = sum / count as f32 / normalizer;
        out[at + 16..at + 20].copy_from_slice(&freq.to_le_bytes());
        out[at + 20..at + 24].copy_from_slice(&share.to_le_bytes());
        out.extend(w.as_bytes());
        out.extend(ids);
    }
    let start = out.len();
    put(&mut out, 12, start);
    put(&mut out, 16, index.len());
    out.resize(start + 12 * index.len(), 0);
    for (i, (g, list)) in index.into_iter().enumerate() {
        let at = start + 12 * i;
        let off = out.len();
        put(&mut out, at, g as usize);
        put(&mut out, at + 4, off);
        put(&mut out, at + 8, list.len());
        for v in list {
            out.extend(v.to_le_bytes())
        }
    }
    let size = out.len();
    u32::try_from(size).map_err(|_| "corpus exceeds 4 GiB")?;
    put(&mut out, 20, size);
    Ok(out)
}
enum Data {
    File(Mmap),
    Built(Vec<u8>),
}
pub struct Corpus {
    data: Data,
    n: usize,
    start: usize,
    count: usize,
}
fn read(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
}
impl Corpus {
    fn bytes(&self) -> &[u8] {
        match &self.data {
            Data::File(x) => x,
            Data::Built(x) => x,
        }
    }
    fn parse(data: Data, ru: bool) -> Option<Self> {
        let mut c = Self {
            data,
            n: 0,
            start: 0,
            count: 0,
        };
        let b = c.bytes();
        if b.len() < HEADER || &b[..4] != b"VTC1" || b[4] != ru as u8 || read(b, 20) != b.len() {
            return None;
        }
        let (n, start, count) = (read(b, 8), read(b, 12), read(b, 16));
        if n == 0
            || start < HEADER.checked_add(n.checked_mul(ROW)?)?
            || start.checked_add(count.checked_mul(12)?)? > b.len()
        {
            return None;
        }
        (c.n, c.start, c.count) = (n, start, count);
        Some(c)
    }
    pub fn builtin(ru: bool) -> Self {
        let s = if ru {
            include_str!("../../../assets/corpus/fallback/ru.txt")
        } else {
            include_str!("../../../assets/corpus/fallback/en.txt")
        };
        Self::parse(Data::Built(compile(s, ru).unwrap()), ru).unwrap()
    }
    pub fn open(path: &Path, ru: bool) -> Option<Self> {
        let f = File::open(path).ok()?;
        // SAFETY: installed .vtc files are immutable. The compiler publishes by
        // atomic rename only. Never truncate or edit a mapped corpus in place.
        let m = unsafe { Mmap::map(&f) }.ok()?;
        Self::parse(Data::File(m), ru)
    }
    pub fn size(&self) -> usize {
        self.n
    }
    pub fn word(&self, i: usize) -> Option<Word<'_>> {
        if i >= self.n {
            return None;
        }
        let b = self.bytes();
        let a = HEADER + ROW * i;
        let p = read(b, a);
        let end = p.checked_add(b[a + 4] as usize)?;
        let k = b[a + 5] as usize;
        if p < HEADER + ROW * self.n || k == 0 || k > 64 || end.checked_add(k)? > self.start {
            return None;
        }
        let text = std::str::from_utf8(&b[p..end]).ok()?;
        let ids = &b[end..end + k];
        if text.is_empty() || !text.chars().map(code).eq(ids.iter().copied()) {
            return None;
        }
        let val = |i| f32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let frequency = val(a + 16);
        let transfer = val(a + 20);
        if !frequency.is_finite() || !transfer.is_finite() {
            return None;
        }
        Some(Word {
            text,
            ids,
            mask: u64::from_le_bytes(b[a + 8..a + 16].try_into().unwrap()),
            frequency,
            transfer,
            difficulty: b[a + 6] as f32 / 64.,
            punctuation: b[a + 7] != 0,
        })
    }
    fn postings(&self, g: u32) -> &[[u8; 4]] {
        let b = self.bytes();
        let (mut l, mut r) = (0, self.count);
        let mut data = &b[..0];
        while l < r {
            let m = (l + r) / 2;
            let at = self.start + 12 * m;
            match (read(b, at) as u32).cmp(&g) {
                std::cmp::Ordering::Less => l = m + 1,
                std::cmp::Ordering::Greater => r = m,
                _ => {
                    let p = read(b, at + 4);
                    let len = read(b, at + 8).saturating_mul(4);
                    data = b.get(p..p.saturating_add(len)).unwrap_or_default();
                    break;
                }
            }
        }
        data.as_chunks::<4>().0
    }
    // A window into the sorted inverted index, even for a 25k vocabulary.
    pub(crate) fn window(
        &self,
        g: u32,
        limit: usize,
        offset: usize,
    ) -> impl Iterator<Item = usize> + '_ {
        let ids = self.postings(g);
        let len = ids.partition_point(|v| read(v, 0) < limit.min(self.n));
        let ids = &ids[..len];
        let (before, after) = ids.split_at(offset % len.max(1));
        after.iter().chain(before).map(|v| read(v, 0))
    }
    pub fn matching(&self, g: u32) -> impl Iterator<Item = usize> + '_ {
        self.postings(g)
            .iter()
            .map(|v| read(v, 0))
            .filter(|&i| i < self.n)
    }
}
#[test]
fn bounds() {
    let mut bytes = compile("тест мост", true).unwrap();
    assert!(Corpus::parse(Data::Built(bytes.clone()), false).is_none());
    let mut invalid = bytes.clone();
    invalid[HEADER + 16..HEADER + 20].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(
        Corpus::parse(Data::Built(invalid), true)
            .unwrap()
            .word(0)
            .is_none()
    );
    let mut oversized = bytes.clone();
    oversized[8..12].copy_from_slice(&(u32::MAX / ROW as u32).to_le_bytes());
    assert!(Corpus::parse(Data::Built(oversized), true).is_none());
    bytes[HEADER..HEADER + 4].fill(255);
    assert!(
        Corpus::parse(Data::Built(bytes.clone()), true)
            .unwrap()
            .word(0)
            .is_none()
    );
    bytes.pop();
    assert!(Corpus::parse(Data::Built(bytes), true).is_none());
    assert!(Corpus::open(Path::new("/nonexistent/test.vtc"), true).is_none())
}

#[test]
fn expanded_vocabularies_are_unique_and_indexed() {
    for (ru, src) in [
        (true, include_str!("../../../assets/corpus/source/ru.txt")),
        (false, include_str!("../../../assets/corpus/source/en.txt")),
    ] {
        let bytes = compile(src, ru).unwrap();
        let c = Corpus::parse(Data::Built(bytes), ru).unwrap();
        assert_eq!(c.size(), 25000);
        assert_eq!(src.split_whitespace().count(), c.size());
        for i in [0, 199, 5001, 11999, 24999] {
            let w = c.word(i).unwrap();
            for gram in grams(w.ids) {
                assert!(c.matching(gram).any(|n| n == i))
            }
        }
        let allowed: HashSet<_> = src.split_whitespace().take(200).collect();
        let mut selector = crate::adaptive::Selector::new(c, 1234);
        selector.limit = 200;
        assert!(
            selector
                .block(&crate::learner::Model::default(), 42, 50)
                .split_whitespace()
                .all(|w| allowed.contains(w))
        );
    }
}

#[test]
fn free_practice_reduces_the_spread_of_letter_exposures() {
    use crate::{
        adaptive::{Digits, Selector},
        learner::Model,
    };
    for (ru, src) in [
        (true, include_str!("../../../assets/corpus/source/ru.txt")),
        (false, include_str!("../../../assets/corpus/source/en.txt")),
    ] {
        let c = Corpus::parse(Data::Built(compile(src, ru).unwrap()), ru).unwrap();
        let mut selector = Selector::new(c, 8731);
        selector.limit = 12000;
        selector.mode = crate::Mode::Practice;
        let m = Model::default();
        let mut sample = |balanced| {
            let text = if balanced {
                selector.practice(&m, &[], ru, 300, Digits::Off)
            } else {
                selector.block(&m, 42, 300)
            };
            assert_eq!(text.split_whitespace().count(), 300);
            let bins: Vec<_> = alphabet(ru)
                .chars()
                .map(|ch| text.matches(ch).count() as f64)
                .collect();
            let mean = bins.iter().sum::<f64>() / bins.len() as f64;
            let variation = (bins.iter().map(|n| (n / mean - 1.).powi(2)).sum::<f64>()
                / bins.len() as f64)
                .sqrt();
            println!("ru={ru} balanced={balanced} variation={variation:.3}");
            variation
        };
        let balanced = sample(true);
        assert!(balanced < sample(false));
    }
}
