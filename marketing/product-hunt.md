# Bridge v0.2.0 — Product Hunt Launch Kit (EN)

Ready-to-paste copy for Product Hunt submission. Every metric below is measured in Bridge's automated benchmarks (`HANDOFF.md` / `benches/targets.toml`).

---

## Listing Fields

- **Name:** `Bridge`
- **Tagline (56 / 60 chars):** `One cursor, clipboard, files, MIDI & fleet deck over LAN`
- **Website:** `https://litrumcoder.github.io/Bridge/`
- **GitHub / Download:** `https://github.com/LitrumCoder/Bridge/releases/latest`
- **Pricing model:** `Free (2 devices forever) + 14-day Pro Trial + Offline Pro ($29)`
- **Topics (pick up to 3):** `Productivity`, `Developer Tools`, `Open Source` (or `Cross-platform`)

### Short Description (231 / 260 chars)

> Share one mouse, keyboard, clipboard, drag-and-drop files, network MIDI, and Fleet Control across Windows, macOS, Linux (X11/Wayland), and Android over direct mTLS QUIC. 72 µs median latency, VPN-safe discovery, zero cloud servers.

### Full Product Description

Bridge connects your PC, laptop, Linux workstation, and Android phone on your local network into one seamless desk — without a single cloud server, account, or subscription trap.

Built in Rust with a deterministic sans-IO core (>93% test coverage) and dual QUIC connections:
- **72 µs median input latency (p99: 119 µs):** Pointer motion travels over QUIC datagrams so Wi-Fi queues never make your cursor feel rubbery. Physical millimeter screen layout reads monitor EDID so your cursor crosses cleanly between a 27" 4K display and a 14" laptop.
- **LEDBAT + BLAKE3 file transfers:** Drag and drop multi-gigabyte files across screens over a separate delay-bounded QUIC bulk channel — p99 interactive ping stays at **15.7 ms** under load (vs **203 ms** on standard congestion control). Every transfer resumes cleanly via `.bridgepart` and verifies with BLAKE3.
- **Fleet Control & Wake-on-LAN:** Adjust volume, control media, lock/sleep screens, open URLs on another machine, or wake a sleeping PC via Wake-on-LAN — directly from desktop or your Android phone.
- **Works even with your VPN on:** Dual mDNS + UDP LAN Beacon (`47801`), VPN-safe interface classification (bypasses `xray`, WireGuard, Tailscale, WSL, Docker), Happy Eyeballs parallel dialing, 8-char SAS pairing confirmation, and a built-in Network Doctor with 1-click Windows firewall repair.
- **Password-safe clipboard & 3.18 ms network MIDI:** Automatically skips concealed password-manager entries (`ExcludeClipboardContentFromMonitorProcessing`, `ConcealedType`, `EXTRA_IS_SENSITIVE`), adds opt-in local clipboard history, and streams CoreMIDI / ALSA / loopMIDI with a 3 ms jitter buffer and note-off watchdog.
- **Honest pricing:** Free forever for 2 devices with all core features unlocked. Automatic 14-day Pro Trial (no account, no card). Pro & Team keys are offline Ed25519 tokens (`BRIDGE-PRO-...`) — zero DRM servers.

---

## First Maker Comment

Hey Product Hunt! I built **Bridge** because I kept running into the same three annoyances working across a Windows desktop, a MacBook, a Linux Wayland box, and an Android phone on the same desk:

1. **Mouse lag whenever a file moved over Wi-Fi.** Most LAN KVM tools multiplex everything over one TCP stream. The second you transfer a big archive, router bufferbloat turns your cursor into molasses. In Bridge, interactive input uses QUIC datagrams (`72 µs` median loopback, `119 µs` p99), while file transfers live on a second QUIC bulk connection controlled by a LEDBAT-style delay-bounded congestion controller (`15.7 ms` p99 ping under load vs `203 ms` standard).
2. **VPNs and corporate routers breaking LAN discovery.** Having WireGuard, Tailscale, or `xray` enabled used to break every mDNS tool on my desk. In v0.2.0, Bridge classifies interfaces to skip virtual TUN adapters, runs a fallback UDP LAN Beacon on port `47801`, dials all physical LAN IPs in parallel (Happy Eyeballs), and includes a built-in **Network Doctor** (`bridge diagnose`) with 1-click Windows firewall repair.
3. **Cloud accounts & DRM for a tool that only crosses 60 centimeters of air.** Bridge has zero cloud servers, zero telemetry, mutual TLS 1.3 with pinned SPKI fingerprints (paired via SPAKE2 6-digit code, QR, or 8-char SAS), and offline Ed25519 license keys.

**Fair pricing:** Bridge Free covers 2 devices forever with all core features (cursor, keyboard, clipboard, BLAKE3 files, basic MIDI). On first launch you automatically get a 14-day Pro Trial — no signup, no card — to try 3+ devices, Fleet Control (volume/media/lock/Open URL), Wake-on-LAN, opt-in clipboard history, and multi-port MIDI. After 14 days it softly steps down to Free without breaking your desk.

I'd love your feedback on edge cases (especially exotic Wayland compositors, multi-monitor mixed-DPI setups, and VPN split-tunnel configs). Ask me anything about the Rust sans-IO architecture, QUIC datagrams, or LEDBAT!

---

## Gallery Slide Captions (6 Slides)

1. **Slide 1 — Hero Overview:** `One cursor across Windows, macOS, Linux & Android — 72 µs QUIC latency, zero cloud.`
2. **Slide 2 — Fleet Control Deck (Day Sky):** `Control volume, media, lock/sleep, Open URL & Wake-on-LAN across every machine on your desk.`
3. **Slide 3 — Physical EDID Screen Layout:** `Millimeter-accurate monitor edges — no cursor jumps between a 27" 4K screen and a 14" laptop.`
4. **Slide 4 — Network Doctor & VPN-Safe Discovery:** `Finds devices behind WireGuard/xray/Tailscale via mDNS + UDP 47801 and fixes Windows Firewall in 1 click.`
5. **Slide 5 — Dusk Hive Dark Mode (LEDBAT + MIDI):** `Drag multi-GB BLAKE3 files and stream 3.18 ms MIDI without adding lag to your mouse.`
6. **Slide 6 — Android Companion:** `Scan QR to pair, use your phone as a touchpad/keyboard, share files via Android Share, and trigger Fleet Control.`
