//! Opt-in in-memory ring buffer of recent shared clipboard text entries.
//!
//! Strictly excludes concealed/sensitive entries (e.g. from password managers),
//! empty strings, and oversized texts (> 64 KiB). Never persisted to disk.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use bridge_ipc::ClipboardHistoryEntry;
use bridge_protocol::DeviceId;

pub const MAX_ENTRIES: usize = 20;
pub const MAX_TEXT_BYTES: usize = 64 * 1024;

struct State {
    enabled: bool,
    next_id: u64,
    entries: VecDeque<ClipboardHistoryEntry>,
}

/// Thread-safe opt-in clipboard history buffer shared by the daemon and IPC handlers.
#[derive(Clone)]
pub struct ClipboardHistory {
    inner: Arc<Mutex<State>>,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self::new(false)
    }
}

impl ClipboardHistory {
    pub fn new(enabled: bool) -> Self {
        Self {
            inner: Arc::new(Mutex::new(State {
                enabled,
                next_id: 1,
                entries: VecDeque::with_capacity(MAX_ENTRIES),
            })),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.inner.lock().unwrap_or_else(|p| p.into_inner()).enabled
    }

    pub fn set_enabled(&self, enabled: bool) {
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        g.enabled = enabled;
        if !enabled {
            g.entries.clear();
        }
    }

    /// Records a text entry if history is enabled and the entry passes all safety filters:
    /// - `concealed` / `sensitive` MUST be `false`
    /// - non-empty and `<= 64 KiB`
    /// - consecutive identical entries are deduplicated (moved to newest)
    pub fn record(
        &self,
        text: &str,
        concealed: bool,
        source: Option<DeviceId>,
        source_name: impl Into<String>,
    ) -> Option<u64> {
        if concealed || text.is_empty() || text.len() > MAX_TEXT_BYTES {
            return None;
        }
        let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if !g.enabled {
            return None;
        }
        if let Some(front) = g.entries.front()
            && front.text == text
        {
            return Some(front.id);
        }
        let id = g.next_id;
        g.next_id += 1;
        let entry = ClipboardHistoryEntry {
            id,
            text: text.to_owned(),
            source,
            source_name: source_name.into(),
            timestamp_ms: unix_now_ms(),
        };
        g.entries.push_front(entry);
        while g.entries.len() > MAX_ENTRIES {
            g.entries.pop_back();
        }
        Some(id)
    }

    /// Returns stored entries, newest first.
    pub fn entries(&self) -> Vec<ClipboardHistoryEntry> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entries
            .iter()
            .cloned()
            .collect()
    }

    pub fn get(&self, id: u64) -> Option<ClipboardHistoryEntry> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entries
            .iter()
            .find(|e| e.id == id)
            .cloned()
    }

    pub fn clear(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entries
            .clear();
    }
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_by_default_and_clears_when_disabled() {
        let hist = ClipboardHistory::default();
        assert!(!hist.is_enabled());
        assert_eq!(hist.record("hello", false, None, "desk"), None);
        assert!(hist.entries().is_empty());

        hist.set_enabled(true);
        assert!(hist.record("hello", false, None, "desk").is_some());
        assert_eq!(hist.entries().len(), 1);

        hist.set_enabled(false);
        assert!(hist.entries().is_empty());
    }

    #[test]
    fn excludes_concealed_empty_and_oversized_entries() {
        let hist = ClipboardHistory::new(true);
        assert_eq!(hist.record("s3cr3t-pass", true, None, "desk"), None);
        assert_eq!(hist.record("", false, None, "desk"), None);
        let huge = "x".repeat(MAX_TEXT_BYTES + 1);
        assert_eq!(hist.record(&huge, false, None, "desk"), None);
        assert!(hist.entries().is_empty());

        let exact = "x".repeat(MAX_TEXT_BYTES);
        assert!(hist.record(&exact, false, None, "desk").is_some());
        assert_eq!(hist.entries().len(), 1);
    }

    #[test]
    fn ring_buffer_caps_at_20_dedups_and_supports_get_clear() {
        let hist = ClipboardHistory::new(true);
        let peer = DeviceId([7; 32]);
        for i in 0..25u32 {
            let id = hist
                .record(&format!("item-{i}"), false, Some(peer), "Laptop")
                .expect("recorded");
            // Consecutive duplicate returns same id without consuming a slot.
            assert_eq!(
                hist.record(&format!("item-{i}"), false, Some(peer), "Laptop"),
                Some(id)
            );
        }
        let all = hist.entries();
        assert_eq!(all.len(), MAX_ENTRIES);
        assert_eq!(all[0].text, "item-24");
        assert_eq!(all[MAX_ENTRIES - 1].text, "item-5");

        let found = hist.get(all[0].id).expect("get");
        assert_eq!(found.text, "item-24");
        assert_eq!(found.source, Some(peer));

        hist.clear();
        assert!(hist.entries().is_empty());
    }
}
