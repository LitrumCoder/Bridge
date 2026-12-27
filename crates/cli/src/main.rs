#![allow(clippy::print_stdout, clippy::print_stderr)]

mod license;
mod update;

use std::net::SocketAddr;
use std::process::ExitCode;

use bridge_ipc::{DiagnosticSeverity, IpcClient, PairTarget, Request, Response, default_endpoint};
use bridge_protocol::{DeviceId, PermissionId};
use clap::{Parser, Subcommand};
use qrcode::QrCode;
use qrcode::render::unicode::Dense1x2;
use serde_json::json;

#[derive(Parser)]
#[command(
    name = "bridge",
    version,
    about = "Command-line client of the Bridge daemon"
)]
struct Cli {
    /// IPC endpoint of the daemon (named pipe or socket path).
    #[arg(long, global = true)]
    ipc: Option<String>,
    /// Machine-readable output.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// This device and its connections.
    Status,
    /// Paired devices and whether they are connected.
    Devices,
    /// Devices announced on the local network.
    Nearby,
    /// Pair with another device, or show a code with --show.
    Pair {
        /// Show a code and a QR code on this device for two minutes.
        #[arg(long, conflicts_with_all = ["target", "uri", "pending", "accept", "decline"])]
        show: bool,
        /// Pair using a scanned or pasted `bridge://pair?...` link.
        #[arg(long, conflicts_with = "target")]
        uri: Option<String>,
        /// Request confirmation-based pairing without a 6-digit code (verify 8-char SAS on host).
        #[arg(long)]
        confirm: bool,
        /// List incoming confirmation-based pairing requests waiting for approval.
        #[arg(long, conflicts_with_all = ["target", "uri", "accept", "decline"])]
        pending: bool,
        /// Accept a pending incoming pairing request (fingerprint prefix or name).
        #[arg(long, conflicts_with_all = ["target", "uri", "decline"])]
        accept: Option<String>,
        /// Decline a pending incoming pairing request (fingerprint prefix or name).
        #[arg(long, conflicts_with_all = ["target", "uri", "accept"])]
        decline: Option<String>,
        /// Fingerprint prefix of a nearby device, or IP:PORT.
        target: Option<String>,
        /// The 6-digit code shown on the other device.
        code: Option<String>,
    },
    /// Forget a paired device.
    Unpair {
        device: String,
    },
    /// Show or change what a paired device may do to this one.
    Permissions {
        device: String,
        #[arg(long, value_parser = on_off)]
        input: Option<bool>,
        #[arg(long, value_parser = on_off)]
        files: Option<bool>,
        #[arg(long, value_parser = on_off)]
        clipboard: Option<bool>,
        #[arg(long, value_parser = on_off)]
        midi: Option<bool>,
    },
    /// Keep a connection to a paired device at a fixed address (manual add by IP).
    Connect {
        addr: SocketAddr,
        device_id: String,
    },
    /// Send files or folders to a paired device (name or fingerprint prefix).
    Send {
        device: String,
        #[arg(required = true)]
        paths: Vec<std::path::PathBuf>,
        /// Wait and show progress until the transfer ends.
        #[arg(long)]
        wait: bool,
    },
    /// File transfers in progress and recently finished.
    Transfers,
    /// Cancel a transfer (id prefix from `bridge transfers`).
    Cancel {
        id: String,
    },
    /// Accept an incoming transfer waiting for confirmation.
    Accept {
        id: String,
    },
    /// Decline an incoming transfer waiting for confirmation.
    Decline {
        id: String,
    },
    /// Recent daemon log entries.
    Logs {
        #[arg(long, default_value_t = 0)]
        since: u64,
    },
    /// Enable or disable daemon autostart on login.
    Autostart {
        #[arg(value_parser = on_off)]
        enabled: bool,
    },
    /// Pause: the cursor and the clipboard stop crossing; files and MIDI keep working.
    Pause,
    Resume,
    /// Leave the group: disconnect from every device until `rejoin`.
    Leave,
    Rejoin,
    /// Saved network profiles.
    Profiles,
    /// Remember or forget the current network as a profile.
    Profile {
        #[command(subcommand)]
        action: ProfileAction,
    },
    /// Manage the offline Bridge Pro / Team license and trial status.
    License {
        #[command(subcommand)]
        action: license::LicenseAction,
    },
    /// Run built-in Network Doctor diagnostics (interfaces, VPN, firewall, discovery, permissions).
    Diagnose {
        /// Attempt one-click Windows network profile & firewall auto-repair (triggers UAC).
        #[arg(long)]
        repair: bool,
    },
    /// Check for, download, or silently install Bridge release updates.
    Update {
        /// Check whether a newer Bridge release is available.
        #[arg(long)]
        check: bool,
        /// Download and verify the installer for this platform (supports HTTP Range resume).
        #[arg(long)]
        download: bool,
        /// Download, verify, and silently apply the update in place without uninstall wizards.
        #[arg(long)]
        install: bool,
        /// Release channel: stable or beta.
        #[arg(long, default_value = "stable")]
        channel: String,
        /// Optional output directory for downloaded installer.
        #[arg(long)]
        out: Option<std::path::PathBuf>,
        /// Optional custom manifest URL override.
        #[arg(long)]
        manifest_url: Option<String>,
    },
    /// Stop the daemon.
    Shutdown,
}

#[derive(Subcommand)]
enum ProfileAction {
    /// Remember the current network under NAME.
    Save {
        name: String,
        /// Rejoin automatically when this network comes back after leaving it.
        #[arg(long)]
        auto_join: bool,
    },
    Forget {
        name: String,
    },
}

fn on_off(s: &str) -> Result<bool, String> {
    match s {
        "on" | "true" | "yes" => Ok(true),
        "off" | "false" | "no" => Ok(false),
        _ => Err("expected on or off".into()),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bridge: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<(), String> {
    if let Command::Update {
        check: _,
        download,
        install,
        channel,
        out,
        manifest_url,
    } = cli.command
    {
        let channel = update::Channel::parse(&channel)?;
        return update::run_cli_update(update::UpdateOptions {
            download: download || install,
            install,
            channel,
            out_dir: out,
            manifest_url,
            as_json: cli.json,
        })
        .await;
    }

    let endpoint = cli.ipc.clone().unwrap_or_else(default_endpoint);
    let mut client = IpcClient::connect(&endpoint)
        .await
        .map_err(|e| format!("the daemon is not running ({endpoint}): {e}"))?;
    let mut call = async |req: Request| -> Result<Response, String> {
        match client.request(req).await.map_err(|e| e.to_string())? {
            Response::Error(e) => Err(e),
            other => Ok(other),
        }
    };

    let request = match cli.command {
        Command::Update { .. } => unreachable!(),
        Command::Diagnose { repair: true } => Request::RepairWindowsNetwork,
        Command::Diagnose { repair: false } => Request::DiagnoseNetwork,
        Command::Status => Request::Status,
        Command::Devices => Request::Devices,
        Command::Nearby => Request::Nearby,
        Command::Pair { show: true, .. } => Request::OpenPairing,
        Command::Pair { pending: true, .. } => Request::PendingPairingRequests,
        Command::Pair {
            accept: Some(device),
            ..
        } => Request::AcceptPairing { device },
        Command::Pair {
            decline: Some(device),
            ..
        } => Request::DeclinePairing { device },
        Command::Pair { uri: Some(uri), .. } => Request::Pair {
            target: PairTarget::Uri(uri),
            code: String::new(),
        },
        Command::Pair {
            target: Some(target),
            code,
            confirm,
            ..
        } => {
            let code = if confirm {
                String::new()
            } else {
                code.ok_or("enter the 6-digit code shown on the other device, or pass --confirm")?
            };
            let target = match target.parse::<SocketAddr>() {
                Ok(addr) => PairTarget::Address(addr),
                Err(_) => PairTarget::Nearby(target),
            };
            Request::Pair { target, code }
        }
        Command::Pair { .. } => Request::Nearby,
        Command::Unpair { device } => Request::Unpair { device },
        Command::Permissions {
            device,
            input,
            files,
            clipboard,
            midi,
        } => {
            let changes = [
                (PermissionId::INPUT, input),
                (PermissionId::FILES, files),
                (PermissionId::CLIPBOARD, clipboard),
                (PermissionId::MIDI, midi),
            ];
            if changes.iter().all(|(_, c)| c.is_none()) {
                let Response::Devices(list) = call(Request::Devices).await? else {
                    return Err("unexpected reply".into());
                };
                let d = list
                    .iter()
                    .find(|d| d.id.to_base32().starts_with(&device.to_lowercase()))
                    .ok_or("no paired device matches")?;
                return print_permissions(d.id, &d.granted, cli.json);
            }
            let Response::Devices(list) = call(Request::Devices).await? else {
                return Err("unexpected reply".into());
            };
            let d = list
                .iter()
                .find(|d| d.id.to_base32().starts_with(&device.to_lowercase()))
                .ok_or("no paired device matches")?;
            let mut granted: Vec<u16> = d.granted.clone();
            for (perm, change) in changes {
                match change {
                    Some(true) if !granted.contains(&perm.0) => granted.push(perm.0),
                    Some(false) => granted.retain(|g| *g != perm.0),
                    _ => {}
                }
            }
            Request::SetPermissions { device, granted }
        }
        Command::Connect { addr, device_id } => Request::Connect {
            addr,
            device: DeviceId::from_base32(&device_id).ok_or("invalid device id")?,
        },
        Command::License { action } => license::to_request(action),
        Command::Shutdown => Request::Shutdown,
        Command::Send {
            device,
            paths,
            wait,
        } => {
            let paths = paths
                .iter()
                .map(|p| {
                    std::fs::canonicalize(p)
                        .map(|p| p.to_string_lossy().into_owned())
                        .map_err(|e| format!("{}: {e}", p.display()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let Response::Transfer { id } = call(Request::Send { device, paths }).await? else {
                return Err("unexpected reply".into());
            };
            if !wait {
                return print_response(Response::Transfer { id }, cli.json);
            }
            loop {
                let Response::Transfers(list) = call(Request::Transfers).await? else {
                    return Err("unexpected reply".into());
                };
                let Some(t) = list.into_iter().find(|t| t.id == id) else {
                    return Err("the transfer disappeared".into());
                };
                if !cli.json {
                    eprint!(
                        "\r{:>6.1}%  {}  {}   ",
                        percent(&t),
                        t.state,
                        t.names.join(", ")
                    );
                }
                if t.state != "running" {
                    if !cli.json {
                        eprintln!();
                    }
                    let ok = t.state == "done";
                    print_response(Response::Transfers(vec![t]), cli.json)?;
                    return if ok {
                        Ok(())
                    } else {
                        Err("the transfer did not complete".into())
                    };
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
        Command::Transfers => Request::Transfers,
        Command::Pause => Request::Pause,
        Command::Resume => Request::Resume,
        Command::Leave => Request::Leave,
        Command::Rejoin => Request::Rejoin,
        Command::Profiles => Request::Profiles,
        Command::Profile {
            action: ProfileAction::Save { name, auto_join },
        } => Request::SaveProfile { name, auto_join },
        Command::Profile {
            action: ProfileAction::Forget { name },
        } => Request::ForgetProfile { name },
        Command::Cancel { id } => Request::CancelTransfer { id },
        Command::Accept { id } => Request::AcceptTransfer { id },
        Command::Decline { id } => Request::DeclineTransfer { id },
        Command::Logs { since } => Request::Logs { since },
        Command::Autostart { enabled } => {
            let Response::Settings(mut s) = call(Request::GetSettings).await? else {
                return Err("unexpected reply".into());
            };
            s.autostart = enabled;
            Request::UpdateSettings(s)
        }
    };
    let response = call(request).await?;
    print_response(response, cli.json)
}

fn percent(t: &bridge_ipc::TransferEntry) -> f64 {
    if t.bytes == 0 {
        100.0
    } else {
        t.done_bytes as f64 * 100.0 / t.bytes as f64
    }
}

fn permission_names(granted: &[u16]) -> Vec<&'static str> {
    [(1, "input"), (2, "files"), (3, "clipboard"), (4, "midi")]
        .into_iter()
        .filter(|(id, _)| granted.contains(id))
        .map(|(_, n)| n)
        .collect()
}

fn print_permissions(id: DeviceId, granted: &[u16], as_json: bool) -> Result<(), String> {
    let names = permission_names(granted);
    if as_json {
        println!("{}", json!({ "id": id.to_base32(), "granted": names }));
    } else {
        println!(
            "{}: {}",
            id.fingerprint(),
            if names.is_empty() {
                "nothing".into()
            } else {
                names.join(", ")
            }
        );
    }
    Ok(())
}

fn print_response(response: Response, as_json: bool) -> Result<(), String> {
    match response {
        Response::Error(e) => return Err(e),
        Response::Ok => {
            if as_json {
                println!("{}", json!({ "ok": true }));
            } else {
                println!("ok");
            }
        }
        Response::Transfer { id } => {
            if as_json {
                println!("{}", json!({ "transfer": id }));
            } else {
                println!(
                    "transfer {} started; `bridge transfers` shows progress",
                    &id[..8.min(id.len())]
                );
            }
        }
        Response::Midi(list) => {
            for m in &list {
                println!(
                    "{} port {} {}: {} events, {} late, transit {} µs + buffer {} µs",
                    m.device.fingerprint(),
                    m.port,
                    if m.to_instrument {
                        "→ instrument"
                    } else {
                        "→ apps"
                    },
                    m.events,
                    m.late,
                    m.min_transit_us,
                    m.buffer_us
                );
            }
        }
        Response::Events { next, events } => {
            if as_json {
                println!(
                    "{}",
                    json!({ "next": next, "events": format!("{events:?}") })
                );
            } else {
                for e in &events {
                    println!("{e:?}");
                }
            }
        }
        Response::Subscribed => println!("subscribed"),
        Response::Event(e) => println!("{e:?}"),
        Response::Logs { next, entries } => {
            if as_json {
                println!(
                    "{}",
                    json!({
                        "next": next,
                        "entries": entries.iter().map(|e| json!({
                            "seq": e.seq,
                            "timestamp_ms": e.timestamp_ms,
                            "level": e.level,
                            "target": e.target,
                            "message": e.message,
                        })).collect::<Vec<_>>()
                    })
                );
            } else {
                for e in &entries {
                    println!("[{}] {} {}: {}", e.seq, e.level, e.target, e.message);
                }
            }
        }
        Response::Settings(s) => {
            if as_json {
                println!(
                    "{}",
                    json!({
                        "autostart": s.autostart,
                        "hide_name": s.hide_name,
                        "download_dir": s.download_dir,
                        "confirm_incoming_files": s.confirm_incoming_files,
                        "swap_ctrl_cmd": s.swap_ctrl_cmd,
                        "midi_buffer_ms": s.midi_buffer_ms,
                        "midi_adaptive": s.midi_adaptive,
                        "midi_allowed_ports": s.midi_allowed_ports,
                    })
                );
            } else {
                println!(
                    "autostart={} hide_name={} confirm_incoming_files={} download_dir={}",
                    s.autostart, s.hide_name, s.confirm_incoming_files, s.download_dir
                );
            }
        }
        Response::Capabilities(c) => {
            if as_json {
                println!(
                    "{}",
                    json!({
                        "os": c.os,
                        "session": c.session,
                        "input_capture": c.input_capture,
                        "input_inject": c.input_inject,
                        "clipboard": c.clipboard,
                        "drag": c.drag,
                        "midi": c.midi,
                        "hotkey_fallback_needed": c.hotkey_fallback_needed,
                        "notes": c.notes,
                    })
                );
            } else {
                println!(
                    "{}/{} input={}/{} clipboard={} drag={} midi={}",
                    c.os, c.session, c.input_capture, c.input_inject, c.clipboard, c.drag, c.midi
                );
                for n in &c.notes {
                    println!("  note: {n}");
                }
            }
        }
        Response::MidiPorts(ports) => {
            for p in &ports {
                println!(
                    "{} ({}) shared={}",
                    p.name,
                    if p.is_input { "in" } else { "out" },
                    p.shared
                );
            }
        }
        Response::Profiles(list) => {
            if as_json {
                let v: Vec<_> = list
                    .iter()
                    .map(|p| json!({ "name": p.name, "networks": p.networks, "auto_join": p.auto_join, "current": p.current }))
                    .collect();
                println!("{}", serde_json::Value::Array(v));
            } else if list.is_empty() {
                println!(
                    "no network profiles; `bridge profile save <name>` remembers this network"
                );
            } else {
                for p in &list {
                    println!(
                        "{} {}  {} network(s){}",
                        if p.current { "*" } else { " " },
                        p.name,
                        p.networks,
                        if p.auto_join {
                            ", rejoins automatically"
                        } else {
                            ""
                        }
                    );
                }
            }
        }
        Response::Transfers(list) => {
            if as_json {
                let v: Vec<_> = list
                    .iter()
                    .map(|t| {
                        json!({
                            "id": t.id, "device": t.device.to_base32(), "outgoing": t.outgoing,
                            "items": t.items, "bytes": t.bytes, "done_bytes": t.done_bytes,
                            "state": t.state, "names": t.names,
                        })
                    })
                    .collect();
                println!("{}", serde_json::Value::Array(v));
            } else if list.is_empty() {
                println!("no transfers");
            } else {
                for t in &list {
                    println!(
                        "{}  {} {}  {:>6.1}%  {} items, {} bytes  {}  {}",
                        &t.id[..8.min(t.id.len())],
                        if t.outgoing { "→" } else { "←" },
                        t.device.fingerprint(),
                        percent(t),
                        t.items,
                        t.bytes,
                        t.state,
                        t.names.join(", ")
                    );
                }
            }
        }
        Response::Paired { device } => {
            if as_json {
                println!("{}", json!({ "paired": device.to_base32() }));
            } else {
                println!(
                    "paired with {} — the devices will now connect automatically",
                    device.fingerprint()
                );
            }
        }
        Response::PairingInvite {
            code,
            qr_uri,
            expires_secs,
        } => {
            if as_json {
                println!(
                    "{}",
                    json!({ "code": code, "uri": qr_uri, "expires_secs": expires_secs })
                );
            } else {
                let qr = QrCode::new(qr_uri.as_bytes())
                    .map(|c| {
                        c.render::<Dense1x2>()
                            .dark_color(Dense1x2::Light)
                            .light_color(Dense1x2::Dark)
                            .quiet_zone(true)
                            .build()
                    })
                    .unwrap_or_default();
                println!("{qr}");
                println!(
                    "Pairing code: {} {}",
                    &code[..3.min(code.len())],
                    &code[3.min(code.len())..]
                );
                println!("Link (for the phone or `bridge pair --uri`): {qr_uri}");
                println!("Valid for {expires_secs} s, for one device.");
            }
        }
        Response::Status(s) => {
            if as_json {
                let peers: Vec<_> = s
                    .peers
                    .iter()
                    .map(|p| {
                        json!({
                            "id": p.id.to_base32(),
                            "name": p.name,
                            "platform": p.platform.0,
                            "version": p.app_version,
                            "rtt_us": p.rtt_us,
                            "clock_offset_us": p.clock_offset_us,
                        })
                    })
                    .collect();
                let doc = json!({
                    "id": s.device_id.to_base32(),
                    "name": s.name,
                    "listen": s.listen.to_string(),
                    "state": format!("{:?}", s.state),
                    "peers": peers,
                });
                println!("{doc}");
            } else {
                println!("{} ({})", s.name, s.device_id.fingerprint());
                println!("  id:     {}", s.device_id.to_base32());
                println!("  listen: {}", s.listen);
                println!("  state:  {:?}", s.state);
                if s.peers.is_empty() {
                    println!("  no connected devices");
                }
                for p in &s.peers {
                    let rtt = p
                        .rtt_us
                        .map_or("-".to_owned(), |r| format!("{:.2} ms", r as f64 / 1000.0));
                    println!("  ↔ {} ({}) rtt {rtt}", p.name, p.id.fingerprint());
                }
            }
        }
        Response::Devices(devices) => {
            if as_json {
                let list: Vec<_> = devices
                    .iter()
                    .map(|d| {
                        json!({
                            "id": d.id.to_base32(),
                            "name": d.name,
                            "connected": d.connected,
                            "granted": permission_names(&d.granted),
                            "last_seen": d.last_seen,
                        })
                    })
                    .collect();
                println!("{}", serde_json::Value::from(list));
            } else if devices.is_empty() {
                println!(
                    "no paired devices — run `bridge pair --show` on one and `bridge pair` on the other"
                );
            } else {
                for d in devices {
                    let state = if d.connected { "connected" } else { "offline" };
                    let name = d.name.unwrap_or_else(|| "?".into());
                    let perms = permission_names(&d.granted).join(",");
                    println!("{} {name:<24} {state:<10} {perms}", d.id.fingerprint());
                }
            }
        }
        Response::License(status) => license::print_license(&status, as_json),
        Response::Nearby(list) => {
            if as_json {
                let list: Vec<_> = list
                    .iter()
                    .map(|d| {
                        json!({
                            "id": d.id.to_base32(),
                            "name": d.name,
                            "addrs": d.addrs.iter().map(ToString::to_string).collect::<Vec<_>>(),
                            "paired": d.paired,
                        })
                    })
                    .collect();
                println!("{}", serde_json::Value::from(list));
            } else if list.is_empty() {
                println!("no devices found on this network (try `bridge pair <IP:PORT> <CODE>`)");
            } else {
                for d in list {
                    let name = d.name.unwrap_or_else(|| "(hidden name)".into());
                    let tag = if d.paired { "paired" } else { "not paired" };
                    let addr = d.addrs.first().map(ToString::to_string).unwrap_or_default();
                    println!("{} {name:<24} {tag:<11} {addr}", d.id.fingerprint());
                }
            }
        }
        Response::ControlResult(r) => {
            if as_json {
                println!(
                    "{}",
                    json!({ "req_id": r.req_id, "ok": r.ok, "message": r.message })
                );
            } else if r.ok {
                println!("ok: {}", r.message);
            } else {
                return Err(r.message);
            }
        }
        Response::ClipboardHistory(entries) => {
            if as_json {
                let list: Vec<_> = entries
                    .iter()
                    .map(|e| {
                        json!({
                            "id": e.id,
                            "source": e.source.map(|d| d.to_base32()),
                            "source_name": e.source_name,
                            "timestamp_ms": e.timestamp_ms,
                            "text": e.text,
                        })
                    })
                    .collect();
                println!("{}", serde_json::Value::from(list));
            } else if entries.is_empty() {
                println!("clipboard history is empty");
            } else {
                for e in entries {
                    let preview = e.text.lines().next().unwrap_or("");
                    println!("#{} [{}] {preview}", e.id, e.source_name);
                }
            }
        }
        Response::NetworkDiagnosis(diag) => {
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&diag).map_err(|e| e.to_string())?
                );
            } else {
                println!("Bridge Network Doctor ({}/{})", diag.os, diag.session);
                println!(
                    "  Selected LAN IP: {}",
                    diag.selected_lan_ip.as_deref().unwrap_or("(none)")
                );
                if !diag.advertised_addrs.is_empty() {
                    println!("  Advertised:      {}", diag.advertised_addrs.join(", "));
                }
                println!("  Network profile: {:?}", diag.network_profile);
                println!(
                    "  VPN default rt:  {}{}",
                    if diag.vpn_default_route { "yes" } else { "no" },
                    if diag.vpn_adapter_names.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", diag.vpn_adapter_names.join(", "))
                    }
                );
                println!(
                    "  Discovery:       mDNS={}  UDP-beacon={} (port {})",
                    if diag.mdns_active { "on" } else { "off" },
                    if diag.udp_beacon_active { "on" } else { "off" },
                    diag.udp_beacon_port
                );
                if diag.firewall.checked {
                    println!(
                        "  Firewall:        bridged={}  UDP:47800={}  UDP:47801={}",
                        diag.firewall.bridged_rule_present,
                        diag.firewall.udp_47800_allowed,
                        diag.firewall.udp_47801_allowed
                    );
                }
                println!(
                    "  Permissions:     {} ({})",
                    if diag.platform_permissions_ok {
                        "ok"
                    } else {
                        "check"
                    },
                    diag.platform_permission_detail
                );
                if !diag.interfaces.is_empty() {
                    println!("  Interfaces:");
                    for iface in &diag.interfaces {
                        let mark = if iface.selected { "*" } else { " " };
                        let up = if iface.is_up { "up" } else { "down" };
                        println!(
                            "   {mark} {:<24} {:<20} {:<12} {up}",
                            iface.name, iface.ip, iface.kind
                        );
                    }
                }
                if diag.issues.is_empty() {
                    println!("  Issues:          none");
                } else {
                    println!("  Issues:");
                    for issue in &diag.issues {
                        let lvl = match issue.severity {
                            DiagnosticSeverity::Error => "ERROR",
                            DiagnosticSeverity::Warning => "WARN ",
                            DiagnosticSeverity::Info => "INFO ",
                        };
                        println!("   [{lvl}] {} ({})", issue.title, issue.code);
                        println!("          {}", issue.detail);
                        println!("          Fix: {}", issue.recommendation);
                    }
                    if diag.can_auto_repair_windows {
                        println!(
                            "  Tip: run `bridge diagnose --repair` to apply Windows auto-repair."
                        );
                    }
                }
            }
        }
        Response::RepairResult(res) => {
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&res).map_err(|e| e.to_string())?
                );
            } else {
                println!(
                    "Windows network repair: {} — {}",
                    if res.ok { "ok" } else { "failed" },
                    res.message
                );
                for action in &res.actions_taken {
                    println!("  - {action}");
                }
            }
        }
        Response::PendingPairingRequests(list) => {
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?
                );
            } else if list.is_empty() {
                println!("no pending pairing requests");
            } else {
                for r in list {
                    println!(
                        "{}  {:<24}  SAS={}  {}  {}",
                        r.fingerprint,
                        r.name,
                        r.sas,
                        r.platform,
                        r.addr.unwrap_or_default()
                    );
                }
            }
        }
    }
    Ok(())
}
