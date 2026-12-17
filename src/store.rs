//! Reading progress and settings, kept in one small text file inside the
//! app's private folder.

use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    RightToLeft,
    LeftToRight,
    Strip,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::RightToLeft => "Right to left",
            Mode::LeftToRight => "Left to right",
            Mode::Strip => "Long strip",
        }
    }

    pub fn next(self) -> Mode {
        match self {
            Mode::RightToLeft => Mode::LeftToRight,
            Mode::LeftToRight => Mode::Strip,
            Mode::Strip => Mode::RightToLeft,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Mode::RightToLeft => "rtl",
            Mode::LeftToRight => "ltr",
            Mode::Strip => "strip",
        }
    }

    fn parse(s: &str) -> Option<Mode> {
        [Mode::RightToLeft, Mode::LeftToRight, Mode::Strip].into_iter().find(|m| m.code() == s)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Progress {
    pub page: usize,
    pub total: usize,
    pub read: bool,
    /// Unix seconds of the last visit, 0 if never opened.
    pub time: u64,
}

pub struct Store {
    file: Option<PathBuf>,
    pub chapters: HashMap<String, Progress>,
    pub modes: HashMap<String, Mode>,
    pub default_mode: Mode,
    pub recent_first: bool,
    /// Library folder picked by the user (desktop only).
    pub folder: Option<PathBuf>,
    dirty: bool,
}

impl Store {
    pub fn load(file: Option<PathBuf>) -> Store {
        let mut s = Store {
            file,
            chapters: HashMap::new(),
            modes: HashMap::new(),
            default_mode: Mode::RightToLeft,
            recent_first: false,
            folder: None,
            dirty: false,
        };
        let text = s.file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            match f[..] {
                ["default", m] => s.default_mode = Mode::parse(m).unwrap_or(s.default_mode),
                ["recent", v] => s.recent_first = v == "1",
                ["folder", path] => s.folder = Some(path.into()),
                ["mode", m, key] => {
                    if let Some(m) = Mode::parse(m) {
                        s.modes.insert(key.into(), m);
                    }
                }
                ["ch", page, total, read, time, key] => {
                    let n = |v: &str| v.parse::<u64>().unwrap_or(0);
                    let p = Progress {
                        page: n(page) as usize,
                        total: n(total) as usize,
                        read: read == "1",
                        time: n(time),
                    };
                    s.chapters.insert(key.into(), p);
                }
                _ => {}
            }
        }
        s
    }

    pub fn progress(&self, key: &str) -> Progress {
        self.chapters.get(key).copied().unwrap_or_default()
    }

    pub fn set_progress(&mut self, key: &str, p: Progress) {
        if self.chapters.get(key) != Some(&p) {
            self.chapters.insert(key.into(), p);
            self.dirty = true;
        }
    }

    pub fn mode(&self, manga: &str) -> Mode {
        self.modes.get(manga).copied().unwrap_or(self.default_mode)
    }

    pub fn set_mode(&mut self, manga: &str, m: Mode) {
        self.modes.insert(manga.into(), m);
        self.dirty = true;
    }

    pub fn touch(&mut self) {
        self.dirty = true;
    }

    pub fn save(&mut self) {
        let Some(file) = self.file.as_ref().filter(|_| self.dirty) else { return };
        let mut out = format!("default\t{}\nrecent\t{}\n", self.default_mode.code(), self.recent_first as u8);
        let plain = |k: &str| !k.contains(['\t', '\n', '\r']);
        if let Some(f) = self.folder.as_ref().and_then(|f| f.to_str()).filter(|f| plain(f)) {
            out += &format!("folder\t{f}\n");
        }
        for (k, m) in self.modes.iter().filter(|(k, _)| plain(k)) {
            out += &format!("mode\t{}\t{k}\n", m.code());
        }
        for (k, p) in self.chapters.iter().filter(|(k, _)| plain(k)) {
            out += &format!("ch\t{}\t{}\t{}\t{}\t{k}\n", p.page, p.total, p.read as u8, p.time);
        }
        // Written aside first, so a crash cannot leave a half-written file.
        let tmp = file.with_extension("tmp");
        if std::fs::write(&tmp, out).and_then(|_| std::fs::rename(&tmp, file)).is_ok() {
            self.dirty = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("rustmanga-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("state.tsv");
        let mut s = Store::load(Some(file.clone()));
        let p = Progress { page: 4, total: 20, read: true, time: 99 };
        s.set_progress("/a/Розділ 1.cbz", p);
        s.set_mode("/a", Mode::Strip);
        s.recent_first = true;
        s.folder = Some("/книги/манга".into());
        s.save();
        let s = Store::load(Some(file.clone()));
        assert_eq!(s.progress("/a/Розділ 1.cbz"), p);
        assert_eq!((s.mode("/a"), s.mode("/b")), (Mode::Strip, Mode::RightToLeft));
        assert!(s.recent_first);
        assert_eq!(s.folder, Some("/книги/манга".into()));
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
