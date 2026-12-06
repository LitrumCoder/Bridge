**Релиз этапа 1.** Bridge — общий курсор, клавиатура, буфер обмена, файлы и MIDI между вашими устройствами в локальной сети (Windows 10/11, macOS 13+, Linux X11/Wayland, Android 10+).

### Что внутри
- `bridge-…-windows-x64.zip`, `…-linux-x64.tar.gz`, `…-macos-arm64.tar.gz` — служба `bridged`, консольный клиент `bridge`, `README.md` и `THIRD_PARTY_NOTICES.md`.
- `.msi` / `.exe`, `.deb` / `.rpm` / `.AppImage`, `.dmg` — десктоп-приложение Bridge (Tauri 2 + Svelte 5). Установщик Windows автоматически добавляет правила брандмауэра для частных сетей (и удаляет их при деинсталляции).
- `bridge-…-android.apk` — клиент-компаньон для Android 10+ (QR-сопряжение, Share/SAF, быстрая плитка буфера, тачпад и ввод текста).

### Основные возможности
- Сопряжение по 6-значному коду SPAKE2 или QR, поиск в локальной сети (mDNS) и по IP, гранулярные права и срок действия доверия.
- Общий курсор и клавиатура с учётом физических размеров экранов (EDID), горячими клавишами, локатором курсора и синхронизацией раскладки (Windows, X11 XKB, macOS TIS, Wayland с обработкой `Deactivated` и запасным режимом).
- Ленивый буфер обмена (текст, HTML, изображения и файлы `ClipFormat::FILES`) с фильтрацией парольных полей на Windows, X11, macOS (`NSPasteboard`) и Wayland (`ext-data-control-v1`/`zwlr-data-control-v1`).
- Передача файлов по bulk QUIC (LEDBAT) с докачкой, проверкой BLAKE3, персистентностью при перезапуске отправителя и бесшовным drag & drop (Windows OLE включая виртуальные `IStream`-файлы, macOS `NSFilePromiseProvider`, X11 XDND).
- Сетевой MIDI (Windows loopMIDI, Linux ALSA, macOS CoreMIDI), режимы `Pause` / `Leave` / `Rejoin` и профили сетей.

### Ограничения
- Сборки без коммерческих сертификатов (Windows без EV-подписи, macOS без `APPLE_*` секретов) не подписаны: Windows SmartScreen и macOS Gatekeeper покажут предупреждение при первом запуске (на macOS: правый клик → «Открыть»).
- Платформенные особенности и пункты ручной приемки на живом оборудовании описаны в `docs/LIMITATIONS.md` и `docs/MANUAL_TESTS.md`.
