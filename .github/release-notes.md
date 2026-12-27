## Bridge v0.2.1 — Портретные мониторы, бесшовное обновление в 1 клик и обновление иконки Windows

### Русский

- **Правильная геометрия многомониторных ПК и вертикальных (портретных) мониторов:**
  - Физические размеры EDID / RandR / CoreGraphics автоматически поворачиваются под реальную ориентацию пикселей (`1080×1920` больше не рисуется горизонтальным).
  - Алгоритм раскладки строит точное примыкание смежных мониторов одного ПК без зазоров и наложений при разных диагоналях, DPI и ориентациях (например, горизонтальный монитор слева + вертикальный правее), с корректным вертикальным выравниванием и автоматическим исправлением старых кривых макетов.
  - Редактор раскладки: имя ПК всегда привязано к крайнему левому монитору (не висит в пустом небе), шрифт адаптивно подстраивается под узкие вертикальные экраны, края прилипают к каждому отдельному монитору соседа, добавлена кнопка **«Повернуть 90°»**.
- **Бесшовное обновление в 1 клик на Windows (без мастера удаления и повторной установки):**
  - Тихое обновление поверх текущей установки (`/S /UPDATE`) включено по умолчанию: после скачивания Bridge аккуратно останавливает службу, тихо обновляет бинарники на месте с сохранением всех настроек и ключей и сам перезапускается в обычном пользовательском режиме.
  - Добавлена CLI-команда `bridge update --install` для мгновенного обновления одной командой с проверкой `SHA-256`.
- **Мгновенное обновление иконки на Windows:**
  - `icon.ico` пересобран со стандартными слоями `planes = 1` (32-bit BGRA DIB 16–64px + PNG 128–256px), а установщик и апдейтер автоматически вызывают `SHChangeNotify`, чтобы новая фирменная иконка сразу появлялась в Проводнике, Пуске и на панели задач.

---

### English

- **Accurate Multi-Monitor & Portrait Display Geometry:**
  - Physical panel dimensions from EDID / RandR / CoreGraphics are automatically oriented to match active pixel orientation (`1080×1920` portrait displays render vertically instead of landscape).
  - Same-device multi-monitor placement preserves exact edge adjacency (zero gap, zero overlap) across mixed orientations, sizes, and DPIs (e.g. horizontal main display + portrait side display) and automatically heals legacy crooked layouts.
  - Layout editor anchors device names inside the leftmost screen, dynamically scales resolution labels for narrow portrait monitors, snaps to individual monitor edges, and adds a quick **Rotate 90°** action.
- **Seamless One-Click In-Place Updates on Windows:**
  - Silent in-place upgrade (`/S /UPDATE`) is enabled by default — no uninstall/reinstall wizard dialogs; Bridge stops its sidecar, updates files in place preserving settings and trust, refreshes the icon cache, and relaunches automatically.
  - Added `bridge update --install` in the CLI for single-command verified in-place upgrades.
- **Instant Windows Icon Refresh:**
  - Rebuilt `icon.ico` with `planes = 1` (32-bit BGRA DIB 16–64px + PNG 128–256px) and added `SHChangeNotify` in both the NSIS post-install hook and the updater so updated icons appear immediately in Explorer, Start Menu, and Taskbar.

---

### Release Assets / Файлы релиза

- **Desktop:** `Bridge_0.2.1_x64-setup.exe` (NSIS, тихое обновление `/S /UPDATE` и настройка Windows Firewall для UDP `47800`/`47801`), `.msi`, `.dmg` (macOS arm64), `.AppImage` / `.deb` / `.rpm` (Linux x64).
- **Android 10+:** `bridge-v0.2.1-android.apk`.
- **Daemon & CLI:** `bridge-v0.2.1-windows-x64.zip`, `bridge-v0.2.1-linux-x64.tar.gz`, `bridge-v0.2.1-macos-arm64.tar.gz`.
- **Integrity:** `SHA256SUMS`, `update.json` (and `update.json.sig` when signed).
