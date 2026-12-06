//! Native Wayland clipboard via `ext_data_control_manager_v1` (with fallback to
//! `zwlr_data_control_manager_v1`). Speaks the Wayland wire protocol directly over
//! `UnixStream` + `SCM_RIGHTS` file descriptors so no C Wayland libraries are required.

use std::collections::{HashMap, VecDeque};
use std::io::Read as _;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::clipfmt::{decode_path_lines, decode_uri_list, encode_path_lines, encode_uri_list};
use crate::{ClipChange, ClipFormat, Clipboard, ClipboardProvider, ClipboardSink, PlatformError};

const OWN_SENTINEL_MIME: &str = "application/x-bridge-own";
const CONCEALED_MIME: &str = "x-kde-passwordManagerHint";
const READ_LIMIT: usize = 256 * 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(15);

fn os(e: impl std::fmt::Display) -> PlatformError {
    PlatformError::Os(e.to_string())
}

fn mime_for(fmt: ClipFormat) -> Option<&'static str> {
    match fmt {
        ClipFormat::TEXT => Some("text/plain;charset=utf-8"),
        ClipFormat::HTML => Some("text/html"),
        ClipFormat::RTF => Some("text/rtf"),
        ClipFormat::PNG => Some("image/png"),
        ClipFormat::FILES => Some("text/uri-list"),
        _ => None,
    }
}

fn extra_mimes_for(fmt: ClipFormat) -> &'static [&'static str] {
    match fmt {
        ClipFormat::TEXT => &["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"],
        ClipFormat::HTML => &["text/html"],
        ClipFormat::RTF => &["text/rtf", "application/rtf"],
        ClipFormat::PNG => &["image/png"],
        ClipFormat::FILES => &["text/uri-list"],
        _ => &[],
    }
}

fn format_of_mime(mime: &str) -> Option<ClipFormat> {
    match mime {
        "text/plain;charset=utf-8" | "text/plain" | "UTF8_STRING" | "TEXT" => {
            Some(ClipFormat::TEXT)
        }
        "text/html" => Some(ClipFormat::HTML),
        "text/rtf" | "application/rtf" => Some(ClipFormat::RTF),
        "image/png" => Some(ClipFormat::PNG),
        "text/uri-list" => Some(ClipFormat::FILES),
        _ => None,
    }
}

fn classify_mimes(mimes: &[String]) -> ClipChange {
    let mut formats = Vec::new();
    let mut own = false;
    let mut concealed = false;
    for m in mimes {
        if m == OWN_SENTINEL_MIME {
            own = true;
        }
        if m == CONCEALED_MIME {
            concealed = true;
        }
        if let Some(f) = format_of_mime(m)
            && !formats.contains(&f)
        {
            formats.push(f);
        }
    }
    ClipChange {
        formats,
        own,
        concealed,
    }
}

fn wl_put_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn wl_put_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    wl_put_u32(buf, (bytes.len() + 1) as u32);
    buf.extend_from_slice(bytes);
    buf.push(0);
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

fn wl_frame(obj: u32, opcode: u16, body: &[u8]) -> Vec<u8> {
    let size = 8 + body.len();
    let mut pkt = Vec::with_capacity(size);
    wl_put_u32(&mut pkt, obj);
    wl_put_u32(&mut pkt, ((size as u32) << 16) | u32::from(opcode));
    pkt.extend_from_slice(body);
    pkt
}

fn wl_take_u32(cur: &mut &[u8]) -> Option<u32> {
    let (head, rest) = cur.split_at_checked(4)?;
    *cur = rest;
    Some(u32::from_le_bytes(head.try_into().ok()?))
}

fn wl_take_str(cur: &mut &[u8]) -> Option<String> {
    let len = wl_take_u32(cur)? as usize;
    if len == 0 {
        return Some(String::new());
    }
    let padded = (len + 3) & !3;
    let (raw, rest) = cur.split_at_checked(padded)?;
    *cur = rest;
    let text_len = raw[..len].iter().position(|&b| b == 0).unwrap_or(len - 1);
    Some(String::from_utf8_lossy(&raw[..text_len]).into_owned())
}

#[repr(C)]
struct CmsgStorage {
    _align: [libc::cmsghdr; 0],
    buf: [u8; 64],
}

fn send_packet(sock: RawFd, pkt: &[u8], fd: Option<RawFd>) -> std::io::Result<()> {
    let mut iov = libc::iovec {
        iov_base: pkt.as_ptr().cast_mut().cast(),
        iov_len: pkt.len(),
    };
    let mut cmsg_store = CmsgStorage {
        _align: [],
        buf: [0u8; 64],
    };
    // SAFETY: `CmsgStorage` is zero-initialized and properly aligned for `cmsghdr`.
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    if let Some(send_fd) = fd {
        // SAFETY: `CMSG_SPACE` for one `RawFd` fits in `cmsg_store.buf` (64 bytes).
        unsafe {
            let needed = libc::CMSG_SPACE(std::mem::size_of::<RawFd>() as u32) as usize;
            msg.msg_control = cmsg_store.buf.as_mut_ptr().cast();
            msg.msg_controllen = needed as _;
            let cmsg = libc::CMSG_FIRSTHDR(&msg);
            if !cmsg.is_null() {
                (*cmsg).cmsg_level = libc::SOL_SOCKET;
                (*cmsg).cmsg_type = libc::SCM_RIGHTS;
                (*cmsg).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<RawFd>() as u32) as _;
                std::ptr::copy_nonoverlapping(
                    (&raw const send_fd).cast::<u8>(),
                    libc::CMSG_DATA(cmsg),
                    std::mem::size_of::<RawFd>(),
                );
            }
        }
    }
    // SAFETY: `msg` points to valid `pkt` iovec and optional aligned `SCM_RIGHTS` control buffer.
    let rc = unsafe { libc::sendmsg(sock, &msg, libc::MSG_NOSIGNAL) };
    if rc < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

struct SockReader {
    buf: Vec<u8>,
    fds: VecDeque<OwnedFd>,
}

impl SockReader {
    fn new() -> Self {
        Self {
            buf: Vec::with_capacity(4096),
            fds: VecDeque::new(),
        }
    }

    fn read_more(&mut self, sock: RawFd) -> std::io::Result<usize> {
        let mut chunk = [0u8; 4096];
        let mut iov = libc::iovec {
            iov_base: chunk.as_mut_ptr().cast(),
            iov_len: chunk.len(),
        };
        let mut cmsg_store = CmsgStorage {
            _align: [],
            buf: [0u8; 64],
        };
        // SAFETY: `msg` uses stack buffers living across `recvmsg`.
        let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = cmsg_store.buf.as_mut_ptr().cast();
        msg.msg_controllen = std::mem::size_of::<CmsgStorage>() as _;
        // SAFETY: valid socket fd and properly aligned control buffer.
        let n = unsafe { libc::recvmsg(sock, &mut msg, libc::MSG_CMSG_CLOEXEC) };
        if n < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let n = n as usize;
        if n > 0 {
            self.buf.extend_from_slice(&chunk[..n]);
        }
        // SAFETY: iterate ancillary headers populated by kernel in `cmsg_store`.
        unsafe {
            let mut cmsg = libc::CMSG_FIRSTHDR(&msg);
            while !cmsg.is_null() {
                if (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
                    let hdr_len = libc::CMSG_LEN(0) as usize;
                    let total_len = (*cmsg).cmsg_len as usize;
                    let fd_bytes = total_len.saturating_sub(hdr_len);
                    let count = fd_bytes / std::mem::size_of::<RawFd>();
                    let data = libc::CMSG_DATA(cmsg);
                    for i in 0..count {
                        let mut fd = -1i32;
                        std::ptr::copy_nonoverlapping(
                            data.add(i * std::mem::size_of::<RawFd>()),
                            (&raw mut fd).cast::<u8>(),
                            std::mem::size_of::<RawFd>(),
                        );
                        if fd >= 0 {
                            self.fds.push_back(OwnedFd::from_raw_fd(fd));
                        }
                    }
                }
                cmsg = libc::CMSG_NXTHDR(&msg, cmsg);
            }
        }
        Ok(n)
    }

    fn next_frame(&mut self) -> Option<(u32, u16, Vec<u8>)> {
        if self.buf.len() < 8 {
            return None;
        }
        let obj = u32::from_le_bytes(self.buf[0..4].try_into().ok()?);
        let word = u32::from_le_bytes(self.buf[4..8].try_into().ok()?);
        let size = (word >> 16) as usize;
        let opcode = (word & 0xFFFF) as u16;
        if size < 8 || self.buf.len() < size {
            return None;
        }
        let body = self.buf[8..size].to_vec();
        self.buf.drain(..size);
        Some((obj, opcode, body))
    }
}

fn connect_wayland_socket() -> Result<UnixStream, PlatformError> {
    let display = std::env::var_os("WAYLAND_DISPLAY")
        .ok_or_else(|| PlatformError::Unsupported("WAYLAND_DISPLAY is not set".into()))?;
    let disp_path = PathBuf::from(&display);
    let path = if disp_path.is_absolute() {
        disp_path
    } else {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .ok_or_else(|| PlatformError::Unsupported("XDG_RUNTIME_DIR is not set".into()))?;
        PathBuf::from(runtime).join(disp_path)
    };
    UnixStream::connect(&path)
        .map_err(|e| PlatformError::Unsupported(format!("wayland socket: {e}")))
}

enum Cmd {
    Read {
        format: ClipFormat,
        reply: SyncSender<Option<Vec<u8>>>,
    },
    Announce {
        formats: Vec<ClipFormat>,
        provider: Arc<dyn ClipboardProvider>,
    },
    Stop,
}

fn wakeup_pipe() -> Result<(OwnedFd, OwnedFd), PlatformError> {
    let mut fds = [-1i32; 2];
    // SAFETY: `fds` is a 2-element array for `pipe`.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        return Err(os("pipe failed"));
    }
    // SAFETY: `pipe` succeeded and initialized two valid fds.
    unsafe { Ok((OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1]))) }
}

fn write_all_fd(fd: OwnedFd, data: &[u8]) {
    let raw = fd.as_raw_fd();
    let mut off = 0;
    while off < data.len() {
        // SAFETY: `raw` is open pipe write end owned by `fd`.
        let n = unsafe { libc::write(raw, data[off..].as_ptr().cast(), data.len() - off) };
        if n <= 0 {
            break;
        }
        off += n as usize;
    }
}

fn read_all_pipe(read_fd: OwnedFd, format: ClipFormat) -> Option<Vec<u8>> {
    let mut file = std::fs::File::from(read_fd);
    let mut out = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() + n > READ_LIMIT {
                    return None;
                }
                out.extend_from_slice(&buf[..n]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    if format == ClipFormat::FILES {
        Some(encode_path_lines(&decode_uri_list(&out)))
    } else {
        Some(out)
    }
}

struct ClientState {
    stream: UnixStream,
    reader: SockReader,
    next_id: u32,
    device_id: u32,
    manager_id: u32,
    selection_offer: Option<(u32, Vec<String>)>,
    pending_offers: HashMap<u32, Vec<String>>,
    sources: HashMap<u32, Arc<dyn ClipboardProvider>>,
    current_source: Option<u32>,
    sink: Arc<dyn ClipboardSink>,
}

impl ClientState {
    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn send(&self, obj: u32, opcode: u16, body: &[u8], fd: Option<RawFd>) -> std::io::Result<()> {
        let pkt = wl_frame(obj, opcode, body);
        send_packet(self.stream.as_raw_fd(), &pkt, fd)
    }

    fn destroy_offer(&self, id: u32) {
        let _ = self.send(id, 1, &[], None);
    }

    fn handle_event(&mut self, obj: u32, opcode: u16, body: &[u8]) -> bool {
        let mut cur = body;
        if obj == 1 {
            // wl_display::error (0) or delete_id (1)
            if opcode == 0 {
                return false;
            }
            return true;
        }
        if obj == self.device_id {
            match opcode {
                0 => {
                    // data_offer(new_id)
                    if let Some(offer_id) = wl_take_u32(&mut cur) {
                        self.pending_offers.insert(offer_id, Vec::new());
                    }
                }
                1 => {
                    // selection(offer_id)
                    let offer_id = wl_take_u32(&mut cur).unwrap_or(0);
                    if let Some((old_id, _)) = self.selection_offer.take()
                        && old_id != offer_id
                    {
                        self.destroy_offer(old_id);
                    }
                    if offer_id == 0 {
                        self.sink.changed(ClipChange {
                            formats: Vec::new(),
                            own: false,
                            concealed: false,
                        });
                    } else {
                        let mimes = self.pending_offers.remove(&offer_id).unwrap_or_default();
                        let change = classify_mimes(&mimes);
                        self.selection_offer = Some((offer_id, mimes));
                        self.sink.changed(change);
                    }
                }
                3 => {
                    // primary_selection(offer_id) -> ignore and destroy offer
                    if let Some(offer_id) = wl_take_u32(&mut cur)
                        && offer_id != 0
                    {
                        self.pending_offers.remove(&offer_id);
                        self.destroy_offer(offer_id);
                    }
                }
                _ => {}
            }
            return true;
        }
        if let Some(mimes) = self.pending_offers.get_mut(&obj) {
            if opcode == 0
                && let Some(mime) = wl_take_str(&mut cur)
            {
                mimes.push(mime);
            }
            return true;
        }
        if let Some((sel_id, mimes)) = &mut self.selection_offer
            && *sel_id == obj
        {
            if opcode == 0
                && let Some(mime) = wl_take_str(&mut cur)
            {
                mimes.push(mime);
            }
            return true;
        }
        if let Some(provider) = self.sources.get(&obj).cloned() {
            match opcode {
                0 => {
                    // send(mime_type, fd)
                    let mime = wl_take_str(&mut cur).unwrap_or_default();
                    if let Some(fd) = self.reader.fds.pop_front()
                        && let Some(fmt) = format_of_mime(&mime)
                    {
                        let _ = std::thread::Builder::new()
                            .name("bridge-wl-send".into())
                            .spawn(move || {
                                if let Some(raw) = provider.render(fmt) {
                                    let data = if fmt == ClipFormat::FILES {
                                        encode_uri_list(&decode_path_lines(&raw))
                                    } else {
                                        raw
                                    };
                                    write_all_fd(fd, &data);
                                }
                            });
                    }
                }
                1 => {
                    // cancelled
                    self.sources.remove(&obj);
                    if self.current_source == Some(obj) {
                        self.current_source = None;
                    }
                    let _ = self.send(obj, 1, &[], None);
                }
                _ => {}
            }
        }
        true
    }

    fn handle_read(&mut self, format: ClipFormat, reply: SyncSender<Option<Vec<u8>>>) {
        let Some((offer_id, ref mimes)) = self.selection_offer else {
            let _ = reply.send(None);
            return;
        };
        let Some(mime) = extra_mimes_for(format)
            .iter()
            .copied()
            .find(|m| mimes.iter().any(|x| x == m))
        else {
            let _ = reply.send(None);
            return;
        };
        let Ok((r_fd, w_fd)) = wakeup_pipe() else {
            let _ = reply.send(None);
            return;
        };
        let mut body = Vec::new();
        wl_put_str(&mut body, mime);
        if self
            .send(offer_id, 0, &body, Some(w_fd.as_raw_fd()))
            .is_err()
        {
            let _ = reply.send(None);
            return;
        }
        drop(w_fd);
        let _ = std::thread::Builder::new()
            .name("bridge-wl-recv".into())
            .spawn(move || {
                let _ = reply.send(read_all_pipe(r_fd, format));
            });
    }

    fn handle_announce(&mut self, formats: &[ClipFormat], provider: Arc<dyn ClipboardProvider>) {
        if let Some(old) = self.current_source.take() {
            self.sources.remove(&old);
            let _ = self.send(old, 1, &[], None);
        }
        if formats.is_empty() {
            let mut body = Vec::new();
            wl_put_u32(&mut body, 0);
            let _ = self.send(self.device_id, 0, &body, None);
            return;
        }
        let source_id = self.alloc_id();
        let mut cbody = Vec::new();
        wl_put_u32(&mut cbody, source_id);
        if self.send(self.manager_id, 0, &cbody, None).is_err() {
            return;
        }
        let mut has_any = false;
        for &fmt in formats {
            for &mime in extra_mimes_for(fmt) {
                let mut mbody = Vec::new();
                wl_put_str(&mut mbody, mime);
                let _ = self.send(source_id, 0, &mbody, None);
                has_any = true;
            }
        }
        if !has_any {
            let _ = self.send(source_id, 1, &[], None);
            return;
        }
        let mut own_body = Vec::new();
        wl_put_str(&mut own_body, OWN_SENTINEL_MIME);
        let _ = self.send(source_id, 0, &own_body, None);

        let mut sbody = Vec::new();
        wl_put_u32(&mut sbody, source_id);
        let _ = self.send(self.device_id, 0, &sbody, None);
        self.sources.insert(source_id, provider);
        self.current_source = Some(source_id);
    }
}

fn handshake(stream: &UnixStream, reader: &mut SockReader) -> Result<(u32, u32), PlatformError> {
    let sock = stream.as_raw_fd();
    // wl_display(1).get_registry(2) + wl_display(1).sync(3)
    let mut reg_body = Vec::new();
    wl_put_u32(&mut reg_body, 2);
    send_packet(sock, &wl_frame(1, 1, &reg_body), None).map_err(os)?;
    let mut sync_body = Vec::new();
    wl_put_u32(&mut sync_body, 3);
    send_packet(sock, &wl_frame(1, 0, &sync_body), None).map_err(os)?;

    let mut seat_global: Option<(u32, u32)> = None;
    let mut ext_mgr: Option<(u32, u32)> = None;
    let mut wlr_mgr: Option<(u32, u32)> = None;
    let mut done_sync = false;
    while !done_sync {
        while let Some((obj, opcode, body)) = reader.next_frame() {
            let mut cur = body.as_slice();
            if obj == 1 && opcode == 0 {
                return Err(PlatformError::Unsupported("wayland display error".into()));
            }
            if obj == 2 && opcode == 0 {
                let (Some(name), Some(iface), Some(ver)) = (
                    wl_take_u32(&mut cur),
                    wl_take_str(&mut cur),
                    wl_take_u32(&mut cur),
                ) else {
                    continue;
                };
                match iface.as_str() {
                    "wl_seat" => seat_global = Some((name, ver.min(1))),
                    "ext_data_control_manager_v1" => ext_mgr = Some((name, ver.min(1))),
                    "zwlr_data_control_manager_v1" => wlr_mgr = Some((name, ver.min(1))),
                    _ => {}
                }
            } else if obj == 3 && opcode == 0 {
                done_sync = true;
                break;
            }
        }
        if !done_sync && reader.read_more(sock).map_err(os)? == 0 {
            return Err(PlatformError::Unsupported(
                "wayland compositor closed during handshake".into(),
            ));
        }
    }

    let (seat_name, seat_ver) = seat_global.ok_or_else(|| {
        PlatformError::Unsupported("wayland compositor advertised no wl_seat".into())
    })?;
    let (mgr_iface, (mgr_name, mgr_ver)) = if let Some(ext) = ext_mgr {
        ("ext_data_control_manager_v1", ext)
    } else if let Some(wlr) = wlr_mgr {
        ("zwlr_data_control_manager_v1", wlr)
    } else {
        return Err(PlatformError::Unsupported(
            "wayland compositor supports neither ext_data_control_manager_v1 nor zwlr_data_control_manager_v1"
                .into(),
        ));
    };

    let mut bind_seat = Vec::new();
    wl_put_u32(&mut bind_seat, seat_name);
    wl_put_str(&mut bind_seat, "wl_seat");
    wl_put_u32(&mut bind_seat, seat_ver);
    wl_put_u32(&mut bind_seat, 4);
    send_packet(sock, &wl_frame(2, 0, &bind_seat), None).map_err(os)?;

    let mut bind_mgr = Vec::new();
    wl_put_u32(&mut bind_mgr, mgr_name);
    wl_put_str(&mut bind_mgr, mgr_iface);
    wl_put_u32(&mut bind_mgr, mgr_ver);
    wl_put_u32(&mut bind_mgr, 5);
    send_packet(sock, &wl_frame(2, 0, &bind_mgr), None).map_err(os)?;

    // manager(5).get_data_device(6, seat=4) + sync(7)
    let mut dev_body = Vec::new();
    wl_put_u32(&mut dev_body, 6);
    wl_put_u32(&mut dev_body, 4);
    send_packet(sock, &wl_frame(5, 1, &dev_body), None).map_err(os)?;
    let mut sync2 = Vec::new();
    wl_put_u32(&mut sync2, 7);
    send_packet(sock, &wl_frame(1, 0, &sync2), None).map_err(os)?;

    let mut ready = false;
    while !ready {
        while let Some((obj, opcode, _body)) = reader.next_frame() {
            if obj == 1 && opcode == 0 {
                return Err(PlatformError::Unsupported(
                    "wayland rejected data-control device bind".into(),
                ));
            }
            if obj == 7 && opcode == 0 {
                ready = true;
                break;
            }
        }
        if !ready && reader.read_more(sock).map_err(os)? == 0 {
            return Err(PlatformError::Unsupported(
                "wayland closed before data device sync".into(),
            ));
        }
    }
    Ok((5, 6))
}

struct Worker {
    cmd_tx: Mutex<std::sync::mpsc::Sender<Cmd>>,
    wake_w: OwnedFd,
    handle: JoinHandle<()>,
}

struct ReadyConn {
    stream: UnixStream,
    reader: SockReader,
    manager_id: u32,
    device_id: u32,
}

pub struct WaylandClipboard {
    initial: Mutex<Option<ReadyConn>>,
    worker: Mutex<Option<Worker>>,
}

impl WaylandClipboard {
    pub fn new() -> Result<Self, PlatformError> {
        let stream = connect_wayland_socket()?;
        Self::from_stream(stream)
    }

    pub(crate) fn from_stream(stream: UnixStream) -> Result<Self, PlatformError> {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let mut reader = SockReader::new();
        let (manager_id, device_id) = handshake(&stream, &mut reader)?;
        Ok(Self {
            initial: Mutex::new(Some(ReadyConn {
                stream,
                reader,
                manager_id,
                device_id,
            })),
            worker: Mutex::new(None),
        })
    }

    fn send_cmd(&self, cmd: Cmd) -> Result<(), PlatformError> {
        let guard = self.worker.lock().unwrap_or_else(|p| p.into_inner());
        let Some(ref w) = *guard else {
            return Err(PlatformError::Os("Wayland clipboard is not running".into()));
        };
        w.cmd_tx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .send(cmd)
            .map_err(|_| PlatformError::Os("Wayland clipboard worker stopped".into()))?;
        let byte = [1u8; 1];
        // SAFETY: `wake_w` is an open pipe write end kept alive by `Worker`.
        unsafe {
            libc::write(w.wake_w.as_raw_fd(), byte.as_ptr().cast(), 1);
        }
        Ok(())
    }
}

impl Drop for WaylandClipboard {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_worker(mut state: ClientState, wake_r: OwnedFd, cmd_rx: std::sync::mpsc::Receiver<Cmd>) {
    let sock_fd = state.stream.as_raw_fd();
    let wake_fd = wake_r.as_raw_fd();
    loop {
        while let Some((obj, opcode, body)) = state.reader.next_frame() {
            if !state.handle_event(obj, opcode, &body) {
                return;
            }
        }
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                Cmd::Read { format, reply } => state.handle_read(format, reply),
                Cmd::Announce { formats, provider } => state.handle_announce(&formats, provider),
                Cmd::Stop => return,
            }
        }
        let mut fds = [
            libc::pollfd {
                fd: sock_fd,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: wake_fd,
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: `fds` has 2 initialized `pollfd` entries.
        let rc = unsafe { libc::poll(fds.as_mut_ptr(), 2, 1000) };
        if rc < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        if fds[1].revents & libc::POLLIN != 0 {
            let mut drain = [0u8; 64];
            // SAFETY: `wake_fd` is readable per `poll`.
            unsafe {
                libc::read(wake_fd, drain.as_mut_ptr().cast(), drain.len());
            }
        }
        if fds[0].revents & libc::POLLIN != 0 {
            match state.reader.read_more(sock_fd) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
        }
        if fds[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return;
        }
    }
}

impl Clipboard for WaylandClipboard {
    fn start(&self, sink: Arc<dyn ClipboardSink>) -> Result<(), PlatformError> {
        let mut wguard = self.worker.lock().unwrap_or_else(|p| p.into_inner());
        if wguard.is_some() {
            return Ok(());
        }
        let ready = if let Some(r) = self
            .initial
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            r
        } else {
            let stream = connect_wayland_socket()?;
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            let mut reader = SockReader::new();
            let (manager_id, device_id) = handshake(&stream, &mut reader)?;
            ReadyConn {
                stream,
                reader,
                manager_id,
                device_id,
            }
        };
        let (wake_r, wake_w) = wakeup_pipe()?;
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let state = ClientState {
            stream: ready.stream,
            reader: ready.reader,
            next_id: 8,
            device_id: ready.device_id,
            manager_id: ready.manager_id,
            selection_offer: None,
            pending_offers: HashMap::new(),
            sources: HashMap::new(),
            current_source: None,
            sink,
        };
        let handle = std::thread::Builder::new()
            .name("bridge-wl-clip".into())
            .spawn(move || run_worker(state, wake_r, cmd_rx))
            .map_err(os)?;
        *wguard = Some(Worker {
            cmd_tx: Mutex::new(cmd_tx),
            wake_w,
            handle,
        });
        Ok(())
    }

    fn read(&self, format: ClipFormat) -> Result<Option<Vec<u8>>, PlatformError> {
        let _ = mime_for(format);
        let (tx, rx) = sync_channel(1);
        self.send_cmd(Cmd::Read { format, reply: tx })?;
        Ok(rx.recv_timeout(IO_TIMEOUT).ok().flatten())
    }

    fn announce(
        &self,
        formats: &[ClipFormat],
        provider: Arc<dyn ClipboardProvider>,
    ) -> Result<(), PlatformError> {
        self.send_cmd(Cmd::Announce {
            formats: formats.to_vec(),
            provider,
        })
    }

    fn stop(&self) {
        if let Some(w) = self.worker.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = w
                .cmd_tx
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .send(Cmd::Stop);
            let byte = [1u8; 1];
            // SAFETY: `wake_w` is valid until `w` drops after `join()`.
            unsafe {
                libc::write(w.wake_w.as_raw_fd(), byte.as_ptr().cast(), 1);
            }
            let _ = w.handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestSink(Mutex<Vec<ClipChange>>);
    impl ClipboardSink for TestSink {
        fn changed(&self, change: ClipChange) {
            self.0.lock().unwrap().push(change);
        }
    }

    struct StaticProvider(&'static [u8]);
    impl ClipboardProvider for StaticProvider {
        fn render(&self, format: ClipFormat) -> Option<Vec<u8>> {
            (format == ClipFormat::TEXT).then(|| self.0.to_vec())
        }
    }

    #[test]
    fn wayland_data_control_mock_compositor_roundtrip() {
        let (client_sock, server_sock) = UnixStream::pair().unwrap();
        let server_fd = server_sock.as_raw_fd();

        let server_thread = std::thread::spawn(move || {
            let mut r = SockReader::new();
            // Wait get_registry(2) + sync(3)
            let mut got_sync = false;
            while !got_sync {
                r.read_more(server_fd).unwrap();
                while let Some((obj, op, _body)) = r.next_frame() {
                    if obj == 1 && op == 0 {
                        got_sync = true;
                    }
                }
            }
            // Advertise wl_seat(1) and ext_data_control_manager_v1(2), then callback(3).done.
            for (name, iface) in [(1u32, "wl_seat"), (2u32, "ext_data_control_manager_v1")] {
                let mut b = Vec::new();
                wl_put_u32(&mut b, name);
                wl_put_str(&mut b, iface);
                wl_put_u32(&mut b, 1);
                send_packet(server_fd, &wl_frame(2, 0, &b), None).unwrap();
            }
            let mut done = Vec::new();
            wl_put_u32(&mut done, 0);
            send_packet(server_fd, &wl_frame(3, 0, &done), None).unwrap();

            // Wait bind(seat=4), bind(mgr=5), get_data_device(6), sync(7)
            let mut ready = false;
            while !ready {
                r.read_more(server_fd).unwrap();
                while let Some((obj, op, _body)) = r.next_frame() {
                    if obj == 1 && op == 0 {
                        ready = true;
                    }
                }
            }
            send_packet(server_fd, &wl_frame(7, 0, &done), None).unwrap();

            // 1. Compositor pushes a foreign selection (offer 0xff000001) with TEXT + FILES.
            let offer1 = 0xFF00_0001u32;
            let mut doff = Vec::new();
            wl_put_u32(&mut doff, offer1);
            send_packet(server_fd, &wl_frame(6, 0, &doff), None).unwrap();
            for mime in ["text/plain;charset=utf-8", "text/uri-list"] {
                let mut m = Vec::new();
                wl_put_str(&mut m, mime);
                send_packet(server_fd, &wl_frame(offer1, 0, &m), None).unwrap();
            }
            send_packet(server_fd, &wl_frame(6, 1, &doff), None).unwrap();

            // Serve two `receive` requests on offer1.
            let mut served = 0;
            while served < 2 {
                r.read_more(server_fd).unwrap();
                while let Some((obj, op, body)) = r.next_frame() {
                    if obj == offer1 && op == 0 {
                        let mut cur = body.as_slice();
                        let mime = wl_take_str(&mut cur).unwrap();
                        let fd = r.fds.pop_front().unwrap();
                        let payload = if mime == "text/uri-list" {
                            b"file:///tmp/hello%20wl.txt\r\n".to_vec()
                        } else {
                            b"wayland text".to_vec()
                        };
                        write_all_fd(fd, &payload);
                        served += 1;
                    }
                }
            }

            // 2. Compositor pushes a concealed password offer (offer 0xff000002).
            let offer2 = 0xFF00_0002u32;
            let mut doff2 = Vec::new();
            wl_put_u32(&mut doff2, offer2);
            send_packet(server_fd, &wl_frame(6, 0, &doff2), None).unwrap();
            for mime in ["text/plain;charset=utf-8", CONCEALED_MIME] {
                let mut m = Vec::new();
                wl_put_str(&mut m, mime);
                send_packet(server_fd, &wl_frame(offer2, 0, &m), None).unwrap();
            }
            send_packet(server_fd, &wl_frame(6, 1, &doff2), None).unwrap();

            // 3. Wait for client `set_selection(source_id)` on device(6), then ask source for text.
            let mut source_id = None;
            while source_id.is_none() {
                r.read_more(server_fd).unwrap();
                while let Some((obj, op, body)) = r.next_frame() {
                    if obj == 6 && op == 0 {
                        let mut cur = body.as_slice();
                        source_id = wl_take_u32(&mut cur);
                    }
                }
            }
            let src = source_id.unwrap();
            let (pr, pw) = wakeup_pipe().unwrap();
            let mut sb = Vec::new();
            wl_put_str(&mut sb, "text/plain;charset=utf-8");
            send_packet(server_fd, &wl_frame(src, 0, &sb), Some(pw.as_raw_fd())).unwrap();
            drop(pw);
            let received = read_all_pipe(pr, ClipFormat::TEXT).unwrap();
            assert_eq!(received, b"lazy from remote");
            server_sock
        });

        let sink = Arc::new(TestSink(Mutex::new(Vec::new())));
        let clip = WaylandClipboard::from_stream(client_sock).unwrap();
        clip.start(sink.clone()).unwrap();

        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while sink.0.lock().unwrap().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            sink.0.lock().unwrap()[0],
            ClipChange {
                formats: vec![ClipFormat::TEXT, ClipFormat::FILES],
                own: false,
                concealed: false,
            }
        );
        assert_eq!(
            clip.read(ClipFormat::TEXT).unwrap().as_deref(),
            Some(b"wayland text".as_slice())
        );
        assert_eq!(
            clip.read(ClipFormat::FILES).unwrap().as_deref(),
            Some(b"/tmp/hello wl.txt".as_slice())
        );

        while sink.0.lock().unwrap().len() < 2 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(sink.0.lock().unwrap()[1].concealed);

        clip.announce(
            &[ClipFormat::TEXT],
            Arc::new(StaticProvider(b"lazy from remote")),
        )
        .unwrap();
        let _keep = server_thread.join().unwrap();
        clip.stop();
    }
}
