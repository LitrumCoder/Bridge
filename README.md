# Bridge

Кроссплатформенная система объединения нескольких устройств в одной локальной сети (ПК, ноутбук, телефон) в единое рабочее пространство: общий курсор и клавиатура, буфер обмена, передача и перетаскивание файлов, сетевой MIDI.

**Платформы:** Windows 10/11, macOS 13+, Linux (X11 и Wayland), Android 10+.
**Статус:** **этап 1 завершён (вехи 0–11)**.

## Возможности этапа 1

- **Сеть и безопасность:** QUIC (TLS 1.3 с закреплением SPKI-отпечатков устройств), обнаружение через mDNS и ручное подключение по IP, сопряжение по 6-значному коду SPAKE2 или QR (`bridge://pair?…`), гранулярные права на устройство, отзыв, срок действия доверия (`expires_at`) и запись LAN MAC (`mac_addrs`) в `trust.toml`.
- **Общий курсор, клавиатура и экраны:** бесшовный переход по физическим границам мониторов (с учётом EDID на Windows/macOS/X11 и редактором раскладки в мм), горячие клавиши переключения и игровой блокировки, анти-залипание модификаторов и lock-клавиш, локатор «встряхни мышь», синхронизация раскладки (Windows, macOS Carbon TIS, X11 XKB), обработка Wayland `Deactivated` и запасной режим переключения для композиторов без `InputCapture`.
- **Буфер обмена:** текст, HTML, изображения и файлы (`ClipFormat::FILES` / архив `BFL1`) с ленивой выдачей по требованию и фильтрацией парольных форматов (`ExcludeClipboardContentFromMonitorProcessing`, `org.nspasteboard.ConcealedType`, `EXTRA_IS_SENSITIVE`); нативная поддержка Windows, X11 (`CLIPBOARD` / XFixes / INCR), macOS (`NSPasteboard`) и чистого Wayland (`ext-data-control-v1` / `zwlr-data-control-v1`).
- **Файлы и drag & drop:** докачка по `.bridgepart` + sidecar с проверкой целостности BLAKE3, сохранение mtime, разрешение конфликтов, персистентные исходящие передачи (`transfers/outgoing.tsv`) с автоматическим перепредложением после перезапуска `bridged`, bulk-соединение с LEDBAT-контроллером и бесшовный drag & drop между экранами (Windows OLE с `CFSTR_FILEDESCRIPTORW`/`CFSTR_FILECONTENTS` `IStream` и `CF_HDROP` ≤ 2 ГБ, macOS `NSFilePromiseProvider`, X11 XDND, Wayland fallback в папку загрузок).
- **MIDI:** виртуальные порты и потоковый проброс (Windows loopMIDI, Linux ALSA sequencer, macOS CoreMIDI через `midir`), адаптивный jitter-буфер на стороне приёмника и автоматический сброс нот/педалей при разрыве связи.
- **Профили сетей и состояния:** режимы `Pause` / `Resume` / `Leave` / `Rejoin`, отпечаток сети без разрешений геолокации (IP Helper на Windows, `/proc` на Linux, `sysctl`/`getifaddrs` на macOS) с автовыходом и автовозвратом.
- **Приложения:**
  - Десктоп-UI (`apps/desktop`): Tauri 2 + Svelte 5 (трей, автозапуск, подтверждение входящих файлов, редактор раскладки, MIDI, профили сетей, оверлеи перехода/локатора, журнал, светлая/тёмная тема, ru/en) + NSIS-хуки брандмауэра Windows.
  - Android (`apps/android`): Kotlin + Jetpack Compose, мост Rust через UniFFI (`crates/ffi`), `ForegroundService`, QR-сканер, `ACTION_SEND`/SAF, быстрая плитка буфера, тачпад и ввод текста.

## Быстрый старт на двух устройствах

### 1. Графический интерфейс (Windows, macOS, Linux)

Запустите `Bridge` (`bridge-app`): при необходимости интерфейс сам запустит службу `bridged`. В разделе **«Устройства»** на первом ПК нажмите **«Показать код»** (или покажите QR), а на втором введите код/ссылку `bridge://pair?…` или отсканируйте QR с телефона.

### 2. Консольный режим (`bridged` + `bridge`)

На каждом компьютере запустите демон:

```bash
bridged
```

Сопряжение и управление из CLI:

```bash
# На устройстве B — показать код и QR:
bridge pair --show

# На устройстве A — найти рядом и сопрячься (или указать IP:порт вручную):
bridge nearby
bridge pair <начало-отпечатка> <код>
bridge pair 192.168.1.20:47800 <код>

# Состояние, передача файлов и профили:
bridge status
bridge devices
bridge send <устройство> ./archive.zip ./notes.txt
bridge pause
bridge resume
bridge leave
bridge rejoin
bridge profile save Дом --auto-join
```

### 3. Android-компаньон

Установите APK (`apps/android`), откройте приложение: служба держит соединение в фоне, кнопка **Scan QR** сопрягает телефон с ПК, **Share → Bridge** отправляет файлы, вкладка **Touchpad** управляет курсором и печатью текста на ПК.

## Сборка из исходников

Требуется Rust-тулчейн из `rust-toolchain.toml` (`1.99.0`), Node.js 22 (для десктоп-UI) и Android SDK/NDK 17+ (для мобильного клиента).

```bash
# Демон, CLI и базовые крейты:
cargo build --workspace --locked

# Десктоп-UI (в каталоге apps/desktop):
cd apps/desktop
npm ci
npm run build
npx @tauri-apps/cli@2 build

# Android FFI + APK (на Linux/macOS/Windows с cargo-ndk и NDK):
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

Дополнительно в CI:
- Fuzzing (`cargo +nightly fuzz` по 7 целям в `fuzz/`).
- Нативные платформенные тесты (`x11_native` под Xvfb, `windows_native`, `macos_native`).
- Десктоп-UI: `npm run check:licenses`, `npm run check`, `npx tsc --noEmit -p tsconfig.json`, `npm test`, `npm run e2e`, `tauri-driver`.
- Android: JUnit/Compose unit tests и `connectedDebugAndroidTest` на эмуляторе.

## Автообновления с GitHub

Десктоп-приложение (вместе со встроенным `bridged`) и Android-клиент при запуске автоматически проверяют и скачивают новую версию из релизов GitHub (`https://github.com/LitrumCoder/Bridge/releases/latest/download/update.json`), без лимитов GitHub API:

- строгая проверка HTTPS и allowlist доменов (`github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`) на каждом редиректе;
- обязательная сверка `SHA-256` перед запуском установщика (битые `.part`-файлы удаляются);
- автоматическая синхронизация версий из тега `vX.Y.Z` (`.github/scripts/sync-version.mjs`), включая монотонный `versionCode` на Android;
- автоочистка кэша устаревших версий (`<cache>/bridge/updates/` / `cacheDir/updates/`);
- на Windows перед установкой `bridged` мягко останавливается; на Linux `AppImage` заменяется атомарно с резервной копией `.bak`.

Для обновления Android-APK поверх уже установленного приложения без переустановки добавьте в GitHub Secrets постоянный keystore:
`ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`.

## Документация

- [Архитектура и модель угроз](docs/ARCHITECTURE.md)
- [Архитектурные решения (ADR)](docs/adr/README.md)
- [Ограничения платформ](docs/LIMITATIONS.md)
- [Чек-лист ручных проверок](docs/MANUAL_TESTS.md)
- [Дорожная карта](docs/ROADMAP.md)
- [Сторонние компоненты и лицензии](THIRD_PARTY_NOTICES.md)

## Лицензии зависимостей

Разрешены только пермиссивные лицензии: MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, 0BSD, CC0-1.0. `MPL-2.0` допускается только для перечисленных в `deny.toml` немодифицированных сторонних crates (`option-ext`, `cssparser`, `cssparser-macros`, `dtoa-short`, `selectors`, `uniffi`). GPL, LGPL и AGPL в runtime-зависимостях запрещены ([ADR-0013](docs/adr/0013-licensing-and-dependencies.md)).
