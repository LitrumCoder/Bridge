# Bridge v0.2.0 — Commercial Store Listings (Gumroad / Lemon Squeezy / Boosty / GitHub Sponsors)

Готовые тексты карточек товаров (EN + RU) с точными условиями `crates/license/src/lib.rs` (Free 2 устройства навсегда, 14-дневный Pro Trial, Pro безлимит, Team 10+ устройств, офлайн Ed25519 ключ `BRIDGE-PRO-...`, возврат 14 дней).

---

## 1. Lemon Squeezy & Gumroad (EN — Global Checkout)

### Product Title
`Bridge Pro — Offline License (Windows, macOS, Linux, Android)`

### Short Summary
One-time offline Ed25519 license key (`BRIDGE-PRO-...`) for Bridge v0.2.0+. Unlock unlimited simultaneous LAN devices (3+), Fleet Control deck, Wake-on-LAN, opt-in clipboard history, advanced MIDI routing, and commercial use. Zero cloud, zero DRM phone-home, 14-day refund guarantee.

### Full Description (Markdown)
**Try before you buy:** Download [Bridge](https://github.com/LitrumCoder/Bridge/releases/latest) first — every install includes **Free forever for 2 devices** plus an automatic **14-day Pro Trial** with no account or credit card.

#### What Bridge Pro Unlocks
- **Unlimited simultaneous devices (3+):** Link your desktop PC, MacBook, Linux workstation, media box, and Android phone on one LAN.
- **Full Fleet Control Deck:** Remote volume sliders, media transport (play/pause/next), lock & sleep, Open URL on any peer, Ping locator, and bulk Mute All / Lock All.
- **Wake-on-LAN:** Power on sleeping workstations directly from desktop or Android using verified LAN MACs stored in `trust.toml`.
- **Opt-In Local Clipboard History:** Instant searchable local history across your desk while automatically filtering password managers.
- **Advanced Multi-Port MIDI Routing:** Stream CoreMIDI / ALSA / loopMIDI across multiple peers with a 3 ms jitter buffer (3.18 ms p50) and automatic note-off protection.
- **Commercial License:** Use Bridge Pro legally at work, in studios, and on client projects.

#### Why Developers & Creators Choose Bridge
- **72 µs median input latency (p99: 119 µs)** over QUIC datagrams
- **Lag-free BLAKE3 file transfers** on a separate LEDBAT bulk connection (`15.7 ms` p99 ping under load vs `203 ms` standard)
- **VPN-safe LAN discovery** (skips WireGuard, Tailscale, `xray`, WSL, Docker) + built-in **Network Doctor**
- **100% local & encrypted:** Mutual TLS 1.3 with pinned SPKI fingerprints, SPAKE2 pairing, zero cloud relays, zero telemetry
- **100% offline license key:** Instant email delivery of a signed `BRIDGE-PRO-...` Ed25519 token verified locally on your machine — no online activation server, no hardware lock.

#### Variants / Pricing
- **Bridge Pro (Lifetime, 0.x updates included):** `$29` one-time
- **Bridge Pro (Annual):** `$15 / year`
- **Bridge Team (10+ devices, org license & invoice):** `$99` one-time

#### 14-Day Refund Guarantee
Not happy with how Bridge works on your desk? Reply with your order ID within 14 days for a full, no-questions-asked refund.

---

## 2. Boosty / YooKassa (RU — Оплата картами РФ / СБП)

### Заголовок поста / товара
`Bridge Pro — офлайн-лицензия навсегда (Windows, macOS, Linux, Android)`

### Описание товара
**Сначала попробуйте бесплатно:** скачайте [Bridge v0.2.0](https://github.com/LitrumCoder/Bridge/releases/latest) — базовый тариф **Free навсегда** покрывает 2 устройства со всеми основными функциями (курсор, клавиатура, буфер обмена, передача и перетаскивание файлов с BLAKE3 + LEDBAT, базовый MIDI), а при первом запуске автоматически включается **14-дневный Pro Trial** без регистрации и карты.

#### Что открывает лицензия Bridge Pro
- **Безлимит устройств одновременно (3+):** объедините домашний ПК, рабочий ноутбук, Linux-станцию и Android-смартфон.
- **Пульт управления Fleet Control:** громкость, управление медиа, блокировка/сон экрана, отправка ссылок (Open URL), Ping и массовые действия (Mute All / Lock All).
- **Wake-on-LAN:** будите спящий ПК в 1 клик с ноутбука или телефона по сохранённому MAC-адресу.
- **Локальная история буфера обмена (opt-in):** быстрый возврат прошлых фрагментов с автоматической защитой паролей из менеджеров паролей.
- **Расширенный сетевой MIDI (p50 3,18 мс)** и право коммерческого использования.

#### Как вы получите ключ
Сразу после оплаты на вашу почту придёт подписанный офлайн-ключ формата `BRIDGE-PRO-...` (Ed25519). Вставьте его в **Настройки → Лицензия** или выполните `bridge license activate <ключ>`. Ключ проверяется на 100% локально — без DRM-серверов, интернета и привязки к железу.

#### Тарифы
- **Bridge Pro (единоразово, все обновления 0.x):** `2 490 ₽`
- **Bridge Pro (годовая):** `1 290 ₽ / год`
- **Bridge Team (10+ устройств, для студий и команд):** `8 900 ₽`

**Гарантия возврата 14 дней:** если Bridge не подойдёт под вашу связку устройств, вернём полную сумму по номеру заказа без лишних вопросов.

---

## 3. GitHub Sponsors Profile (EN + RU)

### EN Bio
I build **Bridge** — a local-first, zero-cloud workspace in Rust + QUIC that connects Windows, macOS, Linux (X11 & Wayland), and Android with 72 µs cursor latency, LEDBAT + BLAKE3 file transfers, low-latency MIDI, and Fleet Control.

Every sponsorship directly funds cross-platform test hardware (Apple Silicon, Wayland compositors, Android devices), code-signing certificates (Windows Authenticode / Apple Developer), and ongoing open-source maintenance.

#### Sponsor Tiers
- **$5 / month — Sky Supporter:** Name in acknowledgments + priority issue triage.
- **$15 / month — Honey Builder:** Includes a personal **Bridge Pro** offline license (`BRIDGE-PRO-...`) + Beta channel feedback loop.
- **$50 / month — Hive Studio:** Includes a **Bridge Team** license (10+ devices) + logo/link in sponsors section.

### RU Блок
Я разрабатываю **Bridge** — быструю локальную систему объединения Windows, macOS, Linux (X11/Wayland) и Android на Rust и QUIC (задержка курсора 72 мкс, LEDBAT + BLAKE3, MIDI, Fleet Control, 0 облака). Поддержка через Sponsors помогает оплачивать сертификаты подписи для Windows/macOS и тестовое железо.
