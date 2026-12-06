# Bridge — дорожная карта

## Этап 1: вехи

Каждая веха = код + тесты + зелёный CI + коммит. Веха не закрывается, пока её пункты в
[MANUAL_TESTS.md](MANUAL_TESTS.md) не описаны (выполнить их может только владелец на реальных устройствах).

| # | Веха | Содержание | Готово, когда |
|---|---|---|---|
| 0 | **Каркас и CI** | Workspace со всеми crates (трейты, пустые реализации с явными `TODO`), `deny.toml`, `rustfmt.toml`, `clippy.toml`, `xtask` (проверка направлений зависимостей, сравнение бенчмарков с целями), GitHub Actions: матрица Win/macOS/Linux, fmt, clippy `-D warnings`, deny, тесты, покрытие (порог включается с вехи 1) | CI зелёный на трёх ОС; `cargo deny` проходит с утверждёнными исключениями |
| 1 | **Протокол** | `Envelope`, кадрирование, `Bounded*`-типы, сообщения ядра (Hello/Reject/State/Permissions/Layout/ClockSync), версии и согласование фич, коды закрытия; golden-файлы; proptest round-trip; fuzz-цели | покрытие `protocol` ≥ 85%, fuzz-smoke без паник |
| 2 | **Ядро и транспорт** | `Core` (сессии, рукопожатие, маршрутизация), `FeatureRegistry`, `FeatureCx`, `ChannelScheduler`, синхронизация часов; `Transport`/`Connection`, QUIC (quinn + rustls/ring), верификаторы с закреплением отпечатков, interactive/bulk ALPN; `testkit::netsim` (виртуальный UDP-сокет для настоящего QUIC — заменил запланированный `mem`-транспорт: тесты идут на реальном стеке); `bridge_node`, IPC, `bridged`, `bridge status/devices/connect/shutdown` | 2–3 узла рукопожатие на loopback; тест «несовместимая версия»; netsim-разрывы → переподключение |
| 3 | **Обнаружение и сопряжение** | mDNS, ручной IP, ключи и сертификаты, SPAKE2 по коду, QR, хранилище доверия, права, отзыв, `bridge pair` | тесты: сопряжение, неверный код, MITM-прокси, отказ неспаренному, отзыв |
| 4a | **Ввод: логика** | Геометрия, `InputRouter`, `KeyTracker`, хоткеи, замена модификаторов, синхронизация раскладки, «встряхни мышь»; фича `input` на mock-платформе | proptest геометрии и залипаний; интеграционный переход туда-обратно; netsim без залипаний; бенчмарк задержки ввода |
| 4b | **Ввод: Windows и X11** | LL-хуки + `SendInput`; XI2 + XFixes-барьеры + XTest; `ScreenInfo`; оверлеи краёв | Xvfb-тесты в CI; Windows-тесты инъекции на раннере; ручная проверка Win↔Linux |
| 4c | **Ввод: macOS и Wayland** | CGEventTap + CGEventPost, онбординг Accessibility; порталы + reis, запасной режим по хоткею | сборка и юнит-тесты в CI; ручная проверка (у разработчика нет Mac — проверяет владелец) |
| 5 | **Буфер обмена** | Нативные реализации Win/macOS/X11/Wayland, отложенная выдача, лимиты, фильтр паролей | интеграционный тест буфера; платформенные тесты Win/X11/macOS |
| 6a | **Файлы: движок** | Передача, докачка, BLAKE3, валидатор путей, конфликты, отмена, mtime, LEDBAT-контроллер bulk, `bridge send` | тесты из п.6 ТЗ; netsim: докачка, p99 ввода при 2 ГБ |
| 6b | **Файлы: перетаскивание** | Сначала spike `DoDragDrop` под `SendInput`; затем Windows OLE, macOS file promises, X11 XDND, Wayland — сохранение в папку | интеграционный drag на mock; ручная проверка «в окно DAW» |
| 7 | **MIDI** | Spike Windows MIDI Services; jitter-буфер, трекер нот, виртуальные порты macOS/ALSA/WMS/loopMIDI-режим | netsim: порядок и полнота; бенчмарк задержки/джиттера; ручная проверка с DAW |
| 8 | **Состояния и «Отключиться»** | Pause/Leave/Rejoin, схлопывание раскладки, `NetworkMonitor`, профили сетей, автовыход/автовозврат | интеграционные Pause/Leave/возврат на 3 узлах |
| 9 | **Десктоп-UI** | Tauri + Svelte: трей, все разделы, редактор раскладки, темы, ru/en | Vitest, Playwright (mock IPC), tauri-driver e2e |
| 10 | **Android** | Compose, Foreground Service, мост к Rust, QR, «Поделиться», приём в папку, буфер, тачпад | JUnit, Compose UI-тесты, тест моста в CI; ручная проверка на телефоне |
| 11 | **Выпуск этапа** | README (установка, сборка, запуск на двух устройствах), MANUAL_TESTS, LIMITATIONS, итоговые пороги бенчмарков | критерии готовности этапа из ТЗ |

## Точки расширения под будущее

| Будущая функция | Точка расширения на этапе 1 |
|---|---|
| Bluetooth LE, Wi-Fi Direct, кабель, relay | `Transport` + `TransportCaps`; модули `transport/{ble,wifi_direct,cable,relay}.rs` с `TODO`; `Discovery` отделён от транспорта |
| Автовыбор канала и бесшовное переключение | `ChannelScheduler` (класс канала → транспорт), `PeerSession` отделён от соединения, `session_id` и `resume` в `ClientHello` |
| Звук между устройствами, «звук за курсором» | Класс канала `RealtimeMedia` (datagrams с FeatureId), событие «курсор перешёл на устройство» уже публикуется фичам |
| Автопереключение Bluetooth-наушников | То же событие + трейт платформы (новый) |
| Wake-on-LAN | MAC-адреса интерфейсов пира сохраняются в хранилище доверия с этапа 1 |
| Телефон как второй экран | Экран без физического устройства в `ScreenInfo` (виртуальный экран), геометрия уже не привязана к ОС |
| Проброс периферии, уведомления и звонки, история буфера, Ableton Link, Stream Deck, проброс портов, GPU, автоматизация | Новые фичи за трейтом `Feature`, свои `FeatureId` и `PermissionId` |
| Плагины и API | Диапазон `FeatureId ≥ 32768`, IPC-API демона версионирован |
| Гостевой режим по QR | Права — открытый набор, в записи доверия есть срок действия (`expires_at`) |
| Веб-клиент WebRTC | Ещё одна реализация `Transport` |
| Курсор на Android через Accessibility | `InputInjector` для Android (сейчас отсутствует — явно) |
| Синхронизация папок, поиск по устройствам | Движок файлов с докачкой и хешами — основа |
| Команды на естественном языке | IPC-API демона |

## Статус вех

| Веха | Статус |
|---|---|
| 0 | готово, коммит `465382e` |
| 1 | готово, коммит `4b66be2` |
| 2 | готово, коммит `6b40d16` |
| 3 | готово, коммит `840e500` |
| 4a | готово, коммит `5337dae` |
| 4b | готово (см. git log): Windows (LL-хуки, `SendInput`, мониторы с DPI, раскладка, lock-клавиши), X11 (XInput2 raw, grab, XTest, RandR), таблицы HID ↔ set 1 / evdev, `bridged` включает ввод сам; нативные тесты: Windows (`BRIDGE_PLATFORM_TESTS=1`), X11 под Xvfb/WSLg. Оверлеи (подсветка края, локатор) перенесены в веху 9 — их рисует UI-процесс |
| 4c | готово, коммит `dd1f67a`: macOS (`CGEventTap` с подавлением, `CGEventPost` в HID-tap, `CGDisplay*`, онбординг Accessibility; проверено `cargo clippy --target aarch64-apple-darwin`, на Mac не запускалось), Wayland (барьеры InputCapture + EIS receiver, RemoteDesktop + EIS sender, restore token; на композиторе не проверено), выбор бэкенда по `XDG_SESSION_TYPE` |
| 5 | готово, коммит `bebfe44` (+ Wayland и `FILES` позже): протокол буфера, фича с ленивой выдачей, `ClipFormat::FILES`, mock + интеграционные тесты, Windows (`CF_HDROP`, исключение из журнала Win+V), X11 (`CLIPBOARD`/`text/uri-list`, XFixes, INCR), macOS (`NSPasteboard` в `macOS-final`) и Wayland (`ext-data-control-v1`/`zwlr-data-control-v1`) |
| 6a | готово, коммит `aa1ce8c`: протокол файлов с валидацией путей, движок (ведёт приёмник, до 4 файлов параллельно, докачка по `.bridgepart` + sidecar, BLAKE3, `Restart` при изменении источника, отмена, mtime, конфликты `имя (1)`), bulk-соединение с LEDBAT-контроллером, `bridge send/transfers/cancel`; интеграционные тесты на netsim и тест p99 ввода под нагрузкой (24 МБ; 2 ГБ — `BRIDGE_LONG_TESTS=1`) |
| 6b | готово, коммит `df00f89` (+ виртуальные файлы позже): роутер передаёт зажатую кнопку при перетаскивании файлов, `DragOffer`/`DragResult`, staging с ожиданием завершения, mock + интеграционный drag (сброс, отмена, «передумал»); Windows OLE (`CF_HDROP` ≤ 2 ГБ и виртуальные файлы `CFSTR_FILEDESCRIPTORW`/`CFSTR_FILECONTENTS` `IStream`), X11 XDND обеих ролей с нативным тестом. Spike `DoDragDrop` под `SendInput` и «в окно DAW» — ручные проверки D1–D6 |
| 7 | готово, коммит `02cd07f`: протокол MIDI с проверкой сообщений, парсер/трекер нот/jitter-буфер в ядре (proptest), фича с потоком проигрывания и отпусканием нот при разрыве, Windows (WinMM + loopMIDI; spike WMS: нужен SDK — TODO), Linux (ALSA через `dlopen`, на живой системе не проверено); netsim: порядок и полнота при потерях 5 %; задержка p50 3,18 мс / p99 4,0 мс с буфером 3 мс, бенчмарк `midi/note_instrument_to_daw_loopback` |
| 8 | готово, коммит `e5de7e2`: `DeviceStateMachine` (Pause/Resume/Leave/Rejoin, сеть с дебаунсом 3 с, профили с `auto_join`), `NetworkMonitor` (Windows IP Helper, Linux `/proc`), `profiles.toml`, выход с `LEAVING` без передозвона, возврат с дозвоном, фичи на паузе, `bridge pause/resume/leave/rejoin/profiles/profile`; интеграционные тесты на 3 узлах |
| 9 | готово, коммит `08d8b42`: Tauri 2 + Svelte 5 (трей, автозапуск `bridged` и UI, подписка `Subscribe`, 7 разделов включая «Журнал», SVG-редактор раскладки с правкой размеров в мм, подтверждение входящих файлов, выбор MIDI-портов и jitter-буфера, оверлеи перехода и локатора, запасной режим Wayland, проверка UID на Unix IPC, Vitest + Playwright + `tauri-driver` в CI) |
| 10 | готово, коммит `5e4ff1d`: `crates/ffi` на UniFFI 0.32.2 (`BridgeNode`, `AndroidClipboard`, `TouchpadFeature`), ввод текста на X11 через временные keysym (`X11Injector::text`), `Remap::relative_source` для устройств без `Enter`, `apps/android` (Kotlin + Jetpack Compose, Foreground Service `connectedDevice`, `MulticastLock`, `NetworkCallback`, CameraX + ZXing QR, `ACTION_SEND`/`ACTION_SEND_MULTIPLE`, SAF-экспорт, `ClipboardTileService`, тачпад и клавиатура), JUnit + Compose + JNI-интеграционные тесты и Android CI (cargo-ndk + эмулятор) |
| macOS-final | готово, коммит `454b97e`: `NSPasteboard` с `org.nspasteboard.ConcealedType` и ленивой выдачей, перетаскивание (`NSDraggingDestination` + `NSFilePromiseProvider`), виртуальные MIDI-порты CoreMIDI (`midir`), `NetworkMonitor` (`sysctl NET_RT_DUMP`/`NET_RT_FLAGS` + `getifaddrs`), синхронизация раскладки (Carbon Text Input Sources), Caps Lock через IOKit `IOHIDSetModifierLockState`, цикл `NSApplication` в `bridged`, нативные тесты и матрица CI `macos-latest` (подпись/нотаризация релиза — через опциональные секреты Apple) |
| Stage-4 TODOs | готово, коммит `7898ce6`: Wayland `Deactivated`, X11 XKB раскладка, Windows EDID, виртуальные файлы Windows (`FILEDESCRIPTORW`/`FILECONTENTS` `IStream`) + `ClipFormat::FILES` буфера, Wayland буфер (`ext-data-control-v1`/`zwlr-data-control-v1`), персистентные передачи через перезапуск `bridged`, `mac_addrs`/`expires_at` в `trust.toml`, 4 доп. fuzz-цели, бенчмарк `file_transfer`, `apps/desktop/scripts/check-licenses.mjs` + `THIRD_PARTY_NOTICES.md` |
| 11 | готово (см. git log): актуализированы `README.md`, `.github/release-notes.md`, `HANDOFF.md`, `LIMITATIONS.md`, `MANUAL_TESTS.md`, статусы всех ADR; добавлены NSIS-хуки брандмауэра Windows (`apps/desktop/src-tauri/windows/hooks.nsh`), полная проверка бенчмарков (`xtask bench-check`) и релизного контура |

## Блок macOS в конце этапа (реализован)

У владельца нет локального Mac, поэтому весь оставшийся код macOS написан под кросс-проверку `cargo clippy --target aarch64-apple-darwin` и проверяется в GitHub Actions на `macos-latest`:

- буфер обмена (`NSPasteboard`, опрос `changeCount`, data provider, `org.nspasteboard.ConcealedType`) — готово;
- перетаскивание (`NSDraggingDestination` + `NSFilePromiseProvider`), виртуальные MIDI-порты CoreMIDI, `NetworkMonitor` (`sysctl`/`getifaddrs`) — готово;
- синхронизация раскладки (Text Input Sources), Caps Lock через IOKit `IOHIDSetModifierLockState`, цикл `NSApplication` в `bridged` — готово;
- сборка Tauri-приложения на `macos-latest` в CI; подпись/нотаризация в `release.yml` включаются при заданных Apple secrets (иначе сборка идёт без подписи).

## Отложено с этапа 1 (явные TODO)

- Windows: опциональная служба SYSTEM для окон с повышенными правами и UAC (ADR-0005).
- Закрытие соединения после `Reject`/`Unpaired` ждёт досылки управляющего потока с паузой 50 мс
  (подтверждения доставки в трейте `SendStream` нет); при RTT > 50 мс сообщение может потеряться,
  но код закрытия и причина всё равно доходят в `CONNECTION_CLOSE`.
- Хранение закрытого ключа в Keychain / DPAPI / Secret Service (ADR-0004).
- Сопряжение сравнением SAS-кода (ADR-0004).
- XDS (direct save) для X11 (ADR-0008).
- MIDI 2.0 / UMP (ADR-0009).
- CI с реальным Wayland-композитором (ADR-0015).
- Wayland: раскладка и Lock-клавиши (нет в порталах).
- MIDI на Android.
