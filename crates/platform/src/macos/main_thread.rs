//! AppKit main-thread loop and dispatch helpers for `NSApplication` UI APIs
//! (drag edge panels, `NSDraggingSession`, and main-thread Carbon TIS calls).

use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSEvent, NSEventModifierFlags, NSEventType,
};
use objc2_core_foundation::{CFRunLoop, CFType, kCFRunLoopCommonModes};
use objc2_foundation::NSPoint;

use crate::PlatformError;

static APP_LOOP_ACTIVE: AtomicBool = AtomicBool::new(false);

pub(crate) fn app_loop_active() -> bool {
    APP_LOOP_ACTIVE.load(Ordering::Acquire)
}

fn stop_app_loop(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    app.stop(None);
    if let Some(ev) = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::ZERO,
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    ) {
        app.postEvent_atStart(&ev, true);
    }
}

/// Runs `NSApplication` (accessory policy, no Dock icon) on the calling main thread
/// while `worker` executes on a background thread. Returns `worker`'s result once it exits.
pub fn run_with_app_loop<F, T>(worker: F) -> T
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let Some(mtm) = MainThreadMarker::new() else {
        return worker();
    };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    APP_LOOP_ACTIVE.store(true, Ordering::Release);

    let handle = std::thread::Builder::new()
        .name("bridge-main".into())
        .spawn(move || {
            struct ExitGuard;
            impl Drop for ExitGuard {
                fn drop(&mut self) {
                    let _ = run_async_on_main(stop_app_loop);
                }
            }
            let _guard = ExitGuard;
            worker()
        })
        .unwrap_or_else(|e| panic!("failed to spawn bridge-main thread: {e}"));

    app.run();
    APP_LOOP_ACTIVE.store(false, Ordering::Release);

    match handle.join() {
        Ok(val) => val,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

/// Schedules `f` to run asynchronously on the AppKit main thread.
pub(crate) fn run_async_on_main<F>(f: F) -> Result<(), PlatformError>
where
    F: FnOnce(MainThreadMarker) + Send + 'static,
{
    if let Some(mtm) = MainThreadMarker::new() {
        f(mtm);
        return Ok(());
    }
    if !app_loop_active() {
        return Err(PlatformError::Os(
            "AppKit main run loop is not running".into(),
        ));
    }
    let rl = CFRunLoop::main()
        .ok_or_else(|| PlatformError::Os("main CFRunLoop is unavailable".into()))?;
    let slot = Arc::new(Mutex::new(Some(f)));
    let block = RcBlock::new(move || {
        if let Some(mtm) = MainThreadMarker::new()
            && let Some(cb) = slot.lock().ok().and_then(|mut g| g.take())
        {
            cb(mtm);
        }
    });
    // SAFETY: `kCFRunLoopCommonModes` is an immutable CoreFoundation static constant.
    let mode: Option<&CFType> = unsafe { kCFRunLoopCommonModes }.map(|m| unsafe {
        // SAFETY: `CFRunLoopMode` is a `CFString` / `CFType` subclass.
        let ptr: NonNull<CFType> = NonNull::from(m).cast();
        ptr.as_ref()
    });
    // SAFETY: `block` takes no arguments and is scheduled on the main CFRunLoop common modes.
    unsafe { rl.perform_block(mode, Some(&block)) };
    rl.wake_up();
    Ok(())
}

/// Runs `f` synchronously on the AppKit main thread, waiting for its result.
pub(crate) fn run_sync_on_main<F, T>(f: F) -> Result<T, PlatformError>
where
    F: FnOnce(MainThreadMarker) -> T + Send + 'static,
    T: Send + 'static,
{
    if let Some(mtm) = MainThreadMarker::new() {
        return Ok(f(mtm));
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    run_async_on_main(move |mtm| {
        let _ = tx.send(f(mtm));
    })?;
    rx.recv()
        .map_err(|_| PlatformError::Os("main-thread dispatch was cancelled".into()))
}
