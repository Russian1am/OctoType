use octotype_core::adaptive::Digits;
use octotype_core::{Mode, adaptive::Weights, full::FullText, race};
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(u32)]
pub enum Scroll {
    Line,
    Code,
    #[default]
    Static,
    Sentence,
}
pub const SCROLLS: [Scroll; 4] = [Scroll::Line, Scroll::Code, Scroll::Static, Scroll::Sentence];
use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf};
pub type Colors = std::collections::BTreeMap<String, String>;
#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub theme: usize,
    pub colors: Colors,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct DisplayOptions {
    pub scroll: Scroll,
    pub shape: u32,
    pub thickness: u8,
    pub opacity: u8,
    pub blink: bool,
    pub speed: u8,
    pub half: bool,
    pub visible: u8,
    pub pixels: u8,
}
impl Default for DisplayOptions {
    fn default() -> Self {
        Self {
            scroll: Scroll::Static,
            shape: 1,
            thickness: 4,
            opacity: 100,
            blink: false,
            speed: 1,
            half: false,
            visible: 5,
            pixels: 6,
        }
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
pub struct Rules {
    #[serde(default = "default_wpm")]
    pub opponent_wpm: u32,
    pub mode: usize,
    pub ru: bool,
    pub words: usize,
    pub seconds: u32,
    pub vocabulary: usize,
    #[serde(default)]
    pub digits: Digits,
    pub punctuation: bool,
    #[serde(default)]
    pub capitals: bool,
    #[serde(default)]
    pub full: FullText,
}
// The active mode uses the original top-level fields, so old settings and
// checkpoints keep working. Only inactive modes need a separate snapshot.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct TrainingSettings {
    pub ru: bool,
    #[serde(default)]
    digits: Digits,
    punctuation: bool,
    capitals: bool,
    keyboard: bool,
    half: bool,
    visible: u8,
    pixels: u8,
    vocabulary: usize,
    words: usize,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct ExamSettings {
    words: usize,
    vocabulary: usize,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub audio: crate::dictation::Settings,
    pub opponent_wpm: u32,
    pub race: Option<TrainingSettings>,
    pub ru: bool,
    pub english: bool,
    pub theme: usize,
    pub font: String,
    pub good: String,
    pub bad: String,
    pub keyboard: bool,
    pub metrics: bool,
    pub zen_metrics: bool,
    pub smooth: bool,
    pub full_sync: bool,
    pub raw_days: u32,
    pub weights: Weights,
    pub seed: u64,
    pub mode: usize,
    pub words: usize,
    pub seconds: u32,
    pub vocabulary: usize,
    #[serde(default)]
    pub digits: Digits,
    pub punctuation: bool,
    #[serde(default)]
    pub capitals: bool,
    #[serde(default)]
    pub full: FullText,
    pub remember_free: bool,
    pub colors: Colors,
    pub profiles: Vec<Profile>,
    pub active: Option<usize>,
    pub display: DisplayOptions,
    pub unfinished: Option<Rules>,
    pub practice: Option<TrainingSettings>,
    pub weak: Option<TrainingSettings>,
    pub rhythm: Option<TrainingSettings>,
    pub exam: Option<ExamSettings>,
}
fn default_wpm() -> u32 {
    race::DEFAULT_WPM
}
impl Default for Config {
    fn default() -> Self {
        Self {
            audio: Default::default(),
            opponent_wpm: default_wpm(),
            race: None,
            ru: true,
            english: true,
            theme: 5,
            font: "Monospace 30".into(),
            good: String::new(),
            bad: String::new(),
            keyboard: false,
            metrics: true,
            zen_metrics: true,
            digits: Digits::Off,
            smooth: true,
            full_sync: false,
            raw_days: 30,
            weights: Weights::default(),
            seed: 8731,
            mode: Mode::Practice as usize,
            words: 25,
            seconds: 0,
            vocabulary: 12000,
            punctuation: false,
            capitals: false,
            full: FullText::default(),
            remember_free: false,
            colors: Default::default(),
            display: Default::default(),
            profiles: Vec::new(),
            active: None,
            unfinished: None,
            practice: None,
            weak: None,
            rhythm: None,
            exam: None,
        }
    }
}
pub fn dir(kind: &str) -> PathBuf {
    if let Some(tmp) = TEMP.get() {
        return tmp.join(kind);
    }
    let home = PathBuf::from(env::var_os("HOME").expect("HOME"));
    env::var_os(format!("XDG_{kind}_HOME"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            home.join(match kind {
                "DATA" => ".local/share",
                "CONFIG" => ".config",
                "STATE" => ".local/state",
                _ => ".cache",
            })
        })
        .join("octotype")
}
/// One GUI owns the resume slot, even across language/profile changes.
/// Keep the descriptor open. Never unlink the inode while another process
/// might be acquiring the lock. The kernel releases it on crash or exit.
pub fn lock_training() -> crate::Result<fs::File> {
    let data = dir("DATA");
    fs::create_dir_all(&data)?;
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data.join("training.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => {
            Err("OctoType is already running with this database. Use the existing window.".into())
        }
        Err(fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

impl Config {
    pub fn load() -> crate::Result<Self> {
        for kind in ["DATA", "CONFIG", "STATE", "CACHE"] {
            fs::create_dir_all(dir(kind))?
        }
        let path = dir("CONFIG").join("config.toml");
        if TEMP.get().is_none() {
            migrate(&path)?;
        }
        if !path.exists() {
            let c = Self::default();
            c.save()?;
            return Ok(c);
        }
        let mut c: Self = toml::from_str(&fs::read_to_string(path)?)?;
        c.english = true;
        c.audio.normalize();
        c.opponent_wpm = c.opponent_wpm.clamp(race::MIN_WPM, race::MAX_WPM);
        c.mode = c.mode.min(Mode::Race as usize);
        c.words = c.words.clamp(1, 300);
        c.seconds = c.seconds.min(300);
        c.vocabulary = c.vocabulary.clamp(200, 25000);
        c.full.normalize();
        c.theme = c.theme.min(8);
        c.active = c.active.filter(|&i| i < c.profiles.len());
        for profile in &mut c.profiles {
            profile.theme = profile.theme.min(8);
        }
        let d = &mut c.display;
        d.visible = d.visible.clamp(1, 100);
        d.pixels = d.pixels.clamp(3, 12);
        d.thickness = d.thickness.clamp(1, 8);
        d.opacity = d.opacity.clamp(5, 100);
        d.speed = d.speed.clamp(1, 10);
        d.shape = d.shape.min(3);
        Ok(c)
    }
    pub fn save(&self) -> crate::Result<()> {
        let d = dir("CONFIG");
        let tmp = d.join(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, toml::to_string_pretty(self)?)?;
        fs::rename(tmp, d.join("config.toml"))?;
        Ok(())
    }
    pub fn t<'a>(&self, ru: &'a str, en: &'a str) -> &'a str {
        if self.english { en } else { ru }
    }
    pub fn select_mode(&mut self, mode: Mode) {
        // Seed training modes from a pre-split config before enforcing
        // exam rules. Later switches replace only the outgoing snapshot.
        let current = TrainingSettings {
            ru: self.ru,
            digits: self.digits,
            punctuation: self.punctuation,
            capitals: self.capitals,
            keyboard: self.keyboard,
            half: self.display.half,
            visible: self.display.visible,
            pixels: self.display.pixels,
            vocabulary: self.vocabulary,
            words: self.words,
        };
        if self.mode == Mode::Practice as usize || self.practice.is_none() {
            self.practice = Some(current);
        }
        if self.mode == Mode::Weak as usize || self.weak.is_none() {
            self.weak = Some(current);
        }
        if self.mode == Mode::Rhythm as usize || self.rhythm.is_none() {
            self.rhythm = Some(current);
        }
        if self.mode == Mode::Race as usize || self.race.is_none() {
            self.race = Some(current);
        }
        if self.mode == Mode::Exam as usize || self.exam.is_none() {
            self.exam = Some(ExamSettings {
                words: self.words,
                vocabulary: self.vocabulary,
            });
        }
        self.mode = mode as usize;
        let training = match mode {
            Mode::Practice => self.practice.take(),
            Mode::Weak => self.weak.take(),
            Mode::Rhythm => self.rhythm.take(),
            Mode::Race => self.race.take(),
            Mode::Exam => {
                let exam = self.exam.take().unwrap();
                self.words = exam.words.clamp(1, 300);
                self.vocabulary = exam.vocabulary.clamp(200, 25000);
                // Keep the current layout. An exam always uses ordinary
                // visible text with capitals and punctuation, without hints.
                self.digits = Digits::Off;
                self.punctuation = true;
                self.capitals = true;
                self.keyboard = false;
                self.display.half = false;
                None
            }
            _ => None,
        };
        if let Some(t) = training {
            self.ru = t.ru;
            self.digits = t.digits;
            self.punctuation = t.punctuation;
            self.capitals = t.capitals;
            self.keyboard = t.keyboard;
            self.display.half = t.half;
            self.display.visible = t.visible.clamp(1, 100);
            self.display.pixels = t.pixels.clamp(3, 12);
            self.vocabulary = t.vocabulary.clamp(200, 25000);
            self.words = t.words.clamp(1, 300);
        }
    }

    pub fn timed(&self) -> bool {
        self.seconds > 0 && matches!(octotype_core::MODES[self.mode], Mode::Adaptive | Mode::Exam)
    }
    pub fn rules(&self) -> Rules {
        Rules {
            opponent_wpm: self.opponent_wpm,
            mode: self.mode,
            ru: self.ru,
            words: self.words,
            seconds: self.seconds,
            vocabulary: self.vocabulary,
            digits: self.digits,
            punctuation: self.punctuation,
            capitals: self.capitals,
            full: self.full,
        }
    }
    pub fn set_rules(&mut self, r: Rules) {
        self.opponent_wpm = r.opponent_wpm.clamp(race::MIN_WPM, race::MAX_WPM);
        self.mode = r.mode.min(Mode::Race as usize);
        self.ru = r.ru;
        self.words = r.words.clamp(1, 300);
        self.seconds = r.seconds.min(300);
        self.vocabulary = r.vocabulary.clamp(200, 25000);
        self.digits = r.digits;
        self.punctuation = r.punctuation;
        self.capitals = r.capitals;
        self.full = r.full;
        self.full.normalize();
    }
    pub fn profile(&self) -> u8 {
        self.ru as u8 + 2 * (self.mode == 10) as u8
    }
}

static TEMP: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
pub struct Sandbox;
impl Drop for Sandbox {
    fn drop(&mut self) {
        if let Some(path) = TEMP.get() {
            let _ = fs::remove_dir_all(path);
        }
    }
}
pub fn isolate() -> crate::Result<Sandbox> {
    let path = env::temp_dir().join(format!("octotype-{}-{}", std::process::id(), crate::now()));
    fs::create_dir(&path)?;
    TEMP.set(path).expect("only one benchmark");
    Ok(Sandbox)
}

// Publish a complete copy on the same filesystem without replacing a newer installation.
fn migrate(path: &std::path::Path) -> crate::Result<()> {
    let data = dir("DATA");
    let database = data.join("octotype.db");
    // XDG directory prefixes in descending release order (0.6, then 0.2).
    // New files always win, even when an older installation is still present.
    for prefix in ["no", "vektor"] {
        let id = format!("{prefix}type");
        let source = data.with_file_name(&id).join(format!("{id}.db"));
        if !database.exists() && source.is_file() {
            let tmp = data.join(format!("import-{}.db", std::process::id()));
            octotype_storage::copy_legacy(&source, &tmp)?;
            let result = fs::hard_link(&tmp, &database);
            fs::remove_file(tmp)?;
            result?;
        }
        let source = dir("CONFIG").with_file_name(&id).join("config.toml");
        if !path.exists() && source.is_file() {
            let tmp = path.with_extension(format!("{}.import", std::process::id()));
            fs::copy(source, &tmp)?;
            let result = fs::hard_link(&tmp, path);
            fs::remove_file(tmp)?;
            result?;
        }
    }
    Ok(())
}

#[test]
fn legacy_config_keeps_rules_and_defaults_for_display_and_full_text() {
    let c: Config = toml::from_str(
        r#"
ru = false
vocabulary = 12000
[display]
half = true
visible = 7
[unfinished]
mode = 12
ru = true
words = 50
seconds = 0
vocabulary = 1000
punctuation = true
"#,
    )
    .unwrap();
    assert!(c.display.half);
    assert_eq!(c.display.visible, 7);
    assert_eq!(c.display.scroll, Scroll::Static);
    assert_eq!(c.unfinished.unwrap().full, FullText::default());
    let mut next = c.clone();
    next.full.toggle(2);
    next.display.scroll = Scroll::Sentence;
    let loaded: Config = toml::from_str(&toml::to_string(&next).unwrap()).unwrap();
    assert_eq!(loaded.rules(), next.rules());
    assert_eq!(loaded.display, next.display);
}

#[test]
fn mode_settings_survive_switches_and_restarts() {
    let mut c = Config {
        words: 13,
        ..Config::default()
    };
    c.select_mode(Mode::Practice);
    c.ru = false;
    c.keyboard = true;
    c.display.half = true;
    c.display.visible = 8;
    c.vocabulary = 500;
    c.select_mode(Mode::Weak);
    assert!(c.ru && !c.keyboard && !c.display.half);
    c.words = 42;
    c.capitals = true;
    c.select_mode(Mode::Exam);
    assert!(c.ru && c.capitals && c.punctuation);
    assert_eq!(c.words, 13);
    c.words = 16;
    c = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
    c.select_mode(Mode::Exam);
    c.select_mode(Mode::Practice);
    assert!(!c.ru && c.keyboard && c.display.half && !c.punctuation && !c.capitals);
    assert_eq!((c.display.visible, c.vocabulary), (8, 500));
    c.select_mode(Mode::Exam);
    assert!(!c.ru && !c.keyboard && !c.display.half && c.punctuation && c.capitals);
    assert_eq!(c.words, 16);
    c.select_mode(Mode::Weak);
    assert!(c.ru && c.capitals && !c.punctuation);
    assert_eq!((c.words, c.vocabulary), (42, 12000));
}

#[test]
fn legacy_exam_preferences_seed_training_before_exam_defaults() {
    let mut c: Config =
        toml::from_str("mode=15\nru=false\nkeyboard=true\n[display]\nhalf=true").unwrap();
    c.select_mode(Mode::Exam);
    assert!(c.punctuation && c.capitals && !c.keyboard && !c.display.half);
    for mode in [Mode::Weak, Mode::Practice, Mode::Rhythm, Mode::Race] {
        c.select_mode(mode);
        assert!(!c.ru && !c.punctuation && !c.capitals && c.keyboard && c.display.half);
    }
}

#[test]
fn fresh_defaults_and_independent_digits() {
    let mut c = Config::default();
    assert_eq!((c.font.as_str(), c.theme), ("Monospace 30", 5));
    assert!(c.metrics && c.zen_metrics && c.smooth && !c.display.blink);
    assert_eq!(
        (
            c.display.scroll,
            c.display.shape,
            c.display.thickness,
            c.display.opacity,
            c.display.speed
        ),
        (Scroll::Static, 1, 4, 100, 1)
    );
    c.digits = Digits::Only;
    c.select_mode(Mode::Weak);
    c.digits = Digits::Mixed;
    c.select_mode(Mode::Exam);
    assert_eq!(c.digits, Digits::Off);
    c.select_mode(Mode::Practice);
    assert_eq!(c.digits, Digits::Only);
    c.select_mode(Mode::Weak);
    assert_eq!(c.digits, Digits::Mixed);
    let old: Config = toml::from_str("font='Monospace 23'\n[display]\nshape=3").unwrap();
    assert_eq!(old.font, "Monospace 23");
    assert_eq!(old.display.shape, 3);
}
