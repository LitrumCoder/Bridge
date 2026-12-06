//! Click-through overlay window for edge transition glow, shake cursor locator, and transfer progress.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bridge_ipc::UiEvent;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position, Size, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};

static OVERLAY_GEN: AtomicU64 = AtomicU64::new(0);

fn ensure_window(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(w) = app.get_webview_window("overlay") {
        return Some(w);
    }
    let w = WebviewWindowBuilder::new(
        app,
        "overlay",
        WebviewUrl::App("index.html?overlay=1".into()),
    )
    .title("Bridge Overlay")
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .visible_on_all_workspaces(true)
    .skip_taskbar(true)
    .focused(false)
    .visible(false)
    .inner_size(280.0, 280.0)
    .build()
    .ok()?;
    let _ = w.set_ignore_cursor_events(true);
    Some(w)
}

fn show_briefly(
    app: AppHandle,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    payload: serde_json::Value,
    ms: u64,
) {
    let gen_id = OVERLAY_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    tauri::async_runtime::spawn(async move {
        let Some(win) = ensure_window(&app) else {
            return;
        };
        let _ = win.set_ignore_cursor_events(true);
        let _ = win.set_size(Size::Physical(PhysicalSize::new(w, h)));
        let _ = win.set_position(Position::Physical(PhysicalPosition::new(x, y)));
        let _ = win.show();
        let _ = win.emit("bridge-overlay", payload);
        tokio::time::sleep(Duration::from_millis(ms)).await;
        if OVERLAY_GEN.load(Ordering::Acquire) == gen_id {
            let _ = win.hide();
        }
    });
}

fn primary_bounds(app: &AppHandle) -> (i32, i32, i32, i32) {
    if let Ok(Some(mon)) = app.primary_monitor() {
        let p = mon.position();
        let s = mon.size();
        return (p.x, p.y, s.width as i32, s.height as i32);
    }
    (0, 0, 1920, 1080)
}

pub(crate) fn handle_event(app: &AppHandle, ev: &UiEvent, label: &str) {
    let (mx, my, mw, mh) = primary_bounds(app);
    match ev {
        UiEvent::Entered { .. } => {
            let w = 240u32;
            let h = 56u32;
            let x = mx + (mw - w as i32) / 2;
            let y = my + 24;
            show_briefly(
                app.clone(),
                x,
                y,
                w,
                h,
                serde_json::json!({ "kind": "edge", "label": label }),
                650,
            );
        }
        UiEvent::Returned => {
            let w = 240u32;
            let h = 56u32;
            let x = mx + (mw - w as i32) / 2;
            let y = my + 24;
            show_briefly(
                app.clone(),
                x,
                y,
                w,
                h,
                serde_json::json!({ "kind": "edge", "label": "Local" }),
                450,
            );
        }
        UiEvent::Shake { .. } => {
            let w = 260u32;
            let h = 260u32;
            let x = mx + (mw - w as i32) / 2;
            let y = my + (mh - h as i32) / 2;
            show_briefly(
                app.clone(),
                x,
                y,
                w,
                h,
                serde_json::json!({ "kind": "shake", "label": label }),
                1600,
            );
        }
        UiEvent::TransferUpdated(t) if t.state == "running" && t.bytes > 0 => {
            let pct = ((t.done_bytes as f64 / t.bytes as f64) * 100.0).round() as u64;
            if let Some(win) = app.get_webview_window("overlay")
                && win.is_visible().unwrap_or(false)
            {
                let _ = win.emit(
                    "bridge-overlay",
                    serde_json::json!({
                        "kind": "progress",
                        "label": t.names.first().cloned().unwrap_or_default(),
                        "percent": pct,
                    }),
                );
            }
        }
        _ => {}
    }
}
