# Bridge

Кроссплатформенная система, которая объединяет ваши компьютеры и смартфон в одной локальной сети в единое рабочее пространство: общий курсор и клавиатура, буфер обмена, передача и перетаскивание файлов, сетевой MIDI и пульт управления устройствами **Fleet Control**. Работает на 100% локально — без облачных серверов, аккаунтов и телеметрии.

**Платформы:** Windows 10/11, macOS 13+, Linux (X11 и Wayland), Android 10+.
**Текущий релиз:** **`v0.2.0`** · [Скачать последний релиз](https://github.com/LitrumCoder/Bridge/releases/latest) · [Сайт проекта](https://litrumcoder.github.io/Bridge/)

## Что нового в `v0.2.0`

- **Визуальный язык «Sky, Honey & Ink»:** полностью обновлённый интерфейс на Desktop и Android со светлой темой **Day Sky** и тёмной **Dusk Hive**, едиными авторскими SVG-иконками, комикс-подсказками и оверлеями, а также пошаговым мастером первого подключения.
- **Zero-Friction обнаружение и «Доктор сети»:**
  - Двухуровневый поиск устройств: mDNS (`_bridge._udp.local.`) + резервный **UDP LAN Beacon** на порту `47801`, чтобы устройства находились даже в сетях, где роутер или ОС режет multicast `224.0.0.251`. При переключении Wi-Fi/Ethernet адреса переобъявляются за ≤ 2 с без перезапуска службы.
  - **VPN-safe адресация:** виртуальные и VPN-адаптеры (`xray`, `happ-xray`, `sing-box`, `wintun`, `wireguard`, `tailscale`, WSL/Docker/Hyper-V, link-local) автоматически понижаются и исключаются — QR-ссылки `bridge://pair?…` и анонсы всегда передают реальные LAN IPv4-адреса.
  - **Happy Eyeballs и автообновление DHCP IP:** параллельный перебор всех известных адресов пира (с задержкой 150 мс между попытками) и автоматическое обновление сохранённого адреса при смене IP по DHCP.
  - **Подтверждение сопряжения по 8-символьному SAS:** можно подключиться без ввода 6-значного кода — достаточно сверить короткий симметричный SAS-код на обоих экранах и нажать «Принять» (`bridge pair <цель> --confirm` и `--pending`/`--accept`/`--decline`).
  - **Встроенный «Доктор сети»:** проверяет интерфейсы, VPN default route, профиль сети, правила брандмауэра, mDNS/UDP-маяк и права ОС (`bridge diagnose` и раздел **«Сеть»** в UI). На Windows доступна **1-клик UAC авто-починка** (`bridge diagnose --repair`): переводит физический LAN-профиль из `Public` в `Private` и добавляет правила для `bridged.exe`, UDP `47800` и UDP `47801`.
- **Пульт управления Fleet Control (Windows, macOS, Linux, Android):**
  - Живая телеметрия устройств: заряд батареи, громкость, mute, состояние блокировки, активная сеть и версия приложения.
  - Удалённое управление (требует выданного права `Control`): громкость и mute, медиаклавиши (`Play/Pause`, `Next`, `Prev`, `Stop`), блокировка экрана, сон, выключение дисплея, безопасное открытие ссылок `OpenUrl` (строго `http://`/`https://`), `PingDevice` («найти устройство») и пауза/возобновление.
  - **Wake-on-LAN (WoL):** физические LAN MAC-адреса автоматически сохраняются в `trust.toml` из телеметрии и позволяют будить спящий ПК магическим пакетом (UDP порт `9`).
  - **Общая история буфера обмена (opt-in):** до 20 последних текстовых записей по группе в оперативной памяти демона (не записывается на диск, строго исключает парольные/concealed-записи и тексты > 64 КиБ).
- **Улучшенный автообновлятор:** докачка по **HTTP `Range` (`206 Partial Content`)** с откатом при `200`/`416`, `ETag`/`304 Not Modified`, прогресс со скоростью и ETA, каналы `Stable` и `Beta`, пропуск версии (`skip_version`), опциональная Ed25519-подпись манифеста (`update.json.sig`), тихое обновление NSIS на Windows, сверка сертификата подписи APK на Android и CLI-команда `bridge update`.
- **Честная модель Free + 14-дневный Pro Trial + Pro:** локальная проверка офлайн-ключей `BRIDGE-PRO-...` по Ed25519 без DRM-серверов и подписок на воздух.

## Базовые возможности (навсегда в ядре)

- **Сеть и криптография:** QUIC (TLS 1.3 с закреплением SPKI-отпечатков устройств), сопряжение по 6-значному коду SPAKE2, QR (`bridge://pair?…`) или SAS-подтверждению, гранулярные права (`Input`, `Files`, `Clipboard`, `MIDI`, `Control`), отзыв и срок действия доверия (`expires_at`).
- **Общий курсор, клавиатура и экраны:** бесшовный переход по физическим границам мониторов (EDID на Windows/macOS/X11 и редактор раскладки в мм), игровой режим (`Ctrl+Alt+L`), аварийный возврат (`Ctrl+Alt+Shift+Esc`), анти-залипание модификаторов и lock-клавиш, локатор «встряхни мышь», синхронизация раскладки (Windows, macOS Carbon TIS, X11 XKB), обработка Wayland `Deactivated` и запасной режим переключения для композиторов без `InputCapture`.
- **Буфер обмена:** текст, HTML, изображения и файлы (`ClipFormat::FILES` / архив `BFL1`) с ленивой выдачей по требованию и фильтрацией парольных форматов (`ExcludeClipboardContentFromMonitorProcessing`, `org.nspasteboard.ConcealedType`, `EXTRA_IS_SENSITIVE`); нативная поддержка Windows, X11 (`CLIPBOARD` / XFixes / INCR), macOS (`NSPasteboard`) и чистого Wayland (`ext-data-control-v1` / `zwlr-data-control-v1`).
- **Файлы и drag & drop:** докачка по `.bridgepart` + sidecar с проверкой BLAKE3, сохранение mtime, разрешение конфликтов, персистентные исходящие передачи (`transfers/outgoing.tsv`), bulk-соединение с LEDBAT-контроллером (не мешает вводу и MIDI) и бесшовный drag & drop (Windows OLE с `CFSTR_FILEDESCRIPTORW`/`CFSTR_FILECONTENTS` `IStream` и `CF_HDROP` ≤ 2 ГБ, macOS `NSFilePromiseProvider`, X11 XDND, Wayland fallback в папку загрузок).
- **MIDI:** виртуальные порты и потоковый проброс (Windows loopMIDI, Linux ALSA sequencer, macOS CoreMIDI через `midir`), адаптивный jitter-буфер и автоматический сброс нот/педалей при разрыве связи.
- **Профили сетей и состояния:** режимы `Pause` / `Resume` / `Leave` / `Rejoin`, отпечаток сети без разрешений геолокации (IP Helper на Windows, `/proc` на Linux, `sysctl`/`getifaddrs` на macOS) с автовыходом и автовозвратом.
- **Приложения:**
  - Десктоп (`apps/desktop`): Tauri 2 + Svelte 5 (трей, автозапуск, подтверждение входящих файлов, редактор раскладки, Пульт управления, Доктор сети, MIDI, журнал, темы Day Sky / Dusk Hive, ru/en) + NSIS-хуки брандмауэра Windows (`47800`, `47801`, `bridged.exe`).
  - Android (`apps/android`): Kotlin + Jetpack Compose, Rust через UniFFI (`crates/ffi`), `ForegroundService`, QR-сканер, `ACTION_SEND`/SAF, быстрая плитка буфера, тачпад, ввод текста и Пульт управления.

## Free, 14-дневный Pro Trial и Pro

Bridge проверяет лицензии **полностью офлайн** по встроенному публичному ключу Ed25519 — никаких аккаунтов, DRM-серверов и постоянных запросов в сеть.

| Тариф | Устройства одновременно | Что входит |
|---|---|---|
| **Free** (навсегда) | До **2 устройств** | Общий курсор и клавиатура, буфер обмена, передача и перетаскивание файлов, базовый MIDI, профили сетей, «Доктор сети», автообновления |
| **Pro Trial** (14 дней) | **Без ограничений** | Все возможности **Pro** автоматически с первого запуска, без регистрации и банковской карты; по окончании мягко переключается на Free, не ломая 2 базовых устройства |
| **Pro** | **Без ограничений** (или от 3) | Всё из Free + **Fleet Control** (громкость, медиа, блокировка/сон/экран, OpenUrl, Ping), **Wake-on-LAN**, opt-in **история буфера обмена**, расширенный MIDI, коммерческое использование |
| **Team** | От **10 устройств** / безлимит | Всё из Pro для команд и студий |

Ключ имеет вид `BRIDGE-PRO-<payload>.<signature>` и активируется в Настройках приложения или командой `bridge license activate <КЛЮЧ>`. Для автоматической выдачи ключей при оплате (Lemon Squeezy, Gumroad, Paddle, YooKassa, Boosty) в репозитории есть готовый zero-dependency сервер [`services/license-webhook/`](services/license-webhook/README.md).

## Быстрый старт

### 1. Установка готовой сборки

Скачайте установщик для вашей ОС со страницы [GitHub Releases](https://github.com/LitrumCoder/Bridge/releases/latest) или с [сайта проекта](https://litrumcoder.github.io/Bridge/):

- **Windows:** `Bridge_*_x64-setup.exe` (рекомендуется: автоматически добавит правила брандмауэра для `47800`, `47801` и `bridged.exe`) или `.msi`.
- **macOS (Apple Silicon):** `Bridge_*_aarch64.dmg`.
- **Linux:** `.AppImage` (поддерживает атомарное самообновление), `.deb` или `.rpm`.
- **Android 10+:** `bridge-v0.2.0-android.apk`.
- **Только демон + CLI:** `bridge-v0.2.0-<platform>.zip` / `.tar.gz`.

Запустите **Bridge** на двух устройствах в одной Wi-Fi/Ethernet-сети. Мастер первого подключения найдёт соседнее устройство автоматически — выберите **«Подключить»** и подтвердите 8-символьный SAS-код (либо отсканируйте QR-код / введите 6-значный код SPAKE2). Если устройства не видят друг друга (например, из-за профиля сети `Public` на Windows или активного VPN), откройте **«Сеть → Доктор сети»**.

### 2. Консольный режим (`bridged` + `bridge`)

Запустите службу `bridged` на каждом компьютере и управляйте ею через CLI `bridge` (для всех команд доступны глобальные флаги `--json` и `--ipc <endpoint>`):

| Команда | Назначение |
|---|---|
| `bridge status` | Текущее устройство, порт, состояние и подключённые пиры с RTT |
| `bridge devices` | Список спаренных устройств, статус подключения и выданные права |
| `bridge nearby` | Устройства рядом в локальной сети (mDNS + UDP Beacon `47801`) |
| `bridge pair --show` | Показать 6-значный SPAKE2-код и QR-ссылку `bridge://pair?…` на 2 минуты |
| `bridge pair --uri "<uri>"` | Сопрячься по отсканированной или скопированной ссылке `bridge://pair?…` |
| `bridge pair <цель> <код>` | Сопрячься по отпечатку из `nearby` или по `IP:PORT` с 6-значным кодом |
| `bridge pair <цель> --confirm` | Запросить сопряжение с подтверждением по 8-символьному SAS-коду (без ввода кода) |
| `bridge pair --pending` | Показать входящие запросы на SAS-сопряжение, ожидающие подтверждения |
| `bridge pair --accept <устройство>` | Принять входящий запрос на сопряжение (по префиксу отпечатка или имени) |
| `bridge pair --decline <устройство>` | Отклонить входящий запрос на сопряжение |
| `bridge unpair <устройство>` | Забыть спаренное устройство и отозвать доверие |
| `bridge permissions <устройство> [--input/--files/--clipboard/--midi on\|off]` | Показать или изменить права спаренного устройства |
| `bridge connect <IP:PORT> <device_id>` | Поддерживать соединение со спаренным устройством по фиксированному адресу |
| `bridge send <устройство> <путь...> [--wait]` | Отправить файлы или папки (флаг `--wait` показывает прогресс до завершения) |
| `bridge transfers` / `bridge cancel\|accept\|decline <id>` | Список передач, отмена, подтверждение или отклонение входящих файлов |
| `bridge diagnose [--repair]` | Запустить «Доктор сети» (`--repair` запускает UAC авто-починку сети и брандмауэра на Windows) |
| `bridge update --check \| --download [--channel stable\|beta] [--out <dir>] [--manifest-url <url>]` | Проверить обновления или скачать установщик с HTTP `Range`-докачкой, проверкой Ed25519 и `SHA-256` |
| `bridge license status \| activate <KEY> \| clear` | Проверить статус Free/Trial/Pro, активировать офлайн-ключ `BRIDGE-PRO-...` или сбросить его |
| `bridge pause \| resume \| leave \| rejoin` | Поставить на паузу, возобновить, выйти из группы или вернуться |
| `bridge profiles` / `bridge profile save <имя> [--auto-join]` / `forget <имя>` | Управление профилями доверенных сетей |
| `bridge logs [--since <seq>]` / `bridge autostart on\|off` / `bridge shutdown` | Журнал демона, автозапуск службы и мягкая остановка `bridged` |

Пример базовой сессии в терминале:

```bash
# Диагностика сети (и при необходимости 1-клик починка на Windows):
bridge diagnose
bridge diagnose --repair

# Сопряжение по SAS-подтверждению:
bridge nearby
bridge pair <префикс-отпечатка> --confirm
# На принимающем ПК:
bridge pair --pending
bridge pair --accept <префикс-отпечатка>

# Лицензия, обновления и отправка файлов:
bridge license status
bridge update --check
bridge send <устройство> ./archive.zip --wait
```

### 3. Android-компаньон

Установите APK (`bridge-v0.2.0-android.apk`) на Android 10+: служба держит соединение в фоне, **Scan QR** или входящий SAS-запрос сопрягает телефон с ПК, вкладка **Пульт** управляет подключёнными ПК (и принимает команды громкости/медиа/OpenUrl/Ping), **Поделиться → Bridge** отправляет файлы в выбранную SAF-папку, а **Тачпад** даёт управление курсором и печать текста.

## Сборка из исходников

Требуется Rust-тулчейн из `rust-toolchain.toml` (`1.99.0`), Node.js 22+ (для десктоп-UI и скриптов) и Android SDK/NDK + JDK 17 (для мобильного клиента).

```bash
# Демон, CLI и базовые крейты:
cargo build --workspace --locked

# Десктоп-UI (в каталоге apps/desktop):
cd apps/desktop
npm ci
npm run build
npx @tauri-apps/cli@2 build

# Android FFI + APK (с установленными cargo-ndk и Android NDK):
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o apps/android/app/src/main/jniLibs build --release --locked -p bridge-ffi
cd apps/android && ./gradlew assembleDebug
```

## Проверки и CI

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo xtask check-deps
cargo deny --locked check bans licenses sources
cargo deny --locked --manifest-path fuzz/Cargo.toml check licenses
cargo deny --locked --manifest-path apps/desktop/src-tauri/Cargo.toml check licenses
cargo llvm-cov --locked -p bridge-protocol -p bridge-core --ignore-filename-regex 'strategy\.rs' --fail-under-lines 85 --summary-only
cargo bench --locked -p bridge-protocol -p bridge-testkit --bench '*' -- --noplot
cargo xtask bench-check
```

Дополнительно в CI и локальной проверке:
- Fuzzing (`cargo +nightly fuzz` по 7 целям в `fuzz/`).
- Нативные платформенные тесты (`x11_native` под Xvfb, `windows_native`, `macos_native`).
- Десктоп-UI (`apps/desktop`): `npm run check:licenses`, `npm run check`, `npx tsc --noEmit -p tsconfig.json`, `npm test`, `npm run e2e`, `tauri-driver`.
- Android: JUnit/Compose unit tests, проверка `uniffi-bindgen` и `connectedDebugAndroidTest` на эмуляторе.
- Сервер вебхуков лицензий (`services/license-webhook`): `npx tsc --noEmit`, `npm test`.
- Выпуск ключей и проверка офлайн-лицензий: `cargo xtask license-keygen`, `cargo xtask sign-license`, `cargo xtask verify-license` (приватный ключ хранится строго вне репозитория).

## Автообновления с GitHub

Десктоп-приложение (вместе со встроенным `bridged`), CLI (`bridge update`) и Android-клиент проверяют и скачивают обновления напрямую из релизов GitHub (`https://github.com/LitrumCoder/Bridge/releases/latest/download/update.json` для `Stable`, pre-releases для `Beta`):

- строгий HTTPS и allowlist доменов (`github.com`, `api.github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`) на каждом редиректе;
- докачка по **HTTP `Range` (`206 Partial Content`)** с откатом при `200`/`416`, кэширование `ETag` (`304 Not Modified`), пропуск версии (`skip_version`) и автоочистка кэша устаревших версий;
- опциональная криптографическая проверка подписи манифеста `update.json.sig` (Ed25519 через `ring`, включается через `UPDATE_SIGNING_KEY` в GitHub Secrets и `BRIDGE_UPDATE_PUBKEY`);
- обязательная сверка `SHA-256` всего файла перед запуском установщика (битые `.part`-файлы удаляются);
- на Windows перед установкой `bridged` мягко останавливается, поддержан тихий режим NSIS (`/S`) с безопасным перезапуском `bridge-app.exe`; на Linux `AppImage` заменяется атомарно с `.bak`-откатом; на Android перед запуском системного установщика сверяется сертификат подписи APK.

Для релизной подписи Android APK (обновление поверх установленного приложения без переустановки) задайте в GitHub Secrets:
`ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`.

## Документация

- [Чек-лист запуска и публикации (`v0.2.0`)](docs/LAUNCH_CHECKLIST.md)
- [Ограничения платформ](docs/LIMITATIONS.md)
- [Чек-лист ручных проверок](docs/MANUAL_TESTS.md)
- [Дорожная карта](docs/ROADMAP.md)
- [Архитектура и модель угроз](docs/ARCHITECTURE.md)
- [Архитектурные решения (ADR)](docs/adr/README.md)
- [Сервер автовыдачи офлайн-лицензий](services/license-webhook/README.md)
- [Сторонние компоненты и лицензии](THIRD_PARTY_NOTICES.md)

## Лицензии зависимостей

Разрешены только пермиссивные лицензии: MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, 0BSD, CC0-1.0. `MPL-2.0` допускается только для перечисленных в `deny.toml` немодифицированных сторонних crates (`option-ext`, `cssparser`, `cssparser-macros`, `dtoa-short`, `selectors` и семейство `uniffi*`). GPL, LGPL и AGPL в runtime-зависимостях запрещены ([ADR-0013](docs/adr/0013-licensing-and-dependencies.md)).
