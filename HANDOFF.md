# Bridge — передача работы между сессиями

Читать первым в новой сессии. Исходное ТЗ — в первом сообщении владельца. Его суть закреплена в
`docs/ARCHITECTURE.md`, `docs/adr/`, `docs/ROADMAP.md`. Состояние на 2026-10-27.

## Договорённости с владельцем

- План вех из `docs/ROADMAP.md` утверждён. Каждая веха — это код, тесты, зелёные проверки и коммит.
- Лицензии (ADR-0013):
  - разрешены MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, 0BSD, CC0;
  - MPL-2.0 — только для перечисленных в `deny.toml` немодифицированных crates;
  - системные библиотеки ОС подключаются динамически (glibc, libasound, WebKitGTK);
  - GPL, LGPL, AGPL запрещены.
- Android-мост — UniFFI.
- Владелец просил идти по вехам **без вопросов**. Решения принимать самому, всё записывать в ADR и LIMITATIONS.
- Никаких заглушек под видом готового: только явный `TODO(Mx)` и пункт в ROADMAP. Упёрлись в ограничение
  ОС — описать в `docs/LIMITATIONS.md`.
- Документация пишется по-русски, код и комментарии — по-английски, комментариев мало.
- Рутинное чтение документации и исходников отдавать сабагентам (`model: haiku`).
- API библиотек сверять по исходникам в
  `%USERPROFILE%\.cargo\registry\src\index.crates.io-*\<crate>-<ver>\`, а не по памяти.

## Готово (коммиты в `main`, только локально)

| Веха | Коммит | Что |
|---|---|---|
| 0 | `465382e` | workspace, `deny.toml`, xtask (`check-deps`, `bench-check`), CI |
| 1 | `4b66be2` | протокол: конверт, кадры, Bounded-типы, control-сообщения, версии, golden, proptest, fuzz (`fuzz/`) |
| 2 | `6b40d16` | sans-IO `Core`, Feature/Registry, QUIC (quinn + rustls/ring), netsim, `bridge_node`, IPC, `bridged`, `bridge` |
| 3 | `840e500` | mDNS (`mdns-sd`), SPAKE2-сопряжение по коду и QR, `trust.toml`, права, отзыв, лимиты рукопожатий |
| 4a | `5337dae` | геометрия, InputRouter, KeyTracker, хоткеи, сторож, синхронизация раскладки, фича `input`, mock-платформа |
| 4b | `e27731b` | Windows (LL-хуки + SendInput) и X11 (XInput2 + XTest + RandR), ввод включён в `bridged` |
| 4c | `62e47ce`, `dd1f67a` | macOS (CGEventTap + CGEventPost, онбординг Accessibility; только `clippy --target aarch64-apple-darwin`), Wayland (InputCapture + RemoteDesktop + EIS через `ashpd`/`reis`; на композиторе не проверено) |
| 5 | `bebfe44` | буфер обмена: протокол, фича с ленивой выдачей, Windows и X11 с нативными тестами; macOS и чистый Wayland — `Unsupported` |
| 6a | `aa1ce8c` | движок файлов (докачка, BLAKE3, конфликты, отмена), bulk-соединение с LEDBAT, `bridge send/transfers/cancel` |
| 6b | `df00f89` | перетаскивание: передача кнопки роутером, staging, Windows OLE, X11 XDND (нативный тест), mock-интеграция |
| 7 | `02cd07f` | MIDI: протокол, парсер/трекер/jitter-буфер (proptest), поток проигрывания, Windows WinMM + loopMIDI, Linux ALSA через `dlopen`; p50 3,18 мс |
| 8 | `e5de7e2` | состояния Pause/Leave/Rejoin, `NetworkMonitor`, профили сетей с автовыходом/автовозвратом, тесты на 3 узлах |
| 9 | `08d8b42` | Desktop UI (Tauri 2 + Svelte 5), трей, автозапуск, `Subscribe`, журнал, настройки, подтверждение файлов, MIDI-настройки, оверлеи, Wayland fallback, Vitest/Playwright/`tauri-driver` CI |
| 10 | `5e4ff1d` | Android: `crates/ffi` (UniFFI 0.32.2), X11 `X11Injector::text`, `apps/android` (Compose, ForegroundService `connectedDevice`, QR, Share/SAF, буфер/Tile, тачпад+клавиатура), JUnit/Compose/FFI + Android CI |
| macOS-final | `454b97e` | `NSPasteboard` (lazy provider + concealed filter), `MacDragSource`/`MacDropTarget` (`NSDraggingDestination` + `NSFilePromiseProvider`), CoreMIDI (`midir` virtual ports), `sysctl`/`getifaddrs` `NetworkMonitor`, Carbon TIS раскладка, IOKit Caps Lock, цикл `NSApplication`, `macos_native.rs`, CI `macos-latest` |
| Stage-4 TODOs | `7898ce6` | Wayland `Deactivated`, X11 XKB раскладка, Windows EDID, виртуальные файлы Windows (`FILEDESCRIPTORW`/`FILECONTENTS` `IStream`) + `ClipFormat::FILES` в буфере, Wayland буфер (`ext-data-control-v1`/`zwlr-data-control-v1`), персистентные передачи через перезапуск `bridged`, `mac_addrs`/`expires_at` в `trust.toml`, 4 доп. fuzz-цели, бенчмарк `file_transfer`, `apps/desktop/scripts/check-licenses.mjs`, `THIRD_PARTY_NOTICES.md` |
| 11 | `083b837` | выпуск этапа 1: актуализация `README.md`, `.github/release-notes.md`, `MANUAL_TESTS.md`, `LIMITATIONS.md`, `ROADMAP.md`, статусы всех ADR (`0001`–`0016`), правило брандмауэра в NSIS (`hooks.nsh`), `xtask bench-check` и полные проверки |
| Auto-Update | (готово к коммиту) | автообновления из GitHub Releases через статический `update.json` + `SHA256SUMS` (без лимитов API, allowlist HTTPS-хостов, синхронизация версий и `versionCode`, встроенный `bridged` sidecar, Android `FileProvider` + signing config), Desktop UI/Settings и Android Compose UI, плюс фикс `fuzz.yml` (`--target x86_64-unknown-linux-gnu`, 7 целей, еженедельно) |

Задержка ввода через QUIC на loopback: p50 72 мкс, p99 119 мкс. Передача 4 МиБ по loopback (QUIC + BLAKE3): медиана 29,5 мс (цель `max_ns = 100000000`). Покрытие `bridge-protocol` + `bridge-core` — 93,03%.
Bulk с LEDBAT (горло 40 Мбит/с, очередь 1 МБ): p99 пинга 15,7 мс при базовых 13,1 мс; стандартный контроллер — 203 мс.

## Следующее: ручная приёмка и этап 2

- **Этап 1 (вехи 0–11) завершён.**
- Перед публикацией тега `v*` (`.github/workflows/release.yml`): при необходимости пройти ручной чек-лист из `docs/MANUAL_TESTS.md` на реальной технике (Windows / macOS / Wayland / Android), затем выполнить `git push` и создать тег.
- Дальнейшее развитие — по списку точек расширения этапа 2 в `docs/ROADMAP.md`.

## Окружение и подводные камни

- **git** есть только в WSL: `wsl -e bash -c "cd '/mnt/d/клодик/bridge' && git ..."`. Коммит — через скрипт-файл
  с сообщением из файла (`git commit -F`).
- **Remote**: `origin` = `git@github.com:LitrumCoder/Bridge.git` (публичный). Push — только по просьбе владельца.
  Автор коммитов — `Lytrum <116316417+LitrumCoder@users.noreply.github.com>` (личную почту в истории не светить).
- **Релиз**: тег `v*` → `.github/workflows/release.yml` собирает `bridged`/`bridge` и приложение под Windows/Linux/macOS.
- **Rust** 1.99.0 закреплён в `rust-toolchain.toml`. В WSL: `source ~/.cargo/env; export CARGO_TARGET_DIR=~/bridge-target`.
  Nightly и cargo-fuzz в WSL установлены.
- **PowerShell 5.1**:
  - не переписывать UTF-8 файлы через `Get-Content`/`Set-Content` — правки через Edit/Write;
  - `py -3 -c` с кавычками ломается — писать .py/.sh/.ps1 в scratchpad;
  - .ps1 с кириллическими путями сохранять с BOM или передавать путь параметром.
- **Python** — `py -3`; `python3` — заглушка из Store.
- **cargo-deny** на Windows не скачивает базу advisories (нет git). Локально проверять
  `cargo deny check licenses bans sources`, advisories — в CI.
- **Платформенные тесты** (опциональные):
  - Windows: `BRIDGE_PLATFORM_TESTS=1 cargo test -p bridge-platform --features mock --test windows_native -- --test-threads=1`;
  - X11 в WSLg: `DISPLAY=:0 BRIDGE_X11_TESTS=1 cargo test -p bridge-platform --features mock --test x11_native -- --test-threads=1`
    (тесты двигают один курсор — только последовательно);
  - mDNS: `BRIDGE_MDNS_TEST=1`.
- **Демоны с вводом** на этой машине не запускать парами: два набора хуков на одном рабочем столе мешают
  пользователю. Дымовые тесты двух `bridged` — только с `--no-input`.
- **Права в WSL**: `sudo` с паролем, поэтому пакеты (xvfb, libasound2-dev) ставит владелец.
- **Диск C: был заполнен до 0 байт.** Виртуальный диск WSL (`ext4.vhdx`, 20 ГБ) не смог расти, и git в WSL
  падал с `Input/output error`. Помогли `wsl --shutdown` и чистка `~/bridge-target/*/incremental`. В WSL
  собирать с `CARGO_INCREMENTAL=0`. Если git в WSL снова даёт I/O error — проверить свободное место на C:.
- **Нативные Windows-тесты** трогают живой рабочий стол. Пока владелец работает за машиной (или включён экран
  блокировки), `SendInput` и захват буфера иногда отказывают. По отдельности тесты проходят.
- **Сетевой симулятор на Windows**: тесты с bulk-трафиком вызывают `bridge_testkit::fine_timers()`
  (`timeBeginPeriod(1)`). Иначе шаг таймера 15,6 мс выглядит для LEDBAT как очередь.
- **Полный прогон перед коммитом**:
  1. `cargo fmt --all`;
  2. `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`;
  3. `cargo test --workspace --locked`;
  4. `cargo xtask check-deps`;
  5. `cargo deny ... licenses bans sources`;
  6. `cargo llvm-cov -p bridge-protocol -p bridge-core --ignore-filename-regex 'strategy\.rs' --fail-under-lines 85`;
  7. нативные тесты (Windows, X11 в WSLg) — для вех, где менялась платформа;
  8. то же самое в WSL.
- **Раскладка экранов в тестах.** Чей экран окажется справа, зависит от того, чья версия раскладки победит.
  Тесты определяют направление по раскладке (`testkit/tests/input.rs::direction`).
