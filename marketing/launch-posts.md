# Bridge v0.2.0 — Community Launch Posts (Habr, VC.ru, Show HN, Reddit)

Готовые тексты для публикаций в день релиза. Без маркетинговой воды — только архитектура, реальные бенчмарки и честные ограничения.

---

## 1. Show HN (Hacker News — EN)

**Title:** `Show HN: Bridge – Local-only KVM, BLAKE3 files, MIDI & fleet control in Rust/QUIC`
**URL:** `https://litrumcoder.github.io/Bridge/`

**First Comment:**
Hi HN! I've been building **Bridge** (`v0.2.0`), a cross-platform local-network workspace for Windows, macOS, Linux (X11 + Wayland), and Android written in Rust on top of `quinn` (QUIC) + `rustls`/`ring`.

A few architectural decisions that might interest people here:

- **Sans-IO core (`bridge-protocol` + `bridge-core`):** Session state, input routing, physical millimeter monitor geometry (EDID), key-release watchdog, clock sync, and the MIDI jitter buffer are deterministic state machines with zero sockets or OS calls (>93% line coverage, proptest + 7 `cargo-fuzz` targets).
- **Two QUIC connections per peer to kill cursor stutter:** Mouse motion goes over QUIC datagrams (latest coordinate wins; loopback input benchmark is **72 µs p50 / 119 µs p99**, codec **195 ns**). Bulk file transfers (resumable `.bridgepart` + BLAKE3) run on a *separate* QUIC connection with a delay-bounded LEDBAT-style congestion controller. On a simulated 40 Mbps link with a 1 MB queue, interactive p99 ping stays at **15.7 ms** vs **13.1 ms** idle (standard congestion control blows up to **203 ms**).
- **Zero-friction LAN discovery behind VPNs:** Combines mDNS with a fallback UDP LAN Beacon (`47801`), classifies & deprioritizes virtual TUN/VPN interfaces (`xray`, WireGuard, Tailscale, WSL, Docker), dials all physical LAN IPv4s in parallel (Happy Eyeballs), and includes `bridge diagnose` (+ 1-click Windows UAC firewall repair).
- **Zero cloud, zero telemetry, permissive runtime deps:** Mutual TLS 1.3 with SPKI pinning paired via SPAKE2 (6-digit code, QR, or 8-char SAS). No GPL/LGPL runtime crates (`cargo-deny` enforced in CI).
- **Monetization:** Free forever for 2 devices with all core features unlocked, automatic 14-day Pro Trial (no account/card), and offline Ed25519 keys (`BRIDGE-PRO-...`) for 3+ devices, Fleet Control (volume/media/lock/sleep/Open URL/WoL), and multi-port MIDI.

Repo & release binaries: https://github.com/LitrumCoder/Bridge
Docs & ADRs: https://github.com/LitrumCoder/Bridge/tree/main/docs

Happy to dive into Wayland `InputCapture`/EIS quirks, LEDBAT tuning, or why we built a custom offline Ed25519 license format instead of a SaaS DRM server!

---

## 2. Habr (RU — Инженерная статья / анонс v0.2.0)

**Заголовок:** `Как я написал замену Synergy/Barrier на Rust и QUIC с задержкой 72 мкс, LEDBAT, Wayland и обходом VPN — релиз Bridge v0.2.0`

**Хабы:** `Rust`, `Сетевые технологии`, `Разработка под Linux`, `Разработка под Windows`, `Информационная безопасность`

**Лид и структура статьи:**
На столе стоят Windows-ПК, MacBook, рабочая станция на Linux (Wayland) и Android-телефон. Хотелось один курсор, общий буфер без утечки паролей, перетаскивание гигабайтных архивов без фризов мыши и пульт управления звуком/сном — **без облачных серверов и аккаунтов**. В статье разбираю архитектуру **Bridge v0.2.0** и инженерные грабли, которые пришлось обойти:

1. **Почему sans-IO ядро на Rust (`bridge-protocol` + `bridge-core`)**
   - Решение о «проглатывании» клавиши принимается внутри low-level хука ОС синхронно за микросекунды — там нельзя ждать `async`.
   - Детерминированные конечные автоматы позволили поднять покрытие ядра выше 93%, прогнать `proptest` и 7 фаззинг-целей, а сетевые баги воспроизводить в виртуальной UDP-сети `bridge-testkit`.
2. **Два QUIC-соединения на пира + LEDBAT против bufferbloat**
   - `InputMotion` идёт через QUIC datagrams (побеждает последняя координата; медиана loopback-ввода — **72 мкс**, p99 — **119 мкс**, кодек `postcard` — **195 нс**).
   - Файлы (докачка `.bridgepart` + BLAKE3, 4 МиБ за **29,5 мс**) выделены во второе bulk QUIC-соединение с LEDBAT-подобным контроллером перегрузки. На канале 40 Мбит/с с очередью 1 МБ p99 пинга держится на **15,7 мс** (при базовых 13,1 мс), тогда как обычный контроллер раздувает задержку до **203 мс**.
3. **Почему mDNS ломается из-за VPN и Windows Firewall — и как работает «Доктор сети»**
   - Проблема: включённые `xray` / WireGuard / Tailscale / WSL `vEthernet` подсовывают виртуальные IP в анонсы, а роутеры режут multicast `224.0.0.251`.
   - Решение в v0.2.0: классификатор интерфейсов понижает виртуальные адаптеры, добавлен резервный **UDP LAN Beacon (порт 47801)**, параллельный перебор всех физических LAN-адресов (**Happy Eyeballs**), подтверждение сопряжения по 8-символьному **SAS** и `bridge diagnose --repair` (UAC-скрипт для Windows Private + правил 47800/47801).
4. **Сетевой MIDI (3,18 мс), Wayland (`InputCapture` / `ext-data-control-v1`) и Пульт Fleet Control**
   - Как устроен 3-мс jitter-буфер и защита от залипших нот/модификаторов.
   - Пульт управления громкостью, медиа, сном/блокировкой, Open URL и Wake-on-LAN с отдельным правом `PermissionId::CONTROL`.
5. **Дизайн «Sky, Honey & Ink» и честная офлайн-монетизация**
   - Почему Free остаётся бесплатным навсегда на 2 устройствах со всеми базовыми функциями, зачем автоматический 14-дневный Pro Trial и как устроена офлайн-проверка ключей `BRIDGE-PRO-...` на Ed25519 (`ring`) без DRM-сервера.

Ссылки: [Сайт Bridge](https://litrumcoder.github.io/Bridge/) · [GitHub & релизы v0.2.0](https://github.com/LitrumCoder/Bridge/releases/latest)

---

## 3. VC.ru (RU — Продуктовый кейс запуска)

**Заголовок:** `Сделал кроссплатформенный «мост» между ПК, Mac, Linux и Android без облака — с задержкой 72 мкс, пультом Fleet Control и офлайн-лицензией`

**Текст поста:**
Если вы работаете сразу за стационарным ПК и ноутбуком (плюс смартфон рядом), знакомая боль: две мышки на столе, пересылка файлов себе в «Избранное» Telegram и постоянное переключение раскладок.

Сегодня выкладываю **Bridge v0.2.0** — быстрое локальное приложение на Rust и QUIC для Windows, macOS, Linux и Android.

**Что умеет:**
- **Один курсор и клавиатура на все мониторы** — с учётом реальных размеров экранов в миллиметрах (EDID) и задержкой 72 мкс.
- **Перетаскивание файлов мышкой между ОС** — с докачкой и проверкой BLAKE3, без фризов курсора даже при пересылке гигабайт (отдельный LEDBAT-канал).
- **Общий буфер обмена без утечек паролей** — автоматически пропускает записи из менеджеров паролей.
- **Пульт Fleet Control и Wake-on-LAN** — меняйте громкость, ставьте на паузу музыку, блокируйте экран или будите спящий ПК прямо с телефона или ноутбука.
- **Работает с включённым VPN** — сам обходит WireGuard/xray/Tailscale и чинит брандмауэр Windows в один клик через «Доктор сети».
- **Никакого облака и слежки** — трафик не покидает ваш Wi-Fi, шифрование TLS 1.3 + SPAKE2.

**Модель монетизации — максимально прозрачная:**
- **Free навсегда** — до 2 устройств со всеми базовыми функциями.
- **14 дней Pro Trial** — включаются сами при первом запуске, без карты и регистрации.
- **Pro (2 490 ₽ единоразово)** — 3+ устройств, Fleet Control, Wake-on-LAN, история буфера, расширенный MIDI и коммерческое использование. Ключ проверяется офлайн (Ed25519), оплата работает и картами РФ через Boosty, и международно.

Скачать и протестировать: https://litrumcoder.github.io/Bridge/

---

## 4. Reddit Community Posts (EN)

### `r/rust`
**Title:** `Bridge v0.2.0 — Sans-IO Rust + QUIC local KVM (72 µs latency), LEDBAT+BLAKE3 files, network MIDI & Fleet Control`
**Body:**
Sharing the v0.2.0 release of **Bridge**, a local-network workspace uniting Windows, macOS, Linux (X11 & Wayland), and Android in Rust (`quinn`, `rustls` + `ring`, `postcard`, `blake3`, `uniffi`, Tauri 2).
- `bridge-protocol` and `bridge-core` are strictly sans-IO (`cargo xtask check-deps` enforced in CI) with >93% coverage and 7 fuzz targets.
- Dual QUIC connections per peer: datagrams for cursor motion (**72 µs p50 / 119 µs p99**) + a delay-bounded LEDBAT bulk connection for BLAKE3 file transfers (**15.7 ms p99 ping under load** vs 203 ms standard).
- v0.2.0 adds VPN-safe interface classification + UDP LAN Beacon (`47801`) + Happy Eyeballs, Fleet Control + Wake-on-LAN, HTTP Range + Ed25519 auto-updater, and offline Ed25519 license verification (`crates/license`).
- Zero GPL/LGPL runtime crates (`cargo-deny` checked).

Site: https://litrumcoder.github.io/Bridge/ | GitHub: https://github.com/LitrumCoder/Bridge

### `r/selfhosted`
**Title:** `Bridge v0.2.0 — 100% local LAN cursor, clipboard, BLAKE3 drag-and-drop & Wake-on-LAN fleet control (zero cloud, VPN-safe)`
**Body:**
If you're looking for a self-contained, zero-cloud alternative to Synergy / Barrier / Logitech Flow that works across Windows, macOS, Linux (Wayland & X11), and Android:
- **Zero servers, zero accounts, zero telemetry:** direct peer-to-peer mTLS 1.3 QUIC with SPAKE2 pairing (6-digit code, QR, or 8-char SAS).
- **VPN-friendly:** ignores WireGuard/Tailscale/Docker/WSL virtual adapters, combines mDNS + UDP LAN Beacon `47801`, and uses Happy Eyeballs across physical LAN interfaces.
- **Fleet Control + WoL:** remote volume, media, lock/sleep, Open URL, and Wake-on-LAN over saved LAN MACs.
- **Offline licensing:** Free forever for 2 devices (all core features), automatic 14-day Pro Trial, and air-gap-friendly offline Ed25519 keys for 3+ devices & Fleet Control.

Download & docs: https://litrumcoder.github.io/Bridge/

### `r/windows`
**Title:** `Bridge v0.2.0 — Share one mouse, keyboard, clipboard & drag-and-drop files between Windows, macOS, Linux, and Android (72 µs QUIC, 1-click Firewall Doctor)`
**Body:**
Built a local-network tool for anyone running a Windows desktop alongside a MacBook, Linux box, or Android phone:
- Smooth cursor crossing with physical EDID monitor heights (no jumping between a 27" 4K monitor and a 14" laptop).
- Native Windows OLE drag-and-drop for files (resumable + BLAKE3 verified) on a separate LEDBAT connection so transfers never lag your mouse.
- Built-in **Network Doctor** with 1-click UAC Windows Private network + Firewall repair (`UDP 47800/47801`), and automatic VPN adapter bypass (WireGuard / Tailscale / WSL).
- Fleet Control + Wake-on-LAN to control or wake your Windows rig from a laptop or Android phone.
- Free forever for 2 devices + 14-day Pro Trial (no account/card).

Site & installer: https://litrumcoder.github.io/Bridge/

### `r/linux`
**Title:** `Bridge v0.2.0 — Cross-platform LAN KVM, clipboard, BLAKE3 files & MIDI with native Wayland portals (InputCapture/EIS + ext-data-control)`
**Body:**
Releasing **Bridge v0.2.0** (Rust + QUIC) with first-class Linux support alongside Windows, macOS, and Android:
- **Native Wayland & X11:** `xdg-desktop-portal` `InputCapture` / `RemoteDesktop` via EIS (`ashpd`/`reis`), hotkey fallback for compositors without `InputCapture`, and native Wayland clipboard (`ext-data-control-v1` / `zwlr-data-control-v1`).
- **ALSA sequencer MIDI** (`3.18 ms` p50 loopback with jitter buffer + note-off watchdog), CLI (`bridge diagnose`, `bridge pair`, `bridge send`), `.AppImage` / `.deb` / `.rpm` / AUR `bridge-bin`.
- **VPN-safe discovery** (skips WireGuard/Tailscale/Docker/br- interfaces) + UDP LAN Beacon `47801` + Happy Eyeballs.
- Free forever for 2 devices, zero cloud, mutual TLS 1.3.

Site & releases: https://litrumcoder.github.io/Bridge/

### `r/macapps`
**Title:** `Bridge v0.2.0 — Local-only mouse/keyboard/clipboard/file/MIDI sharing between macOS, Windows, Linux & Android (72 µs QUIC, CoreMIDI, NSFilePromise)`
**Body:**
If you use a Mac alongside a Windows PC, Linux workstation, or Android phone, I just shipped **Bridge v0.2.0**:
- Native macOS integrations: `CGEventTap` input, Carbon TIS keyboard layout sync, `NSPasteboard` lazy clipboard with `org.nspasteboard.ConcealedType` password filtering, `NSFilePromiseProvider` drag-and-drop, and `CoreMIDI` virtual ports.
- Tactile Day Sky & Dusk Hive UI, 72 µs median QUIC latency, and separate LEDBAT bulk transfers so gigabyte transfers never freeze your trackpad/mouse.
- Fleet Control & Wake-on-LAN to control or wake your desktop rig right from your MacBook.
- Zero cloud, Free forever for 2 devices, automatic 14-day Pro Trial (no account/card), offline Ed25519 Pro license.

Download Apple Silicon DMG / Homebrew Cask: https://litrumcoder.github.io/Bridge/
