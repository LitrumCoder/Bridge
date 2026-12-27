# Bridge v0.2.0 — App Store Listings (Google Play, RuStore, Microsoft Store)

Every field below is verified against official store character limits so it can be copied directly into Store consoles.

---

## 1. Google Play (Android — `io.bridge.app`)

### English (`en-US`)
- **App Name (25 / 30 chars):** `Bridge: LAN Cursor & Deck`
- **Short Description (80 / 80 chars):** `Control PCs over LAN: touchpad, clipboard, BLAKE3 files & Fleet Control. 0 cloud`
- **Category:** `Tools` / `Productivity`
- **Privacy Policy URL:** `https://litrumcoder.github.io/Bridge/privacy.html`

#### Full Description (1,626 / 4,000 chars)
Bridge connects your Android phone with your Windows, macOS, and Linux computers on the same Wi-Fi network — directly, privately, and with zero cloud servers.

Pair in seconds by scanning a QR code (`bridge://pair`) or confirming an 8-character SAS code on your PC. All traffic stays strictly on your local network using encrypted QUIC (mutual TLS 1.3 with pinned device fingerprints).

WHAT YOU CAN DO WITH BRIDGE:
- Touchpad & Remote Keyboard: Move the cursor across your PC screens, scroll, click, and type text straight from your phone.
- Fleet Control & Wake-on-LAN (Pro / 14-day Trial): Adjust PC volume, control media playback, lock or sleep screens, open URLs on your desktop, send a Ping, or wake a sleeping computer with Wake-on-LAN.
- Instant File Sharing (BLAKE3): Use Android Share -> Bridge to send photos, videos, and folders over a lag-free LEDBAT QUIC channel with resume support and BLAKE3 integrity verification.
- Quick Clipboard Sync: Copy links or snippets between phone and PC via the Quick Settings tile. Sensitive clipboard entries from password managers are skipped automatically.
- Works Behind VPNs: Smart LAN discovery combines mDNS with a fallback UDP Beacon (47801) and skips virtual VPN adapters so your phone finds your PC even when WireGuard or xray is active.

PRIVACY & FAIR PRICING:
- Zero cloud relays, zero accounts, zero analytics, zero ads.
- Free forever for 2 devices with all core features unlocked.
- Automatic 14-day Pro Trial (no signup, no card) to test 3+ devices and Fleet Control. Offline Ed25519 Pro keys verified locally.

Requires Bridge desktop app (v0.2.0+) on Windows, macOS, or Linux: https://litrumcoder.github.io/Bridge/

#### What's New (`v0.2.0` — 328 / 500 chars)
Bridge v0.2.0 brings the new Sky, Honey & Ink UI (Day Sky & Dusk Hive themes), full Fleet Control deck (volume, media, lock/sleep, Open URL, Wake-on-LAN), VPN-safe discovery with UDP LAN Beacon 47801, incoming SAS pairing confirmation, built-in Network Doctor status, and improved HTTPS + SHA-256 self-updates with Range resume.

#### Google Play Data Safety Summary
- **Data collected:** None (No data collected from this app).
- **Data shared with third parties:** None.
- **Security practices:** Data encrypted in transit on local LAN (TLS 1.3 / QUIC); zero remote servers.

---

### Russian (`ru-RU`) — Google Play & RuStore
- **Название (26 / 30 символов):** `Bridge — курсор, файлы, ПК`
- **Краткое описание (79 / 80 символов):** `Тачпад, буфер, файлы BLAKE3 и пульт ПК по локальному Wi-Fi. Без облака и слежки`
- **Категория (RuStore):** `Инструменты`
- **Политика конфиденциальности:** `https://litrumcoder.github.io/Bridge/privacy.html`

#### Полное описание (1,688 / 4,000 символов)
Bridge связывает ваш Android-смартфон с компьютерами на Windows, macOS и Linux в одной Wi-Fi сети — напрямую, быстро и без единого облачного сервера.

Подключение занимает секунды: отсканируйте QR-код на экране ПК или подтвердите 8-символьный код SAS. Весь трафик остаётся внутри вашей локальной сети и защищён взаимным шифрованием QUIC (TLS 1.3 с закреплением отпечатков устройств).

ВОЗМОЖНОСТИ BRIDGE:
- Тачпад и удалённая клавиатура: управляйте курсором и вводите текст на любом подключённом ПК прямо с экрана телефона.
- Пульт управления Fleet Control и Wake-on-LAN (Pro / 14 дней бесплатно): регулируйте громкость, переключайте музыку, блокируйте или усыпляйте ПК, открывайте ссылки на компьютере и будите спящую рабочую станцию через Wake-on-LAN.
- Быстрая передача файлов (BLAKE3): отправляйте фото, видео и архивы через системное меню «Поделиться → Bridge» с докачкой и проверкой целостности BLAKE3 без тормозов сети.
- Умный буфер обмена: мгновенный обмен текстом и ссылками через плитку в шторке Android. Пароли из менеджеров паролей автоматически не синхронизируются.
- Работает даже с VPN: комбинированный поиск mDNS + UDP Beacon (47801) и фильтрация виртуальных TUN/VPN-интерфейсов находят ПК даже при включённом WireGuard или xray.

ПРИВАТНОСТЬ И ЧЕСТНЫЕ УСЛОВИЯ:
- Никакого облака, аккаунтов, рекламы и телеметрии.
- Бесплатно навсегда для 2 устройств со всеми базовыми функциями.
- Автоматический 14-дневный Pro Trial без карты и регистрации; офлайн-ключи Ed25519 без DRM.

Требуется десктопное приложение Bridge v0.2.0+ для Windows, macOS или Linux: https://litrumcoder.github.io/Bridge/

#### Что нового (`v0.2.0` — 333 / 500 символов)
В Bridge v0.2.0: новый интерфейс «Sky, Honey & Ink» (светлая Day Sky и тёмная Dusk Hive темы), Пульт управления Fleet Control (громкость, медиа, блокировка/сон, Open URL, Wake-on-LAN), обход VPN и резервный UDP Beacon 47801, подтверждение сопряжения по SAS, статус Доктора сети и докачка обновлений по HTTP Range с проверкой SHA-256.

---

## 2. Microsoft Store (Windows 10/11 — MSIX `LitrumCoder.Bridge`)

### English (`en-US`)
- **Title (39 / 200 chars):** `Bridge — LAN Cursor, Files & Fleet Deck`
- **Short Description (159 / 200 chars):** `Share one mouse, keyboard, clipboard, BLAKE3 files, network MIDI, and Fleet Control across Windows, macOS, Linux, and Android over local mTLS QUIC. Zero cloud.`
- **Search Terms (7 / 7, each ≤ 30 chars):** `kvm`, `mouse sharing`, `clipboard sync`, `file transfer`, `wake on lan`, `network midi`, `multi monitor`

#### Key Features (each ≤ 200 chars)
- Sub-millisecond QUIC cursor & keyboard sharing (72 us median) with EDID physical millimeter monitor layout
- Lag-free drag-and-drop & resumable BLAKE3 file transfers on a dedicated LEDBAT bulk connection
- Fleet Control deck: remote volume, media controls, lock/sleep, Open URL, Ping, and Wake-on-LAN
- VPN-safe LAN discovery (mDNS + UDP Beacon 47801), Happy Eyeballs, and 1-click Windows Firewall Network Doctor
- Password-filtered clipboard sync with opt-in local history across Windows, macOS, Linux (X11/Wayland), and Android
- Low-latency network MIDI (3.18 ms p50) with adaptive jitter buffer and automatic note-off protection
- Mutual TLS 1.3 encryption with SPAKE2 pairing, zero cloud servers, Free forever for 2 devices + 14-day Pro Trial

#### Full Description (1,195 / 10,000 chars)
Bridge turns every Windows, macOS, Linux (X11 & Wayland), and Android device on your local network into a single, ultra-responsive workspace.

Glide your mouse naturally across physical monitor borders calibrated in millimeters via EDID. Copy text, images, or files on one machine and paste on another while password-manager secrets stay protected. Drag multi-gigabyte archives across screens without ever stuttering your cursor thanks to Bridge's separate LEDBAT bulk QUIC connection and BLAKE3 integrity verification.

In v0.2.0, Bridge adds the tactile Sky, Honey & Ink interface (Day Sky and Dusk Hive themes), a full Fleet Control deck (remote volume, media keys, lock/sleep, Open URL, Wake-on-LAN, opt-in clipboard history), and a built-in Network Doctor that automatically bypasses VPN adapters (WireGuard, Tailscale, xray, WSL) and repairs Windows Firewall rules in one click.

100% local peer-to-peer architecture — no cloud relays, no user accounts, no telemetry. Free forever for 2 simultaneous devices with all core features unlocked, plus an automatic 14-day Pro Trial (no credit card required) and offline Ed25519 Pro/Team licenses.

---

### Russian (`ru-RU`) — Microsoft Store
- **Название (44 / 200 символов):** `Bridge — общий курсор, файлы и пульт по сети`
- **Краткое описание (161 / 200 символов):** `Один курсор, клавиатура, буфер обмена, файлы BLAKE3, MIDI и Пульт Fleet Control для Windows, macOS, Linux и Android по прямому QUIC. Задержка 72 мкс, без облака.`
- **Ключевые слова (7 / 7):** `общий курсор`, `kvm`, `буфер обмена`, `передача файлов`, `wake on lan`, `midi`, `локальная сеть`

#### Ключевые особенности (≤ 200 символов каждая)
- Переход курсора и клавиатуры по QUIC за 72 мкс (p99 119 мкс) с физической раскладкой мониторов EDID в миллиметрах
- Перетаскивание и докачка файлов с BLAKE3 по отдельному каналу LEDBAT без тормозов курсора (p99 пинга 15,7 мс)
- Пульт Fleet Control: громкость, медиа, блокировка/сон, Open URL, Ping, Wake-on-LAN и opt-in история буфера
- VPN-safe обнаружение (mDNS + UDP 47801), Happy Eyeballs и «Доктор сети» с авто-починкой брандмауэра Windows в 1 клик
- Сквозное шифрование mTLS 1.3 + SPAKE2 без облака; бесплатно навсегда для 2 устройств + 14 дней полного Pro Trial
