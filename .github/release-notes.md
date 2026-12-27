## Bridge v0.2.0 — «Sky, Honey & Ink»

### Русский

Крупный релиз Bridge для Windows 10/11, macOS 13+, Linux (X11/Wayland) и Android 10+: единый курсор и клавиатура, буфер обмена, файлы, MIDI и пульт управления устройствами в локальной сети — без облака и телеметрии.

#### Главные новинки v0.2.0

- **Редизайн «Sky, Honey & Ink» (Desktop + Android):** светлая тема **Day Sky** и тёмная **Dusk Hive**, единые авторские SVG-иконки, комикс-подсказки, фирменные оверлеи перехода/локатора и пошаговый мастер первого подключения.
- **Zero-Friction подключение и «Доктор сети»:**
  - Двухуровневое обнаружение: mDNS + резервный **UDP LAN Beacon** (`47801`) с мгновенным переобъявлением при смене сети (≤ 2 с).
  - **VPN-safe фильтрация:** виртуальные и VPN-адаптеры (`xray`, `sing-box`, `wireguard`, `tailscale`, WSL/Docker) не попадают в QR-ссылки и анонсы вместо реального LAN IPv4.
  - **Happy Eyeballs** (параллельный перебор адресов) и автообновление IP при смене адреса по DHCP.
  - Входящее подтверждение сопряжения по **8-символьному SAS-коду** — без ручного ввода 6-значного кода (`bridge pair <цель> --confirm`).
  - Встроенный **«Доктор сети»** (`bridge diagnose` и раздел «Сеть» в UI) + **1-клик UAC авто-починка на Windows** (профиль сети `Private` + правила брандмауэра для `bridged.exe`, UDP `47800` и `47801`).
- **Пульт управления Fleet Control, Wake-on-LAN и история буфера:**
  - Живая телеметрия устройств (батарея, громкость, mute, состояние экрана, сеть, версия).
  - Удалённые команды (под отдельным правом `Control`): громкость, mute, медиаклавиши, блокировка экрана, сон, выключение дисплея, безопасный `OpenUrl` (`http`/`https`) и `PingDevice`.
  - **Wake-on-LAN:** автоматическое сохранение LAN MAC-адресов и пробуждение спящего ПК магическим пакетом (UDP порт `9`).
  - **История буфера обмена (opt-in):** до 20 последних текстовых записей в RAM демона с автоматическим исключением паролей и чувствительных данных.
- **Улучшенный автообновлятор:**
  - Докачка по **HTTP `Range` (`206 Partial Content`)**, кэширование `ETag` (`304`), скорость и ETA, каналы `Stable` и `Beta`, кнопка **«Пропустить версию»**.
  - Опциональная Ed25519-подпись манифеста (`update.json.sig`), тихое обновление NSIS на Windows, атомарный `.bak`-откат `AppImage` на Linux, проверка сертификата подписи APK на Android и CLI `bridge update`.
- **Честная модель Free / 14-дневный Pro Trial / Pro:**
  - **Free навсегда:** до 2 одновременных устройств и весь базовый функционал (курсор, клавиатура, буфер, файлы, drag & drop, «Доктор сети», автообновления).
  - **14-дневный Pro Trial:** включается автоматически при первом запуске без регистрации и карты.
  - **Pro / Team:** безлимит устройств, Fleet Control, Wake-on-LAN, история буфера и расширенный MIDI. Проверка ключей `BRIDGE-PRO-...` работает на 100% офлайн по Ed25519.

---

### English

Major Bridge release for Windows 10/11, macOS 13+, Linux (X11/Wayland), and Android 10+: shared cursor and keyboard, clipboard, file transfers, MIDI, and Fleet Control over your local network — with zero cloud servers or telemetry.

#### Highlights in v0.2.0

- **“Sky, Honey & Ink” Redesign (Desktop + Android):** **Day Sky** light theme and **Dusk Hive** dark theme, custom unified SVG icons, playful comic-style hints and overlays, and a guided first-run connection wizard.
- **Zero-Friction Discovery & Network Doctor:**
  - Dual-layer LAN discovery: mDNS + fallback **UDP LAN Beacon** (port `47801`) with instant re-announcement on network changes (≤ 2 s).
  - **VPN-safe interface filtering:** excludes/deprioritizes VPN and virtual adapters (`xray`, `sing-box`, `wireguard`, `tailscale`, WSL/Docker) so QR links and beacons always carry real physical LAN IPv4 addresses.
  - **Happy Eyeballs** parallel address racing and automatic DHCP IP updates for paired peers.
  - Incoming pairing approval via an **8-character SAS code** without typing a 6-digit PIN (`bridge pair <target> --confirm`).
  - Built-in **Network Doctor** (`bridge diagnose` and Network view in UI) + **one-click Windows UAC auto-repair** (`Private` network profile + Firewall rules for `bridged.exe`, UDP `47800`, and UDP `47801`).
- **Fleet Control, Wake-on-LAN & Clipboard History:**
  - Live peer telemetry (battery, volume, mute, lock state, network, app version).
  - Remote actions (gated by dedicated `Control` permission): volume, mute, media controls, lock screen, sleep, display off, validated `http`/`https` `OpenUrl`, and `PingDevice`.
  - **Wake-on-LAN:** automatic LAN MAC capture from peer telemetry and one-click magic packet wake (UDP port `9`).
  - **Opt-in Clipboard History:** in-memory ring buffer of the last 20 shared text items (never written to disk; concealed/password-manager entries are strictly excluded).
- **Upgraded Auto-Updater:**
  - **HTTP `Range` (`206 Partial Content`) resume**, `ETag`/`304 Not Modified`, transfer speed & ETA, `Stable` and `Beta` channels, and **Skip version**.
  - Optional Ed25519 manifest signature verification (`update.json.sig`), silent Windows NSIS upgrades, atomic Linux `AppImage` `.bak` rollback, Android APK signing-certificate verification before launch, and `bridge update` CLI.
- **Fair Free / 14-day Pro Trial / Pro Model:**
  - **Free forever:** up to 2 simultaneous devices with all core features (cursor/keyboard, clipboard, file transfer, drag & drop, Network Doctor, auto-updates).
  - **14-day Pro Trial:** starts automatically on first launch — no account or credit card required.
  - **Pro / Team:** unlimited devices, Fleet Control, Wake-on-LAN, Clipboard History, and advanced MIDI. `BRIDGE-PRO-...` keys verify 100% offline via Ed25519.

---

### Release Assets / Файлы релиза

- **Desktop:** `.exe` (NSIS, configures Windows Firewall for UDP `47800`/`47801` and `bridged.exe`) / `.msi`, `.dmg` (macOS arm64), `.AppImage` / `.deb` / `.rpm` (Linux x64).
- **Android 10+:** `bridge-v0.2.0-android.apk`.
- **Daemon & CLI:** `bridge-v0.2.0-windows-x64.zip`, `bridge-v0.2.0-linux-x64.tar.gz`, `bridge-v0.2.0-macos-arm64.tar.gz`.
- **Integrity:** `SHA256SUMS`, `update.json` (and `update.json.sig` when signed).

### Known Limitations / Известные ограничения

- Unsigned desktop builds (without commercial EV / `APPLE_*` signing secrets) trigger Windows SmartScreen or macOS Gatekeeper on first run (on macOS: right-click → Open).
- On Android, upgrading from an older debug-signed APK to a release-signed APK requires a one-time manual reinstall due to Android signature rules (the updater checks and blocks mismatched signatures automatically).
- Full platform notes and manual QA checklists: `docs/LIMITATIONS.md` and `docs/MANUAL_TESTS.md`.
