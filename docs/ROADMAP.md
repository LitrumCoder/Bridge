# Bridge — дорожная карта

## Этап 1 (`v0.1.0`): фундамент — завершено

Каждая веха этапа 1 закрыта кодом, автотестами, зелёным CI и описанием ручной приёмки в [MANUAL_TESTS.md](MANUAL_TESTS.md).

| # | Веха | Содержание | Статус |
|---|---|---|---|
| 0 | **Каркас и CI** | Workspace, `deny.toml`, `rustfmt.toml`, `clippy.toml`, `xtask`, CI-матрица Win/macOS/Linux | готово (`465382e`) |
| 1 | **Протокол** | `Envelope`, кадрирование, `Bounded*`-типы, сообщения ядра, golden-файлы, proptest, fuzz-цели | готово (`4b66be2`) |
| 2 | **Ядро и транспорт** | `Core`, `FeatureRegistry`, `ChannelScheduler`, синхронизация часов, QUIC (quinn + rustls/ring) с закреплением SPKI, `testkit::netsim`, IPC, `bridged`, `bridge` | готово (`6b40d16`) |
| 3 | **Обнаружение и сопряжение** | mDNS, ручной IP, SPAKE2 по 6-значному коду, QR, хранилище доверия, права, отзыв | готово (`840e500`) |
| 4a | **Ввод: логика** | Геометрия, `InputRouter`, `KeyTracker`, хоткеи, замена модификаторов, раскладка, «встряхни мышь» | готово (`5337dae`) |
| 4b | **Ввод: Windows и X11** | LL-хуки + `SendInput`; XI2 + XFixes-барьеры + XTest; `ScreenInfo` (EDID), нативные тесты | готово |
| 4c | **Ввод: macOS и Wayland** | `CGEventTap`/`CGEventPost`, онбординг Accessibility; Wayland InputCapture/RemoteDesktop + EIS, `Deactivated`, запасной режим | готово (`dd1f67a`) |
| 5 | **Буфер обмена** | Нативные Win (`CF_HDROP`), X11 (`CLIPBOARD`/XFixes/INCR), macOS (`NSPasteboard`) и чистый Wayland (`ext-data-control-v1`/`zwlr-data-control-v1`), ленивая выдача, фильтр паролей | готово (`bebfe44`+) |
| 6a | **Файлы: движок** | Докачка `.bridgepart` + sidecar, BLAKE3, валидатор путей, конфликты, mtime, bulk LEDBAT, персистентные исходящие передачи | готово (`aa1ce8c`+) |
| 6b | **Файлы: перетаскивание** | Windows OLE (`CF_HDROP` ≤ 2 ГБ и виртуальные `IStream`), macOS `NSFilePromiseProvider`, X11 XDND, Wayland fallback | готово (`df00f89`+) |
| 7 | **MIDI** | Протокол MIDI, трекер нот, адаптивный jitter-буфер, Windows WinMM/loopMIDI, Linux ALSA (`dlopen`), macOS CoreMIDI (`midir`) | готово (`02cd07f`+) |
| 8 | **Состояния и профили сетей** | `DeviceStateMachine` (Pause/Resume/Leave/Rejoin), `NetworkMonitor` (Win/Linux/macOS), `profiles.toml`, автовыход и автовозврат | готово (`e5de7e2`+) |
| 9 | **Десктоп-UI** | Tauri 2 + Svelte 5 (трей, автозапуск, редактор раскладки в мм, оверлеи, журнал, NSIS-хуки брандмауэра, Vitest/Playwright/tauri-driver) | готово (`08d8b42`+) |
| 10 | **Android** | Kotlin + Compose, `crates/ffi` (UniFFI 0.32.2), Foreground Service, QR, Share/SAF, быстрая плитка буфера, тачпад, клавиатура | готово (`5e4ff1d`+) |
| 11 | **Выпуск этапа 1** | Документация, релизный контур GitHub Actions, `THIRD_PARTY_NOTICES.md`, `xtask bench-check`, базовый автообновлятор | готово (`7898ce6`+) |

---

## Этап 2 (`v0.2.0`): коммерческий релиз Ultra-Max — завершено

| Трек | Содержание | Статус |
|---|---|---|
| **Zero-Friction LAN & Network Doctor** | Двухуровневое обнаружение mDNS + UDP LAN Beacon (`47801`), мгновенный ре-анонс при смене сети, VPN-safe классификация интерфейсов (`xray`, `sing-box`, `wireguard`, `tailscale`, WSL/Docker), Happy Eyeballs перебор адресов, автообновление DHCP IP, входящее подтверждение сопряжения по 8-символьному SAS (`--confirm`/`--pending`/`--accept`/`--decline`), «Доктор сети» (`bridge diagnose`), 1-клик UAC авто-починка Windows (`Private` + Firewall `47800`/`47801`/`bridged.exe`), аудит `CREATE_NO_WINDOW`, консолидация CI на macOS | готово |
| **Fleet Control, WoL & Clipboard History** | `FeatureId::CONTROL` и `PermissionId::CONTROL`, протокол `crates/protocol/src/fleet.rs` (golden + proptest), `crates/features/control`, нативные контроллеры Windows (WASAPI/Win32), macOS (`osascript`/`pmset`/`NSEvent`), Linux (`wpctl`/`pactl`/`playerctl`/`loginctl`/`systemctl`/`xset`/`xdg-open`) и Android (`AudioManager`/`KeyEvent`/`Intent`), Wake-on-LAN (`wol.rs`, автосохранение LAN MAC в `trust.toml`), opt-in история буфера обмена (20 текстовых записей в RAM, строго без паролей) | готово |
| **Sky, Honey & Ink UI (Desktop + Android)** | Фирменный визуальный язык **Day Sky** (светлая) / **Dusk Hive** (тёмная), оригинальные авторские SVG/VectorDrawable иконки, комикс-подсказки и оверлеи, мастер первого подключения, Пульт управления Fleet Control, «Доктор сети» в интерфейсе, экран лицензии и карточка обновлений, обновлённые иконки приложений | готово |
| **Офлайн Ed25519-лицензирование и вебхук** | Крейт `crates/license` (`BRIDGE-PRO-...`, проверка через `ring` без сети), 14-дневный Pro Trial, честный Free (до 2 одновременных устройств + вся база), `bridge license status/activate/clear`, утилиты `cargo xtask license-keygen / sign-license / verify-license`, zero-dependency вебхук-сервер `services/license-webhook/` (Cloudflare Workers + Node 22+, Lemon Squeezy / Gumroad / Paddle / YooKassa / Boosty) | готово |
| **Улучшенный автообновлятор** | HTTP `Range` (`206 Partial Content`) докачка с откатом `200`/`416`, `ETag`/`304 Not Modified`, скорость и ETA, каналы `Stable`/`Beta`, `skip_version`, опциональная Ed25519-подпись манифеста `update.json.sig`, тихое обновление NSIS на Windows, атомарный `.bak`-откат `AppImage`, сверка сертификата подписи APK и проверка `canRequestPackageInstalls()` на Android, CLI `bridge update` | готово |
| **Дистрибуция, лендинг и запуск** | Статический лендинг `site/` (RU/EN, Day Sky/Dusk Hive, GitHub Pages, `privacy.html`/`terms.html`), пакеты `packaging/` (Winget, Scoop, MSIX, Homebrew Cask, AppStream/Flathub, AUR), маркетинговый пакет `marketing/` и `docs/LAUNCH_CHECKLIST.md` | готово |

---

## Задел на `v0.3.0+`

Приоритеты следующих релизов (после живой обратной связи пользователей `v0.2.0`):

1. **Повышенные права и защита ключей на ОС:**
   - Windows: опциональная служба SYSTEM для работы с окнами администратора и UAC-диалогами ([ADR-0005](adr/0005-input-capture-and-injection.md)).
   - Хранение закрытого ключа устройства в системном хранилище: macOS Keychain, Windows DPAPI, Linux Secret Service ([ADR-0004](adr/0004-identity-and-pairing.md)).
   - Windows 11 25H2+: нативные виртуальные порты через Windows MIDI Services вместо ручной настройки loopMIDI.
2. **Аудио и периферия:**
   - Потоковое аудио между устройствами и режим «звук за курсором» поверх канала `RealtimeMedia` (QUIC datagrams).
   - Автопереключение Bluetooth-наушников вслед за активным экраном.
3. **Новые транспорты и мобильные сценарии:**
   - Прямой транспорт по USB-кабелю и Wi-Fi Direct, а также опциональный self-hosted relay для работы между разными подсетями.
   - Android: управление курсором на телефоне с ПК через `AccessibilityService` (`InputInjector`) и поддержка MIDI на Android.
   - Синхронизация папок и быстрый поиск файлов по группе устройств на базе текущего файлового движка.
4. **Платформенная полировка и CLI:**
   - CLI-управление Fleet Control (`bridge control ...`) и флаг `--control` в `bridge permissions`.
   - Wayland: автотесты CI в реальном композиторе ([ADR-0015](adr/0015-wayland.md)) и синхронизация раскладки по мере поддержки в `xdg-desktop-portal`.
   - MIDI 2.0 / UMP ([ADR-0009](adr/0009-midi.md)), XDS (direct save) для X11 ([ADR-0008](adr/0008-drag-and-drop.md)), гостевой режим по QR со сроком действия, веб-клиент WebRTC и плагины (`FeatureId ≥ 32768`).

---

## Точки расширения и их состояние

| Функция | Точка расширения в архитектуре | Статус |
|---|---|---|
| Сопряжение сравнением SAS-кода | Симметричный 8-символьный SAS, связанный с TLS-идентичностями обеих сторон | **Реализовано в `v0.2.0`** |
| Wake-on-LAN | `mac_addrs` в `trust.toml`, автосбор из телеметрии, `crates/daemon/src/wol.rs` | **Реализовано в `v0.2.0`** |
| Общая история буфера обмена | Opt-in кольцевой буфер в RAM демона с фильтром `concealed`/`sensitive` | **Реализовано в `v0.2.0`** |
| Пульт управления устройствами | `FeatureId::CONTROL`, `PermissionId::CONTROL`, `DeviceController` | **Реализовано в `v0.2.0`** |
| Bluetooth LE, Wi-Fi Direct, кабель, relay | `Transport` + `TransportCaps`, разделение `Discovery` и транспорта | Задел `v0.3.0+` |
| Автовыбор канала и бесшовное переключение | `ChannelScheduler`, `PeerSession`, `session_id` и `resume` в `ClientHello` | Задел `v0.3.0+` |
| Звук между устройствами, «звук за курсором» | Класс канала `RealtimeMedia`, событие перехода курсора для фич | Задел `v0.3.0+` |
| Автопереключение Bluetooth-наушников | Событие перехода курсора + новый трейт платформы | Задел `v0.3.0+` |
| Телефон как второй экран | Виртуальный экран в `ScreenInfo` (геометрия не привязана к ОС) | Задел `v0.3.0+` |
| Курсор на Android через Accessibility | `InputInjector` для Android | Задел `v0.3.0+` |
| Гостевой режим по QR | Открытый набор прав + `expires_at` в `trust.toml` | Задел `v0.3.0+` |
| Плагины и внешние интеграции | Диапазон `FeatureId ≥ 32768`, версионированный IPC-API демона | Задел `v0.3.0+` |
| Синхронизация папок, поиск по устройствам | Движок файлов с докачкой и BLAKE3 | Задел `v0.3.0+` |
| Веб-клиент WebRTC | Дополнительная реализация `Transport` | Задел `v0.3.0+` |

## Заметки по известным инженерным компромиссам

- Закрытие соединения после `Reject`/`Unpaired` ждёт досылки управляющего потока с паузой 50 мс; при RTT > 50 мс сообщение может не успеть дойти, но код закрытия и причина всегда доставляются в `CONNECTION_CLOSE`.
- Весь платформенный стек macOS собирается и тестируется на `macos-latest` в GitHub Actions; ручная приёмка на физическом Mac описана в [MANUAL_TESTS.md](MANUAL_TESTS.md).
