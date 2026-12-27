use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn is_video_ext(path: &Path) -> bool {
    match path.extension().and_then(|s| s.to_str()) {
        Some(ext) => matches!(
            ext.to_ascii_lowercase().as_str(),
            "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v"
        ),
        None => false,
    }
}

pub fn scan_inputs(inputs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in inputs {
        if p.is_dir() {
            if let Ok(rd) = fs::read_dir(p) {
                let mut entries: Vec<PathBuf> = rd
                    .filter_map(|e| e.ok().map(|x| x.path()))
                    .filter(|x| x.is_file() && is_video_ext(x))
                    .collect();
                entries.sort_by_key(|a| a.to_string_lossy().to_ascii_lowercase());
                out.extend(entries);
            }
        } else if p.is_file() {
            out.push(p.clone());
        }
    }
    out
}

pub struct Playlist {
    all_items: Vec<PathBuf>,
    order: Vec<usize>,
    cursor: usize,
    pub shuffle: bool,
    pub fav_only: bool,
    pub favorites: HashSet<PathBuf>,
    pub excluded: HashSet<PathBuf>,
}

pub fn rand_u64() -> u64 {
    let mut s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e3779b97f4a7c15)
        ^ ((std::process::id() as u64).rotate_left(17));
    s ^= s >> 12;
    s ^= s << 25;
    s ^= s >> 27;
    s.wrapping_mul(0x2545F4914F6CDD1D)
}

impl Playlist {
    pub fn new(
        items: Vec<PathBuf>,
        favorites: HashSet<PathBuf>,
        excluded: HashSet<PathBuf>,
        shuffle: bool,
        fav_only: bool,
        resume: Option<&Path>,
    ) -> Self {
        let mut pl = Self {
            all_items: items,
            order: Vec::new(),
            cursor: 0,
            shuffle,
            fav_only,
            favorites,
            excluded,
        };
        pl.rebuild_order(resume);
        pl
    }

    pub fn reload(&mut self, items: Vec<PathBuf>) {
        let cur = self.current().cloned();
        self.all_items = items;
        self.rebuild_order(cur.as_deref());
    }

    pub fn reload_keep(&mut self, items: Vec<PathBuf>, preferred: Option<&Path>) {
        let cur = self.current().cloned();
        let target = cur.as_deref().or(preferred);
        self.all_items = items;
        self.rebuild_order(target);
    }

    fn shuffle_vec(v: &mut [usize]) {
        let mut s = rand_u64();
        for i in (1..v.len()).rev() {
            // xorshift64*
            s ^= s >> 12;
            s ^= s << 25;
            s ^= s >> 27;
            let r = s.wrapping_mul(0x2545F4914F6CDD1D);
            let j = (r as usize) % (i + 1);
            v.swap(i, j);
        }
    }

    pub fn rebuild_order(&mut self, keep_path: Option<&Path>) {
        let mut indices: Vec<usize> = self
            .all_items
            .iter()
            .enumerate()
            .filter(|(_, p)| !self.excluded.contains(*p))
            .filter(|(_, p)| !self.fav_only || self.favorites.contains(*p))
            .map(|(i, _)| i)
            .collect();

        if indices.is_empty() && self.fav_only {
            indices = self
                .all_items
                .iter()
                .enumerate()
                .filter(|(_, p)| !self.excluded.contains(*p))
                .map(|(i, _)| i)
                .collect();
        }

        if self.shuffle && indices.len() > 1 {
            Self::shuffle_vec(&mut indices);
        }

        self.order = indices;
        self.cursor = 0;

        if let Some(target) = keep_path
            && let Some(pos) = self
                .order
                .iter()
                .position(|&i| self.all_items[i].as_path() == target)
        {
            self.cursor = pos;
        }
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn pos_1based(&self) -> usize {
        if self.order.is_empty() {
            0
        } else {
            self.cursor + 1
        }
    }

    pub fn current(&self) -> Option<&PathBuf> {
        self.order.get(self.cursor).map(|&i| &self.all_items[i])
    }

    pub fn path_at_1based(&self, idx: usize) -> Option<&PathBuf> {
        if idx == 0 {
            return None;
        }
        self.order.get(idx - 1).map(|&i| &self.all_items[i])
    }

    pub fn exclude_path(&mut self, p: &Path) -> bool {
        let cur = self.current().cloned();
        let was_cur = cur.as_deref() == Some(p);
        self.excluded.insert(p.to_path_buf());
        self.rebuild_order(if was_cur { None } else { cur.as_deref() });
        was_cur
    }

    pub fn include_match(&mut self, query: &str) -> Option<PathBuf> {
        let q = query.trim();
        if q.is_empty() {
            return None;
        }
        let ql = q.to_ascii_lowercase();
        let mut list: Vec<PathBuf> = self.excluded.iter().cloned().collect();
        list.sort();
        let found = if let Ok(n) = q.parse::<usize>()
            && n >= 1
            && n <= list.len()
        {
            Some(list[n - 1].clone())
        } else {
            list.into_iter().find(|p| {
                let s = p.to_string_lossy().to_ascii_lowercase();
                s == ql
                    || p.file_name()
                        .and_then(|f| f.to_str())
                        .map(|f| f.to_ascii_lowercase().contains(&ql))
                        .unwrap_or(false)
            })
        }?;
        self.excluded.remove(&found);
        let cur = self.current().cloned();
        self.rebuild_order(cur.as_deref());
        Some(found)
    }

    pub fn list_excluded_lines(&self) -> String {
        let mut list: Vec<&PathBuf> = self.excluded.iter().collect();
        list.sort();
        let mut out = String::new();
        for (i, p) in list.iter().enumerate() {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("?");
            out.push_str(&format!("E    {:>2}. {name}\n", i + 1));
        }
        if out.is_empty() {
            out.push_str("(no excluded videos)\n");
        }
        out
    }

    pub fn excluded_path_at_1based(&self, idx: usize) -> Option<PathBuf> {
        if idx == 0 {
            return None;
        }
        let mut list: Vec<&PathBuf> = self.excluded.iter().collect();
        list.sort();
        list.get(idx - 1).map(|p| (*p).clone())
    }

    pub fn cfps_map_string(&self, overrides: &std::collections::HashMap<PathBuf, f64>) -> String {
        let mut parts = Vec::new();
        for (pos, &i) in self.order.iter().enumerate() {
            if let Some(fps) = overrides.get(&self.all_items[i]) {
                parts.push(format!("{}:{fps:.0}", pos + 1));
            }
        }
        parts.join(",")
    }

    pub fn is_favorite(&self, p: &Path) -> bool {
        self.favorites.contains(p)
    }

    pub fn toggle_current_favorite(&mut self) -> Option<(PathBuf, bool)> {
        let cur = self.current()?.clone();
        let added = if self.favorites.contains(&cur) {
            self.favorites.remove(&cur);
            false
        } else {
            self.favorites.insert(cur.clone());
            true
        };
        if self.fav_only && !added {
            self.rebuild_order(None);
        }
        Some((cur, added))
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if self.shuffle == on {
            return;
        }
        let cur = self.current().cloned();
        self.shuffle = on;
        self.rebuild_order(cur.as_deref());
    }

    pub fn set_fav_only(&mut self, on: bool) -> bool {
        if on && !self.all_items.iter().any(|p| self.favorites.contains(p)) {
            return false;
        }
        let cur = self.current().cloned();
        self.fav_only = on;
        self.rebuild_order(cur.as_deref());
        true
    }

    pub fn next(&mut self) -> Option<&PathBuf> {
        if self.order.is_empty() {
            return None;
        }
        if self.cursor + 1 < self.order.len() {
            self.cursor += 1;
        } else {
            let last_idx = self.order[self.cursor];
            if self.shuffle && self.order.len() > 1 {
                Self::shuffle_vec(&mut self.order);
                if self.order[0] == last_idx {
                    let n = self.order.len();
                    self.order.swap(0, n - 1);
                }
            }
            self.cursor = 0;
        }
        self.current()
    }

    pub fn prev(&mut self) -> Option<&PathBuf> {
        if self.order.is_empty() {
            return None;
        }
        if self.cursor > 0 {
            self.cursor -= 1;
        } else {
            self.cursor = self.order.len() - 1;
        }
        self.current()
    }

    pub fn jump(&mut self, query: &str) -> Option<&PathBuf> {
        let q = query.trim();
        if q.is_empty() || self.order.is_empty() {
            return None;
        }
        if let Ok(n) = q.parse::<usize>()
            && n >= 1
            && n <= self.order.len()
        {
            self.cursor = n - 1;
            return self.current();
        }
        let ql = q.to_ascii_lowercase();
        if let Some(pos) = self.order.iter().position(|&i| {
            self.all_items[i]
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase().contains(&ql))
                .unwrap_or(false)
        }) {
            self.cursor = pos;
            return self.current();
        }
        None
    }

    pub fn list_lines(&self) -> String {
        let mut out = String::new();
        for (pos, &i) in self.order.iter().enumerate() {
            let p = &self.all_items[i];
            let mark = if pos == self.cursor { '>' } else { ' ' };
            let star = if self.favorites.contains(p) { "★" } else { " " };
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("?");
            out.push_str(&format!("{mark} {star} {:>2}. {name}\n", pos + 1));
        }
        if out.is_empty() {
            out.push_str("(empty playlist)\n");
        }
        out
    }

    pub fn search_lines(&self, query: &str) -> String {
        let ql = query.trim().to_ascii_lowercase();
        let mut out = String::new();
        for (pos, &i) in self.order.iter().enumerate() {
            let p = &self.all_items[i];
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("?");
            if ql.is_empty() || name.to_ascii_lowercase().contains(&ql) {
                let mark = if pos == self.cursor { '>' } else { ' ' };
                let star = if self.favorites.contains(p) { "★" } else { " " };
                out.push_str(&format!("{mark} {star} {:>2}. {name}\n", pos + 1));
            }
        }
        if out.is_empty() {
            out.push_str("(no matches)\n");
        }
        out
    }
}
