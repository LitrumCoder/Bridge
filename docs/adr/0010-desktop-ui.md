# ADR-0010. Десктоп-UI: Tauri 2 + Svelte 5

Статус: Принято, реализовано (веха 9).

## Контекст

UI — трей, разделы (устройства и сопряжение, раскладка экранов, файлы, MIDI, сеть, журнал, настройки),
светлая/тёмная тема, ru/en. Закрытие UI не останавливает демон. Стек задан: Tauri 2 + TypeScript,
фреймворк — на выбор.

## Решение

- **Tauri 2.12** (трей в ядре за feature `tray-icon`), плагины стабильной ветки 2.x: `single-instance`,
  `dialog`. От `tauri-plugin-autostart` отказались в пользу лёгкой регистрации автозапуска в `bridged`
  и UI без лишних зависимостей (Windows `HKCU\...\Run`, Linux `systemd --user` / XDG autostart, macOS
  `LaunchAgent`).
- **Svelte 5** (руны) + TypeScript + Vite.
  - Почему не React: больше рантайм, больше шаблонного кода для частых обновлений метрик (задержка,
    джиттер, прогресс), без выигрыша для небольшой программы.
  - Почему не SolidJS: схожая реактивность, но меньше экосистема компонентного тестирования; Svelte 5
    компилируется в маленький бандл и имеет зрелый `@testing-library/svelte`.
- Rust-часть Tauri — только IPC-клиент демона (`crates/ipc`), автозапуск `bridged` при отсутствии,
  подписка `Request::Subscribe` на поток `UiEvent`, трей и прозрачные click-through оверлеи
  (`overlays.rs`: подсветка перехода, локатор «встряхни мышь», прогресс).
- Редактор раскладки — SVG с перетаскиванием блоков устройств, прилипанием краёв, масштабом в мм,
  ручной правкой физического размера экранов и серым отображением устройств в `Paused`/`Left`.
- Локализация: свой типизированный словарь (`ru.ts`, `en.ts` с проверкой ключей компилятором TypeScript и Vitest).
- Тема: CSS-переменные, следование системной теме + ручной выбор (`system`/`light`/`dark`).
- Тесты: Vitest + `@testing-library/svelte` (компоненты), Playwright против `dist-mock`,
  WebDriver + `tauri-driver` на Linux в CI против живого `bridged`.

## Реализация (веха 9)

- **IPC и демон:** добавлены `Subscribe`, `Logs`, `GetSettings`/`UpdateSettings`, `Capabilities`, `MidiPorts`,
  `AcceptTransfer`/`DeclineTransfer`, `SwitchToDevice`, `InjectFallback`; на Unix добавлена проверка UID
  клиента (`peer_cred` == `geteuid`) и путь сокета macOS.
- **Функции:** подтверждение входящих файлов (`confirm_incoming` + `TransferState::Pending`),
  живая настройка jitter-буфера и фильтрация MIDI-портов, автозапуск и `config.toml`, буфер журнала в
  памяти (`LogLayer`), запасной режим переключения по хоткею для Wayland без `InputCapture`.
- **UI:** 7 разделов (`Devices`, `Layout`, `Files`, `Midi`, `Network`, `Logs`, `Settings`), баннер
  подтверждения входящих файлов, онбординг ограничений ОС/loopMIDI, окно оверлея `?overlay=1`.

## Последствия

- Трей живёт в UI-процессе: он автозапускается вместе с демоном, а «Выйти» в трее закрывает только UI.
- На macOS `tauri-driver` недоступен — e2e там только через Playwright с mock IPC.
