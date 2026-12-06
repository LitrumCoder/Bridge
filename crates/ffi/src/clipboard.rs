//! Android clipboard adapter backed by an in-memory snapshot pushed from Kotlin
//! (`ClipboardManager`) and background rendering of remote offers.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use bridge_platform::{
    ClipChange, ClipFormat, Clipboard, ClipboardProvider, ClipboardSink, PlatformError,
};
use tracing::debug;

use crate::FfiNodeEvent;

const MAX_REMOTE_IMAGE_BYTES: usize = 8 * 1024 * 1024;

type EventEmitter = Arc<dyn Fn(FfiNodeEvent) + Send + Sync>;

pub(crate) struct AndroidClipboard {
    snapshot: Mutex<HashMap<ClipFormat, Vec<u8>>>,
    sink: Mutex<Option<Arc<dyn ClipboardSink>>>,
    emit: EventEmitter,
    generation: Arc<AtomicU64>,
}

impl AndroidClipboard {
    pub(crate) fn new(emit: EventEmitter) -> Self {
        Self {
            snapshot: Mutex::new(HashMap::new()),
            sink: Mutex::new(None),
            emit,
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub(crate) fn push_text(&self, text: String) {
        if text.is_empty() {
            return;
        }
        {
            let mut snap = self.snapshot.lock().unwrap_or_else(|p| p.into_inner());
            snap.clear();
            snap.insert(ClipFormat::TEXT, text.into_bytes());
        }
        self.notify(vec![ClipFormat::TEXT]);
    }

    pub(crate) fn push_image(&self, png: Vec<u8>) {
        if png.is_empty() {
            return;
        }
        {
            let mut snap = self.snapshot.lock().unwrap_or_else(|p| p.into_inner());
            snap.clear();
            snap.insert(ClipFormat::PNG, png);
        }
        self.notify(vec![ClipFormat::PNG]);
    }

    fn notify(&self, formats: Vec<ClipFormat>) {
        let sink = self.sink.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some(sink) = sink {
            sink.changed(ClipChange {
                formats,
                own: false,
                concealed: false,
            });
        }
    }
}

impl Clipboard for AndroidClipboard {
    fn start(&self, sink: Arc<dyn ClipboardSink>) -> Result<(), PlatformError> {
        *self.sink.lock().unwrap_or_else(|p| p.into_inner()) = Some(sink);
        Ok(())
    }

    fn read(&self, format: ClipFormat) -> Result<Option<Vec<u8>>, PlatformError> {
        Ok(self
            .snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&format)
            .cloned())
    }

    fn announce(
        &self,
        formats: &[ClipFormat],
        provider: Arc<dyn ClipboardProvider>,
    ) -> Result<(), PlatformError> {
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let current = self.generation.clone();
        let emit = self.emit.clone();
        let has_text = formats.contains(&ClipFormat::TEXT);
        let has_png = formats.contains(&ClipFormat::PNG);
        if !has_text && !has_png {
            return Ok(());
        }
        let spawned = std::thread::Builder::new()
            .name("bridge-android-clip".into())
            .spawn(move || {
                if has_text
                    && let Some(bytes) = provider.render(ClipFormat::TEXT)
                    && current.load(Ordering::Acquire) == generation
                    && let Ok(text) = String::from_utf8(bytes)
                {
                    emit(FfiNodeEvent::ClipboardText { text });
                }
                if has_png
                    && let Some(png) = provider.render(ClipFormat::PNG)
                    && png.len() <= MAX_REMOTE_IMAGE_BYTES
                    && current.load(Ordering::Acquire) == generation
                {
                    emit(FfiNodeEvent::ClipboardImage { png });
                }
            });
        if let Err(e) = spawned {
            debug!("cannot spawn android clipboard fetch thread: {e}");
        }
        Ok(())
    }

    fn stop(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        *self.sink.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}
