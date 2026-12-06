//! macOS drag-and-drop across devices (ADR-0008):
//! - Outgoing (`MacDragSource`): 4 transparent non-activating `NSPanel` strips along the
//!   outer edges of the virtual desktop (`NSDraggingDestination`), plus a full-desktop hold
//!   panel that absorbs the local drop while a drag is crossing to a peer.
//! - Incoming (`MacDropTarget`): starts an AppKit `NSDraggingSession` under the cursor
//!   carrying lazy `NSFilePromiseProvider` items backed by `DropProgress`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSDragOperation, NSDraggingContext, NSDraggingDestination,
    NSDraggingInfo, NSDraggingItem, NSDraggingSession, NSDraggingSource, NSEvent,
    NSEventModifierFlags, NSEventType, NSFilePromiseProvider, NSFilePromiseProviderDelegate,
    NSImage, NSPanel, NSPasteboardTypeFileURL, NSPasteboardWriting, NSScreenSaverWindowLevel,
    NSView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{
    NSArray, NSError, NSOperationQueue, NSPoint, NSRect, NSSize, NSString, NSURL,
};

use super::main_thread::{run_async_on_main, run_sync_on_main};
use crate::{
    DragSink, DragSource, DropItem, DropProgress, DropSink, DropTarget, LocalScreen, PlatformError,
    ScreenInfo,
};

const EDGE_STRIP_PT: f64 = 2.0;
const PROMISE_WAIT_TIMEOUT: Duration = Duration::from_secs(300);

/// Copies a staged file or directory tree to the promised destination path.
pub(crate) fn copy_item_to_url(src: &Path, dst: &Path, is_dir: bool) -> std::io::Result<()> {
    if is_dir {
        copy_dir_recursive(src, dst)
    } else {
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(src, dst)?;
        Ok(())
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

pub(crate) type RectTuple = (f64, f64, f64, f64);

/// Computes `(edge_rects_4, full_desktop_rect)` in Cocoa bottom-left screen points from
/// CoreGraphics top-left `LocalScreen` geometries.
pub(crate) fn edge_panel_rects(screens: &[LocalScreen]) -> ([RectTuple; 4], RectTuple) {
    if screens.is_empty() {
        return (
            [
                (0.0, 0.0, EDGE_STRIP_PT, 800.0),
                (1280.0 - EDGE_STRIP_PT, 0.0, EDGE_STRIP_PT, 800.0),
                (0.0, 800.0 - EDGE_STRIP_PT, 1280.0, EDGE_STRIP_PT),
                (0.0, 0.0, 1280.0, EDGE_STRIP_PT),
            ],
            (0.0, 0.0, 1280.0, 800.0),
        );
    }
    let primary_h = screens
        .iter()
        .find(|s| s.origin_x == 0 && s.origin_y == 0)
        .unwrap_or(&screens[0])
        .px_h as f64;

    let min_x = screens
        .iter()
        .map(|s| s.origin_x as f64)
        .fold(f64::INFINITY, f64::min);
    let min_y = screens
        .iter()
        .map(|s| s.origin_y as f64)
        .fold(f64::INFINITY, f64::min);
    let max_x = screens
        .iter()
        .map(|s| (s.origin_x + s.px_w as i32) as f64)
        .fold(f64::NEG_INFINITY, f64::max);
    let max_y = screens
        .iter()
        .map(|s| (s.origin_y + s.px_h as i32) as f64)
        .fold(f64::NEG_INFINITY, f64::max);

    let total_w = (max_x - min_x).max(EDGE_STRIP_PT);
    let total_h = (max_y - min_y).max(EDGE_STRIP_PT);
    // Flip CG top-left box `(min_x, min_y, total_w, total_h)` into Cocoa bottom-left space.
    let cocoa_bottom = primary_h - max_y;
    let cocoa_top = primary_h - min_y;

    let left = (min_x, cocoa_bottom, EDGE_STRIP_PT, total_h);
    let right = (max_x - EDGE_STRIP_PT, cocoa_bottom, EDGE_STRIP_PT, total_h);
    let top = (min_x, cocoa_top - EDGE_STRIP_PT, total_w, EDGE_STRIP_PT);
    let bottom = (min_x, cocoa_bottom, total_w, EDGE_STRIP_PT);
    let full = (min_x, cocoa_bottom, total_w, total_h);
    ([left, right, top, bottom], full)
}

fn to_ns_rect(r: (f64, f64, f64, f64)) -> NSRect {
    NSRect::new(NSPoint::new(r.0, r.1), NSSize::new(r.2, r.3))
}

fn pasteboard_file_paths(sender: &ProtocolObject<dyn NSDraggingInfo>) -> Vec<PathBuf> {
    let pb = sender.draggingPasteboard();
    let Some(items) = pb.pasteboardItems() else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    // SAFETY: `NSPasteboardTypeFileURL` is an AppKit static `NSString`.
    let file_url_type = unsafe { NSPasteboardTypeFileURL };
    for item in items.iter() {
        let Some(url_str) = item.stringForType(file_url_type) else {
            continue;
        };
        let Some(url) = NSURL::URLWithString(&url_str) else {
            continue;
        };
        let Some(path) = url.path() else {
            continue;
        };
        paths.push(PathBuf::from(path.to_string()));
    }
    paths
}

struct EdgeViewIvars {
    sink: Arc<dyn DragSink>,
    holding: Arc<AtomicBool>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "BridgeDragEdgeView"]
    #[ivars = EdgeViewIvars]
    struct BridgeDragEdgeView;

    unsafe impl NSObjectProtocol for BridgeDragEdgeView {}

    unsafe impl NSDraggingDestination for BridgeDragEdgeView {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            let ivars = self.ivars();
            if ivars.holding.load(Ordering::Acquire) {
                return NSDragOperation::Copy;
            }
            let paths = pasteboard_file_paths(sender);
            if paths.is_empty() {
                return NSDragOperation::None;
            }
            ivars.sink.drag_entered(paths);
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingUpdated:))]
        fn dragging_updated(
            &self,
            _sender: &ProtocolObject<dyn NSDraggingInfo>,
        ) -> NSDragOperation {
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, _sender: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            let ivars = self.ivars();
            if !ivars.holding.load(Ordering::Acquire) {
                ivars.sink.drag_left();
            }
        }

        #[unsafe(method(prepareForDragOperation:))]
        fn prepare_for_drag(&self, _sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.ivars().holding.load(Ordering::Acquire)
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag(&self, _sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            // Only accept when holding across to a peer, swallowing the local drop silently.
            self.ivars().holding.load(Ordering::Acquire)
        }
    }
);

impl BridgeDragEdgeView {
    fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        sink: Arc<dyn DragSink>,
        holding: Arc<AtomicBool>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(EdgeViewIvars { sink, holding });
        // SAFETY: `NSView` designated initializer `initWithFrame:`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

fn create_overlay_panel(
    mtm: MainThreadMarker,
    rect: NSRect,
    sink: Arc<dyn DragSink>,
    holding: Arc<AtomicBool>,
) -> Retained<NSPanel> {
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    // Valid frame rect on main thread.
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        rect,
        style,
        NSBackingStoreType::Buffered,
        false,
    );
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setLevel(NSScreenSaverWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    panel.setIgnoresMouseEvents(false);

    let view = BridgeDragEdgeView::new(mtm, NSRect::new(NSPoint::ZERO, rect.size), sink, holding);
    // SAFETY: `NSPasteboardTypeFileURL` is an AppKit static `NSString`.
    let file_url = unsafe { NSPasteboardTypeFileURL };
    let dragged_types = NSArray::from_slice(&[file_url]);
    view.registerForDraggedTypes(&dragged_types);
    panel.setContentView(Some(&view));
    panel
}

struct DragPanels {
    edges: [Retained<NSPanel>; 4],
    hold: Retained<NSPanel>,
}

// SAFETY: Every creation, show, hide, and close operation on `DragPanels` is dispatched to
// the AppKit main thread via `run_sync_on_main` / `run_async_on_main`.
unsafe impl Send for DragPanels {}
// SAFETY: access is serialized by `Mutex` and mutated strictly on the AppKit main thread.
unsafe impl Sync for DragPanels {}

impl DragPanels {
    fn close_all(self, _mtm: MainThreadMarker) {
        for p in &self.edges {
            p.orderOut(None);
            p.close();
        }
        self.hold.orderOut(None);
        self.hold.close();
    }
}

pub struct MacDragSource {
    panels: Arc<Mutex<Option<DragPanels>>>,
    holding: Arc<AtomicBool>,
}

impl MacDragSource {
    pub fn new() -> Self {
        Self {
            panels: Arc::new(Mutex::new(None)),
            holding: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Default for MacDragSource {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MacDragSource {
    fn drop(&mut self) {
        self.stop();
    }
}

impl DragSource for MacDragSource {
    fn start(&self, sink: Arc<dyn DragSink>) -> Result<(), PlatformError> {
        self.stop();
        let screens = super::MacScreens.screens();
        let (edge_rects, full_rect) = edge_panel_rects(&screens);
        let holding = self.holding.clone();
        let panels = run_sync_on_main(move |mtm| {
            let e0 = create_overlay_panel(
                mtm,
                to_ns_rect(edge_rects[0]),
                sink.clone(),
                holding.clone(),
            );
            let e1 = create_overlay_panel(
                mtm,
                to_ns_rect(edge_rects[1]),
                sink.clone(),
                holding.clone(),
            );
            let e2 = create_overlay_panel(
                mtm,
                to_ns_rect(edge_rects[2]),
                sink.clone(),
                holding.clone(),
            );
            let e3 = create_overlay_panel(
                mtm,
                to_ns_rect(edge_rects[3]),
                sink.clone(),
                holding.clone(),
            );
            let hold = create_overlay_panel(mtm, to_ns_rect(full_rect), sink, holding);
            e0.orderFrontRegardless();
            e1.orderFrontRegardless();
            e2.orderFrontRegardless();
            e3.orderFrontRegardless();
            hold.orderOut(None);
            DragPanels {
                edges: [e0, e1, e2, e3],
                hold,
            }
        })?;
        *self.panels.lock().unwrap_or_else(|p| p.into_inner()) = Some(panels);
        Ok(())
    }

    fn hold(&self) {
        self.holding.store(true, Ordering::Release);
        let panels = self.panels.clone();
        let _ = run_async_on_main(move |_| {
            if let Some(ref p) = *panels.lock().unwrap_or_else(|e| e.into_inner()) {
                p.hold.orderFrontRegardless();
            }
        });
    }

    fn finish(&self) {
        self.holding.store(false, Ordering::Release);
        let panels = self.panels.clone();
        let _ = run_async_on_main(move |_| {
            if let Some(ref p) = *panels.lock().unwrap_or_else(|e| e.into_inner()) {
                p.hold.orderOut(None);
            }
        });
    }

    fn stop(&self) {
        self.holding.store(false, Ordering::Release);
        let taken = self.panels.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(panels) = taken {
            let _ = run_sync_on_main(move |mtm| panels.close_all(mtm));
        }
    }
}

struct PromiseDelegateIvars {
    item: DropItem,
    progress: Arc<dyn DropProgress>,
    queue: Retained<NSOperationQueue>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "BridgeFilePromiseDelegate"]
    #[ivars = PromiseDelegateIvars]
    struct BridgeFilePromiseDelegate;

    unsafe impl NSObjectProtocol for BridgeFilePromiseDelegate {}

    unsafe impl NSFilePromiseProviderDelegate for BridgeFilePromiseDelegate {
        #[unsafe(method_id(filePromiseProvider:fileNameForType:))]
        fn file_name_for_type(
            &self,
            _provider: &NSFilePromiseProvider,
            _file_type: &NSString,
        ) -> Retained<NSString> {
            let name = self
                .ivars()
                .item
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("bridge-item");
            NSString::from_str(name)
        }

        #[unsafe(method(filePromiseProvider:writePromiseToURL:completionHandler:))]
        fn write_promise_to_url(
            &self,
            _provider: &NSFilePromiseProvider,
            url: &NSURL,
            completion_handler: &block2::DynBlock<dyn Fn(*mut NSError)>,
        ) {
            let ivars = self.ivars();
            let domain = NSString::from_str("NSPOSIXErrorDomain");
            if !ivars.progress.wait_complete(PROMISE_WAIT_TIMEOUT) {
                let err = NSError::new(libc::ETIMEDOUT as _, &domain);
                completion_handler.call((Retained::as_ptr(&err).cast_mut(),));
                return;
            }
            let Some(dst_str) = url.path() else {
                let err = NSError::new(libc::EINVAL as _, &domain);
                completion_handler.call((Retained::as_ptr(&err).cast_mut(),));
                return;
            };
            let dst = PathBuf::from(dst_str.to_string());
            match copy_item_to_url(&ivars.item.path, &dst, ivars.item.is_dir) {
                Ok(()) => completion_handler.call((std::ptr::null_mut(),)),
                Err(e) => {
                    let code = e.raw_os_error().unwrap_or(libc::EIO) as _;
                    let err = NSError::new(code, &domain);
                    completion_handler.call((Retained::as_ptr(&err).cast_mut(),));
                }
            }
        }

        #[unsafe(method_id(operationQueueForFilePromiseProvider:))]
        fn operation_queue(&self, _provider: &NSFilePromiseProvider) -> Retained<NSOperationQueue> {
            self.ivars().queue.clone()
        }
    }
);

impl BridgeFilePromiseDelegate {
    fn new(
        item: DropItem,
        progress: Arc<dyn DropProgress>,
        queue: Retained<NSOperationQueue>,
    ) -> Retained<Self> {
        let this = Self::alloc().set_ivars(PromiseDelegateIvars {
            item,
            progress,
            queue,
        });
        // SAFETY: `NSObject` designated initializer `init`.
        unsafe { msg_send![super(this), init] }
    }
}

struct ActiveDropSession {
    _session: Retained<NSDraggingSession>,
    _source: Retained<BridgeDraggingSource>,
    _delegates: Vec<Retained<BridgeFilePromiseDelegate>>,
    _anchor: Retained<NSPanel>,
}

// SAFETY: created and torn down strictly on the AppKit main thread inside `run_sync_on_main` / `NSDraggingSource`.
unsafe impl Send for ActiveDropSession {}
// SAFETY: guarded by `Mutex`.
unsafe impl Sync for ActiveDropSession {}

struct DraggingSourceIvars {
    id: u64,
    sink: Arc<dyn DropSink>,
    reported: Cell<bool>,
    anchor: RefCell<Option<Retained<NSPanel>>>,
    registry: Arc<Mutex<HashMap<u64, ActiveDropSession>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BridgeDraggingSource"]
    #[ivars = DraggingSourceIvars]
    struct BridgeDraggingSource;

    unsafe impl NSObjectProtocol for BridgeDraggingSource {}

    unsafe impl NSDraggingSource for BridgeDraggingSource {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operation_mask(
            &self,
            _session: &NSDraggingSession,
            _context: NSDraggingContext,
        ) -> NSDragOperation {
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn session_ended(
            &self,
            _session: &NSDraggingSession,
            _screen_point: NSPoint,
            operation: NSDragOperation,
        ) {
            let ivars = self.ivars();
            if !ivars.reported.replace(true) {
                ivars.sink.dropped(operation != NSDragOperation::None);
            }
            if let Some(panel) = ivars.anchor.borrow_mut().take() {
                panel.orderOut(None);
                panel.close();
            }
            ivars
                .registry
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&ivars.id);
        }
    }
);

impl BridgeDraggingSource {
    fn new(
        mtm: MainThreadMarker,
        id: u64,
        sink: Arc<dyn DropSink>,
        anchor: Retained<NSPanel>,
        registry: Arc<Mutex<HashMap<u64, ActiveDropSession>>>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(DraggingSourceIvars {
            id,
            sink,
            reported: Cell::new(false),
            anchor: RefCell::new(Some(anchor)),
            registry,
        });
        // SAFETY: `NSObject` designated initializer `init`.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct MacDropTarget {
    next_id: AtomicU64,
    active: Arc<Mutex<HashMap<u64, ActiveDropSession>>>,
}

impl MacDropTarget {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            active: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl Default for MacDropTarget {
    fn default() -> Self {
        Self::new()
    }
}

impl DropTarget for MacDropTarget {
    fn begin(
        &self,
        items: Vec<DropItem>,
        progress: Arc<dyn DropProgress>,
        sink: Arc<dyn DropSink>,
    ) -> Result<(), PlatformError> {
        if items.is_empty() {
            sink.dropped(false);
            return Ok(());
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let active = self.active.clone();

        run_sync_on_main(move |mtm| {
            let queue = NSOperationQueue::new();
            let pos = NSEvent::mouseLocation();
            let rect = NSRect::new(
                NSPoint::new(pos.x - 1.0, pos.y - 1.0),
                NSSize::new(2.0, 2.0),
            );
            let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
            let anchor = NSPanel::initWithContentRect_styleMask_backing_defer(
                NSPanel::alloc(mtm),
                rect,
                style,
                NSBackingStoreType::Buffered,
                false,
            );
            anchor.setOpaque(false);
            anchor.setBackgroundColor(Some(&NSColor::clearColor()));
            anchor.setLevel(NSScreenSaverWindowLevel);
            anchor.orderFrontRegardless();

            let view = NSView::initWithFrame(
                NSView::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(2.0, 2.0)),
            );
            anchor.setContentView(Some(&view));

            let mut delegates = Vec::with_capacity(items.len());
            let mut dragging_items = Vec::with_capacity(items.len());
            let icon = NSImage::initWithSize(NSImage::alloc(), NSSize::new(32.0, 32.0));
            let icon_obj: &AnyObject = icon.as_ref();

            for item in items {
                let uti = NSString::from_str(if item.is_dir {
                    "public.folder"
                } else {
                    "public.data"
                });
                let delegate =
                    BridgeFilePromiseDelegate::new(item, progress.clone(), queue.clone());
                let proto: &ProtocolObject<dyn NSFilePromiseProviderDelegate> =
                    ProtocolObject::from_ref(&*delegate);
                let promise = NSFilePromiseProvider::initWithFileType_delegate(
                    NSFilePromiseProvider::alloc(),
                    &uti,
                    proto,
                );
                let writer: &ProtocolObject<dyn NSPasteboardWriting> =
                    ProtocolObject::from_ref(&*promise);
                let drag_item =
                    NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), writer);
                let frame = NSRect::new(NSPoint::ZERO, NSSize::new(32.0, 32.0));
                // SAFETY: `NSImage` is the documented contents object for `setDraggingFrame:contents:`.
                unsafe { drag_item.setDraggingFrame_contents(frame, Some(icon_obj)) };
                delegates.push(delegate);
                dragging_items.push(drag_item);
            }

            let Some(event) = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                NSEventType::LeftMouseDragged,
                NSPoint::new(1.0, 1.0),
                NSEventModifierFlags::empty(),
                0.0,
                anchor.windowNumber(),
                None,
                0,
                1,
                1.0,
            ) else {
                anchor.orderOut(None);
                anchor.close();
                sink.dropped(false);
                return Err(PlatformError::Os(
                    "failed to create synthetic drag NSEvent".into(),
                ));
            };

            let source = BridgeDraggingSource::new(mtm, id, sink, anchor.clone(), active.clone());
            let source_proto: &ProtocolObject<dyn NSDraggingSource> =
                ProtocolObject::from_ref(&*source);
            let drag_refs: Vec<&NSDraggingItem> = dragging_items.iter().map(|i| &**i).collect();
            let items_arr = NSArray::from_slice(&drag_refs);
            let session =
                view.beginDraggingSessionWithItems_event_source(&items_arr, &event, source_proto);

            active.lock().unwrap_or_else(|e| e.into_inner()).insert(
                id,
                ActiveDropSession {
                    _session: session,
                    _source: source,
                    _delegates: delegates,
                    _anchor: anchor,
                },
            );
            Ok(())
        })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_screen(id: u32, x: i32, y: i32, w: u32, h: u32) -> LocalScreen {
        LocalScreen {
            id,
            px_w: w,
            px_h: h,
            origin_x: x,
            origin_y: y,
            scale_permille: 2000,
            size_mm: None,
        }
    }

    #[test]
    fn edge_panel_rects_flip_cocoa_y_from_cg_bounds() {
        let screens = vec![
            test_screen(0, 0, 0, 1920, 1080),
            test_screen(1, 1920, -200, 1440, 900),
        ];
        let (edges, full) = edge_panel_rects(&screens);
        // Virtual CG span: x in [0, 3360], y in [-200, 1080] => height = 1280.
        // In Cocoa bottom-left relative to primary_h = 1080: bottom = 0, top = 1280.
        assert_eq!(full, (0.0, 0.0, 3360.0, 1280.0));
        assert_eq!(edges[0], (0.0, 0.0, 2.0, 1280.0));
        assert_eq!(edges[1], (3358.0, 0.0, 2.0, 1280.0));
        assert_eq!(edges[2], (0.0, 1278.0, 3360.0, 2.0));
        assert_eq!(edges[3], (0.0, 0.0, 3360.0, 2.0));
    }

    #[test]
    fn copy_item_to_url_copies_file_and_nested_directory() {
        let base = std::env::temp_dir().join(format!("bridge-mac-dnd-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src_dir = base.join("src/folder");
        std::fs::create_dir_all(src_dir.join("sub")).unwrap();
        std::fs::write(src_dir.join("a.txt"), b"alpha").unwrap();
        std::fs::write(src_dir.join("sub/b.bin"), b"beta").unwrap();

        let dst_dir = base.join("dst/folder");
        copy_item_to_url(&src_dir, &dst_dir, true).unwrap();
        assert_eq!(std::fs::read(dst_dir.join("a.txt")).unwrap(), b"alpha");
        assert_eq!(std::fs::read(dst_dir.join("sub/b.bin")).unwrap(), b"beta");

        let single_dst = base.join("dst/single/a.txt");
        copy_item_to_url(&src_dir.join("a.txt"), &single_dst, false).unwrap();
        assert_eq!(std::fs::read(&single_dst).unwrap(), b"alpha");
        let _ = std::fs::remove_dir_all(&base);
    }
}
