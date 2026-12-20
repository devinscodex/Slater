//! Page image cache for the window. Keeps rendered pages as GPU textures under a
//! memory budget, and hands back a blurrier version of a page at another scale
//! while the right one is still being drawn, so zooming or changing pages per row
//! never blanks the view.
//!
//! Invariant: an image used during the current frame is never evicted, so a frame
//! can always draw everything it asked for even when the budget is small.

use std::collections::HashMap;

use eframe::egui::TextureHandle;

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
pub struct Key {
    pub tab: u64,
    pub page: usize,
    /// Scale in hundredths of a pixel per point.
    pub scale: u32,
}

struct Entry {
    tex: TextureHandle,
    used: u64,
    bytes: usize,
}

pub struct Cache {
    map: HashMap<Key, Entry>,
    tick: u64,
    frame_start: u64,
    bytes: usize,
    budget: usize,
}

impl Cache {
    pub fn new(budget: usize) -> Cache {
        Cache { map: HashMap::new(), tick: 0, frame_start: 0, bytes: 0, budget }
    }

    /// Call once per frame, before any `get`.
    pub fn begin_frame(&mut self) {
        self.frame_start = self.tick + 1;
    }

    pub fn get(&mut self, key: Key) -> Option<TextureHandle> {
        self.tick += 1;
        let e = self.map.get_mut(&key)?;
        e.used = self.tick;
        Some(e.tex.clone())
    }

    /// The cached image of this page whose scale is closest to `scale`, if any.
    pub fn nearest(&mut self, tab: u64, page: usize, scale: u32) -> Option<TextureHandle> {
        self.tick += 1;
        let tick = self.tick;
        let dist = |s: u32| ((s as f32 / scale.max(1) as f32).ln()).abs();
        let best = self
            .map
            .iter_mut()
            .filter(|(k, _)| k.tab == tab && k.page == page)
            .min_by(|a, b| dist(a.0.scale).total_cmp(&dist(b.0.scale)))?;
        best.1.used = tick;
        Some(best.1.tex.clone())
    }

    pub fn put(&mut self, key: Key, tex: TextureHandle, bytes: usize) {
        self.tick += 1;
        if let Some(old) = self.map.insert(key, Entry { tex, used: self.tick, bytes }) {
            self.bytes -= old.bytes;
        }
        self.bytes += bytes;
        while self.bytes > self.budget {
            let victim = self.map.iter().filter(|(_, e)| e.used < self.frame_start).min_by_key(|(_, e)| e.used).map(|(k, _)| *k);
            let Some(k) = victim else { break };
            if let Some(e) = self.map.remove(&k) {
                self.bytes -= e.bytes;
            }
        }
    }

    pub fn drop_tab(&mut self, tab: u64) {
        let gone: Vec<Key> = self.map.keys().filter(|k| k.tab == tab).copied().collect();
        for k in gone {
            if let Some(e) = self.map.remove(&k) {
                self.bytes -= e.bytes;
            }
        }
    }

    /// Forget everything (dark pages was toggled).
    pub fn clear(&mut self) {
        self.map.clear();
        self.bytes = 0;
    }
}
