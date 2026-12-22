use crate::features::cache::models::CacheStats;
use std::time::{Duration, Instant};

pub(super) struct Timings {
    start: Option<Instant>,
    phases: Vec<(&'static str, Duration)>,
    cache_note: Option<String>,
}

impl Timings {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            start: enabled.then(Instant::now),
            phases: Vec::new(),
            cache_note: None,
        }
    }

    pub(super) fn measure<T>(&mut self, phase: &'static str, run: impl FnOnce() -> T) -> T {
        let start = self.start.map(|_| Instant::now());
        let result = run();
        if let Some(start) = start {
            self.phases.push((phase, start.elapsed()));
        }
        result
    }

    pub(super) fn record_cache(&mut self, stats: &CacheStats) {
        if self.start.is_some() {
            let hits = stats.stat_hits + stats.hash_hits;
            let mut note = format!(
                " cache_hits={hits} cache_misses={} snapshot={}",
                stats.misses,
                u8::from(stats.snapshot_hit)
            );
            if stats.native_hits > 0 || stats.native_misses > 0 {
                note.push_str(&format!(
                    " native_hits={} native_misses={}",
                    stats.native_hits, stats.native_misses
                ));
            }
            self.cache_note = Some(note);
        }
    }
}

impl Drop for Timings {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            let phases = self
                .phases
                .iter()
                .map(|(phase, elapsed)| format!("{phase}={}", elapsed.as_millis()))
                .collect::<Vec<_>>()
                .join(" ");
            let suffix = self.cache_note.as_deref().unwrap_or("");
            eprintln!(
                "Timings (ms): {phases} total={}{suffix}",
                start.elapsed().as_millis()
            );
        }
    }
}
