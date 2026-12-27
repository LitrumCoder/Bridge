//! The window shows what `bridged` reports and sends its commands; nothing is decided
//! here (ADR-0010). Closing the window hides it to the tray.

mod overlays;
mod updater;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use bridge_ipc::{
    IncomingPairRequest, IpcClient, NetworkDiagnosis, RepairResult, Request, Response, UiEvent,
    default_endpoint,
};
use qrcode::QrCode;
use qrcode::render::svg;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tokio::sync::Mutex;

#[derive(Default)]
struct Daemon(Mutex<Option<IpcClient>>);

impl Daemon {
    async fn connect(&self) -> Result<(), String> {
        let mut slot = self.0.lock().await;
        if slot.is_some() {
            return Ok(());
        }
        let ep = endpoint();
        match IpcClient::connect(&ep).await {
            Ok(c) => {
                *slot = Some(c);
                Ok(())
            }
            Err(first_err) => {
                if std::env::var_os("BRIDGE_NO_SPAWN").is_some() {
                    return Err(format!("daemon is not running: {first_err}"));
                }
                if let Err(spawn_err) = spawn_daemon(&ep) {
                    return Err(format!("daemon is not running ({spawn_err}): {first_err}"));
                }
                for _ in 0..15 {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    if let Ok(c) = IpcClient::connect(&ep).await {
                        *slot = Some(c);
                        return Ok(());
                    }
                }
                Err(format!("daemon is not running: {first_err}"))
            }
        }
    }

    async fn request(&self, request: Request) -> Result<Response, String> {
        self.connect().await?;
        let mut slot = self.0.lock().await;
        let Some(client) = slot.as_mut() else {
            return Err("daemon is not connected".into());
        };
        match client.request(request).await {
            Ok(r) => Ok(r),
            Err(e) => {
                *slot = None;
                Err(e.to_string())
            }
        }
    }
}

fn endpoint() -> String {
    std::env::var("BRIDGE_IPC").unwrap_or_else(|_| default_endpoint())
}

fn daemon_bin_name() -> &'static str {
    if cfg!(windows) {
        "bridged.exe"
    } else {
        "bridged"
    }
}

fn find_daemon_binary() -> Option<PathBuf> {
    let bin = daemon_bin_name();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(bin);
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(bin);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn spawn_daemon(ipc_endpoint: &str) -> Result<(), String> {
    let bin =
        find_daemon_binary().ok_or("bridged binary was not found next to the app or in PATH")?;
    let mut cmd = hidden_command(bin);
    cmd.args(["--ipc", ipc_endpoint]);
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn ipc(daemon: State<'_, Daemon>, request: serde_json::Value) -> Result<Response, String> {
    let request: Request = serde_json::from_value(request).map_err(|e| e.to_string())?;
    daemon.request(request).await
}

#[tauri::command]
async fn start_daemon(daemon: State<'_, Daemon>) -> Result<(), String> {
    daemon.connect().await
}

#[tauri::command]
fn qr_svg(text: String) -> Result<String, String> {
    let code = QrCode::new(text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(code
        .render::<svg::Color<'_>>()
        .min_dimensions(160, 160)
        .quiet_zone(true)
        .build())
}

fn render_ui_desktop(exe: &Path) -> String {
    let exec = exe.to_string_lossy();
    format!(
        "[Desktop Entry]\nType=Application\nName=Bridge\nExec=\"{exec}\"\nX-GNOME-Autostart-enabled=true\n"
    )
}

fn render_ui_plist(exe: &Path) -> String {
    let exec = exe
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>app.bridge.desktop</string>\n  <key>ProgramArguments</key>\n  <array>\n    <string>{exec}</string>\n  </array>\n  <key>RunAtLoad</key>\n  <true/>\n</dict>\n</plist>\n"
    )
}

#[cfg(windows)]
fn windows_reg_exe() -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join("reg.exe")
}

#[tauri::command]
async fn get_ui_autostart() -> bool {
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(windows)]
        {
            hidden_command(windows_reg_exe())
                .args([
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "BridgeApp",
                ])
                .status()
                .is_ok_and(|s| s.success())
        }
        #[cfg(target_os = "linux")]
        {
            let base = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
            base.is_some_and(|d| d.join("autostart").join("bridge-app.desktop").exists())
        }
        #[cfg(target_os = "macos")]
        {
            std::env::var_os("HOME").is_some_and(|h| {
                PathBuf::from(h)
                    .join("Library")
                    .join("LaunchAgents")
                    .join("app.bridge.desktop.plist")
                    .exists()
            })
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            false
        }
    })
    .await
    .unwrap_or(false)
}

#[tauri::command]
async fn set_ui_autostart(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(windows)]
        {
            let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
            let reg_exe = windows_reg_exe();
            let status = if enabled {
                let val = format!("\"{}\"", exe.display());
                hidden_command(&reg_exe)
                    .args([
                        "add",
                        key,
                        "/v",
                        "BridgeApp",
                        "/t",
                        "REG_SZ",
                        "/d",
                        &val,
                        "/f",
                    ])
                    .status()
            } else {
                hidden_command(&reg_exe)
                    .args(["delete", key, "/v", "BridgeApp", "/f"])
                    .status()
            }
            .map_err(|e| e.to_string())?;
            if !status.success() && enabled {
                return Err("reg add failed".into());
            }
            Ok(())
        }
        #[cfg(target_os = "linux")]
        {
            let base = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
                .ok_or("cannot determine XDG_CONFIG_HOME")?;
            let path = base.join("autostart").join("bridge-app.desktop");
            if enabled {
                if let Some(p) = path.parent() {
                    std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
                }
                std::fs::write(path, render_ui_desktop(&exe)).map_err(|e| e.to_string())
            } else {
                let _ = std::fs::remove_file(path);
                Ok(())
            }
        }
        #[cfg(target_os = "macos")]
        {
            let home = std::env::var_os("HOME").ok_or("cannot determine HOME")?;
            let path = PathBuf::from(home)
                .join("Library")
                .join("LaunchAgents")
                .join("app.bridge.desktop.plist");
            if enabled {
                if let Some(p) = path.parent() {
                    std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
                }
                std::fs::write(path, render_ui_plist(&exe)).map_err(|e| e.to_string())
            } else {
                let _ = std::fs::remove_file(path);
                Ok(())
            }
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            let _ = (exe, enabled);
            Err("autostart is unsupported on this OS".into())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn send(app: &AppHandle, request: Request) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = app.state::<Daemon>().request(request).await;
    });
}

fn event_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let ep = endpoint();
            match IpcClient::connect(&ep).await {
                Ok(client) => {
                    if let Ok(mut sub) = client.subscribe().await {
                        while let Ok(Some(ev)) = sub.next().await {
                            let _ = app.emit("bridge-event", &ev);
                            let label = match &ev {
                                UiEvent::Entered { device } | UiEvent::Shake { device } => {
                                    device.fingerprint()
                                }
                                _ => String::new(),
                            };
                            overlays::handle_event(&app, &ev, &label);
                            match &ev {
                                UiEvent::StateChanged(s) => {
                                    if let Some(tray) = app.tray_by_id("bridge") {
                                        let _ = tray.set_tooltip(Some(format!("Bridge ({s:?})")));
                                    }
                                }
                                UiEvent::IncomingTransfer { .. }
                                | UiEvent::IncomingPairingRequest(_) => {
                                    show(&app);
                                }
                                _ => {}
                            }
                        }
                    }
                }
                Err(_) => {
                    // Wait for UI or daemon startup; reconnect periodically.
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
}

fn tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Bridge", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "Pause", true, None::<&str>)?;
    let resume = MenuItem::with_id(app, "resume", "Resume", true, None::<&str>)?;
    let leave = MenuItem::with_id(app, "leave", "Disconnect", true, None::<&str>)?;
    let rejoin = MenuItem::with_id(app, "rejoin", "Rejoin", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit window", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[&open, &sep, &pause, &resume, &leave, &rejoin, &sep2, &quit],
    )?;
    TrayIconBuilder::with_id("bridge")
        .icon(app.default_window_icon().cloned().expect("bundle icon"))
        .tooltip("Bridge")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => show(app),
            "pause" => send(app, Request::Pause),
            "resume" => send(app, Request::Resume),
            "leave" => send(app, Request::Leave),
            "rejoin" => send(app, Request::Rejoin),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                show(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[tauri::command]
fn app_version(updater: State<'_, updater::Updater>) -> String {
    updater.current_version()
}

#[tauri::command]
fn get_update_status(updater: State<'_, updater::Updater>) -> updater::UpdateState {
    updater.status()
}

#[tauri::command]
async fn check_for_updates(
    app: AppHandle,
    updater: State<'_, updater::Updater>,
) -> Result<updater::UpdateState, String> {
    Ok(updater.check_and_download(Some(&app), false).await)
}

#[tauri::command]
async fn install_update(
    app: AppHandle,
    daemon: State<'_, Daemon>,
    updater: State<'_, updater::Updater>,
    silent: Option<bool>,
) -> Result<(), String> {
    let _ = tokio::time::timeout(
        Duration::from_millis(1500),
        daemon.request(Request::Shutdown),
    )
    .await;
    // Wait briefly for `bridged` sidecar to release its executable handle before NSIS/installer runs.
    let ep = endpoint();
    for _ in 0..10 {
        if IpcClient::connect(&ep).await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    updater.install_with_options(Some(&app), silent.unwrap_or(true))?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn get_auto_update(updater: State<'_, updater::Updater>) -> bool {
    updater.auto_update()
}

#[tauri::command]
fn set_auto_update(updater: State<'_, updater::Updater>, enabled: bool) -> Result<(), String> {
    updater.set_auto_update(enabled)
}

#[tauri::command]
fn get_update_channel(updater: State<'_, updater::Updater>) -> updater::UpdateChannel {
    updater.channel()
}

#[tauri::command]
fn set_update_channel(
    updater: State<'_, updater::Updater>,
    channel: updater::UpdateChannel,
) -> Result<(), String> {
    updater.set_channel(channel)
}

#[tauri::command]
fn get_skipped_version(updater: State<'_, updater::Updater>) -> Option<String> {
    updater.skip_version()
}

#[tauri::command]
fn skip_update_version(
    updater: State<'_, updater::Updater>,
    version: Option<String>,
) -> Result<(), String> {
    updater.set_skip_version(version)
}

#[tauri::command]
async fn diagnose_network(daemon: State<'_, Daemon>) -> Result<NetworkDiagnosis, String> {
    match daemon.request(Request::DiagnoseNetwork).await? {
        Response::NetworkDiagnosis(diag) => Ok(diag),
        Response::Error(e) => Err(e),
        _ => Err("unexpected reply from daemon".into()),
    }
}

#[tauri::command]
async fn repair_windows_network(daemon: State<'_, Daemon>) -> Result<RepairResult, String> {
    match daemon.request(Request::RepairWindowsNetwork).await? {
        Response::RepairResult(res) => Ok(res),
        Response::Error(e) => Err(e),
        _ => Err("unexpected reply from daemon".into()),
    }
}

#[tauri::command]
async fn pending_pairing_requests(
    daemon: State<'_, Daemon>,
) -> Result<Vec<IncomingPairRequest>, String> {
    match daemon.request(Request::PendingPairingRequests).await? {
        Response::PendingPairingRequests(list) => Ok(list),
        Response::Error(e) => Err(e),
        _ => Err("unexpected reply from daemon".into()),
    }
}

#[tauri::command]
async fn accept_pairing(daemon: State<'_, Daemon>, device: String) -> Result<(), String> {
    match daemon.request(Request::AcceptPairing { device }).await? {
        Response::Ok => Ok(()),
        Response::Error(e) => Err(e),
        _ => Err("unexpected reply from daemon".into()),
    }
}

#[tauri::command]
async fn decline_pairing(daemon: State<'_, Daemon>, device: String) -> Result<(), String> {
    match daemon.request(Request::DeclinePairing { device }).await? {
        Response::Ok => Ok(()),
        Response::Error(e) => Err(e),
        _ => Err("unexpected reply from daemon".into()),
    }
}

const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);
const UPDATE_INITIAL_BACKOFF: Duration = Duration::from_secs(5 * 60);

fn spawn_startup_update_check(app: AppHandle, updater: updater::Updater) {
    let disabled = std::env::var("BRIDGE_NO_AUTO_UPDATE")
        .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if disabled {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let mut backoff = UPDATE_INITIAL_BACKOFF;
        loop {
            let sleep_for = if updater.auto_update() {
                match updater.background_check(Some(&app)).await {
                    Ok(_) => {
                        backoff = UPDATE_INITIAL_BACKOFF;
                        UPDATE_CHECK_INTERVAL
                    }
                    Err(_) => {
                        let wait = backoff.min(UPDATE_CHECK_INTERVAL);
                        backoff = (backoff * 3).min(UPDATE_CHECK_INTERVAL);
                        wait
                    }
                }
            } else {
                UPDATE_CHECK_INTERVAL
            };
            tokio::time::sleep(sleep_for).await;
        }
    });
}

pub fn run() {
    let _ = (&render_ui_desktop, &render_ui_plist);
    let updater = updater::Updater::new();
    let startup_updater = updater.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_dialog::init())
        .manage(Daemon::default())
        .manage(updater)
        .invoke_handler(tauri::generate_handler![
            ipc,
            qr_svg,
            start_daemon,
            get_ui_autostart,
            set_ui_autostart,
            app_version,
            get_update_status,
            check_for_updates,
            install_update,
            get_auto_update,
            set_auto_update,
            get_update_channel,
            set_update_channel,
            get_skipped_version,
            skip_update_version,
            diagnose_network,
            repair_windows_network,
            pending_pairing_requests,
            accept_pairing,
            decline_pairing
        ])
        .setup(move |app| {
            tray(app.handle())?;
            event_loop(app.handle().clone());
            spawn_startup_update_check(app.handle().clone(), startup_updater);
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main"
                && let WindowEvent::CloseRequested { api, .. } = event
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("tauri runtime");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_qr_svg() {
        let svg = qr_svg("bridge://pair?c=123456".into()).unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("</svg>"));
    }

    #[test]
    fn endpoint_respects_override() {
        assert!(!endpoint().is_empty());
        assert!(daemon_bin_name().starts_with("bridged"));
        let _ = find_daemon_binary();
    }

    #[test]
    fn autostart_templates_are_valid() {
        let exe = Path::new("/opt/bridge/bridge-app");
        let desktop = render_ui_desktop(exe);
        assert!(desktop.contains("Exec=\"/opt/bridge/bridge-app\""));
        let plist = render_ui_plist(exe);
        assert!(plist.contains("<string>app.bridge.desktop</string>"));
    }
}
