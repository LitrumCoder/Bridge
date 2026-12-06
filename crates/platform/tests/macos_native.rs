//! Opt-in macOS platform smoke tests (`BRIDGE_MACOS_TESTS=1`).
//! Exercises non-interactive macOS subsystems on a live session / `macos-latest` runner:
//! CoreGraphics screens, Carbon TIS layout, Darwin sysctl network, `NSPasteboard`, and CoreMIDI.

#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::sync::Arc;
use std::time::Instant;

use bridge_platform::macos::MacScreens;
use bridge_platform::network::current_network;
use bridge_platform::{
    ClipFormat, ClipboardProvider, MidiSink, ScreenInfo, native_clipboard, native_drag, native_midi,
};

fn enabled() -> bool {
    std::env::var_os("BRIDGE_MACOS_TESTS").is_some()
}

struct StaticTextProvider(&'static [u8]);

impl ClipboardProvider for StaticTextProvider {
    fn render(&self, format: ClipFormat) -> Option<Vec<u8>> {
        (format == ClipFormat::TEXT).then(|| self.0.to_vec())
    }
}

struct NoopMidiSink;

impl MidiSink for NoopMidiSink {
    fn on_midi(&self, _at: Instant, _msg: &[u8]) {}
}

#[test]
fn screens_layout_network_and_drag_constructors_work() {
    if !enabled() {
        eprintln!("skipped: set BRIDGE_MACOS_TESTS=1");
        return;
    }
    let _screens = MacScreens.screens();
    let _layout = MacScreens.layout_tag();
    let _locks = MacScreens.locks();
    let _net = current_network();
    assert!(native_drag().is_ok());
}

#[test]
fn clipboard_announce_and_read_roundtrip() {
    if !enabled() {
        eprintln!("skipped: set BRIDGE_MACOS_TESTS=1");
        return;
    }
    const SAMPLE: &[u8] = b"bridge-macos-clip-test";
    let cb = native_clipboard().unwrap();
    cb.announce(&[ClipFormat::TEXT], Arc::new(StaticTextProvider(SAMPLE)))
        .unwrap();
    let got = cb.read(ClipFormat::TEXT).unwrap();
    assert_eq!(got.as_deref(), Some(SAMPLE));
    cb.stop();
}

#[test]
fn coremidi_virtual_ports_are_created_and_filtered() {
    if !enabled() {
        eprintln!("skipped: set BRIDGE_MACOS_TESTS=1");
        return;
    }
    let midi = native_midi().unwrap();
    let pid = std::process::id();
    let src_name = format!("Bridge Test In {pid}");
    let dst_name = format!("Bridge Test Out {pid}");
    let _out = midi.virtual_source(&src_name).unwrap();
    let _in = midi
        .virtual_destination(&dst_name, Arc::new(NoopMidiSink))
        .unwrap();
    assert!(!midi.outputs().contains(&src_name));
    assert!(!midi.inputs().contains(&dst_name));
}
