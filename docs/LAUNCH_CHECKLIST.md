# Bridge v0.2.0 — Чек-лист запуска за 15 минут

Пошаговая инструкция для владельца после слияния веток в `main`. Всё уже собрано и проверено — осталось подставить боевые ключи, ссылки оплаты и нажать публикацию.

---

## Шаг 1 (2 мин): Проверьте криптоключи вне репозитория

Убедитесь, что приватные ключи лежат **строго вне git-репозитория** (например, в `D:\gemini\assets\bridge-release\`):

1. **Приватный ключ лицензий Ed25519 (`license-signing-key.pem`):**
   - Публичный ключ уже зашит в `crates/license/src/pubkey.rs`.
   - Если нужно сгенерировать свежую пару (обновит `pubkey.rs` — тогда сделайте коммит до тега `v0.2.0`):
     ```powershell
     cargo xtask license-keygen --out "D:\gemini\assets\bridge-release\license-signing-key.pem"
     ```
   - Быстрая проверка подписи/валидации офлайн-ключа:
     ```powershell
     cargo xtask sign-license --plan pro --holder "Test Buyer" --lifetime --key-file "D:\gemini\assets\bridge-release\license-signing-key.pem"
     ```
2. **GitHub Repository Secrets (`Settings → Secrets and variables → Actions`):**
   - `UPDATE_SIGNING_KEY` — опциональный Ed25519 PKCS#8 PEM (или 64-hex seed) для автоматической генерации `update.json.sig` в `.github/workflows/release.yml`.
   - `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD` — постоянный release-keystore для обновлений APK поверх установленного приложения (и для загрузки в Google Play / RuStore).
   - (Опционально для macOS notarization) `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`.

---

## Шаг 2 (4 мин): Задеплойте сервер выдачи лицензий (`services/license-webhook/`)

Сервер принимает вебхуки от **Lemon Squeezy, Gumroad, Paddle, Boosty и YooKassa**, подписывает офлайн-ключи `BRIDGE-PRO-...` и отправляет их покупателю на email (с защитой от дублей).

### Вариант A: Cloudflare Workers (рекомендуется, 0 ₽ на старте)
```powershell
cd services\license-webhook
npm.cmd ci
npx.cmd wrangler kv namespace create LICENSE_ORDERS
```
1. Скопируйте полученный `id` в `services/license-webhook/wrangler.toml` (раскомментируйте блок `[[kv_namespaces]]`).
2. Задайте секреты (**точное имя переменной в коде: `LICENSE_SIGNING_PRIVATE_KEY_PEM`**):
   ```powershell
   Get-Content -Raw "D:\gemini\assets\bridge-release\license-signing-key.pem" | npx.cmd wrangler secret put LICENSE_SIGNING_PRIVATE_KEY_PEM
   npx.cmd wrangler secret put LEMON_SQUEEZY_WEBHOOK_SECRET
   npx.cmd wrangler secret put GUMROAD_WEBHOOK_TOKEN
   npx.cmd wrangler secret put GUMROAD_SELLER_ID
   npx.cmd wrangler secret put BOOSTY_WEBHOOK_SECRET
   npx.cmd wrangler secret put PADDLE_WEBHOOK_SECRET
   npx.cmd wrangler secret put RESEND_API_KEY
   ```
   *(Если используете свой SMTP-релей вместо Resend: задайте `SMTP_WEBHOOK_URL` и `SMTP_WEBHOOK_TOKEN`; для YooKassa: `YOOKASSA_WEBHOOK_SECRET` и/или `YOOKASSA_BASIC_AUTH`.)*
3. Задеплойте и проверьте `/health`:
   ```powershell
   npx.cmd wrangler deploy
   Invoke-RestMethod "https://<ваш-worker>.workers.dev/health"
   # Ожидается: @{ ok = True }
   ```

### Вариант B: VPS / Node 22+
```bash
cd services/license-webhook
PORT=8787 \
LICENSE_SIGNING_PRIVATE_KEY_FILE="/secure/path/license-signing-key.pem" \
LEMON_SQUEEZY_WEBHOOK_SECRET="..." \
RESEND_API_KEY="..." \
EMAIL_FROM="Bridge Licenses <licenses@bridge.app>" \
npm start
```

### Подключите Webhook URL в кабинетах провайдеров
- **Lemon Squeezy:** Settings → Webhooks → `https://<worker>/webhooks/lemon-squeezy` (событие `order_created`), скопируйте Signing Secret в `LEMON_SQUEEZY_WEBHOOK_SECRET`.
- **Gumroad:** Settings → Advanced → Ping URL → `https://<worker>/webhooks/gumroad?token=<GUMROAD_WEBHOOK_TOKEN>`, скопируйте Seller ID в `GUMROAD_SELLER_ID`.
- **Paddle:** Developer Tools → Notifications → `https://<worker>/webhooks/paddle` (событие `transaction.completed`), скопируйте Secret в `PADDLE_WEBHOOK_SECRET`.
- **Boosty / YooKassa:** Webhook URL `https://<worker>/webhooks/boosty` или `https://<worker>/webhooks/yookassa` + секрет в `BOOSTY_WEBHOOK_SECRET` / `YOOKASSA_WEBHOOK_SECRET`.

*(Готовые описания товаров для всех 4 площадок уже лежат в `marketing/stores-commercial.md`!)*

---

## Шаг 3 (2 мин): Вставьте боевые ссылки оплаты в `site/config.json` и включите GitHub Pages

1. Откройте **`site/config.json`** и замените 5 плейсхолдеров:
   - `checkout.lemonSqueezy` → боевая ссылка checkout Pro
   - `checkout.lemonSqueezyTeam` → боевая ссылка checkout Team
   - `checkout.gumroad` → боевая ссылка товара Gumroad
   - `checkout.boosty` → боевая ссылка поста/уровня Boosty
   - `checkout.paddle` → боевая ссылка Paddle Checkout
   - `contact.email` и `contact.securityEmail` → ваши реальные почтовые адреса поддержки (подставятся автоматически на главной, в `privacy.html` и `terms.html`)
2. Прогоните локальную валидацию сайта:
   ```powershell
   node site/tests/validate-site.mjs
   ```
3. В репозитории GitHub перейдите в **`Settings → Pages`**:
   - Source: выберите **`GitHub Actions`**.
   - При пуше в `main` (или вручную через вкладку `Actions → pages → Run workflow`) сайт автоматически опубликуется по адресу `https://litrumcoder.github.io/Bridge/` (при желании подключите свой домен там же в Custom Domain).

---

## Шаг 4 (3 мин): Опубликуйте релиз `v0.2.0` и соберите SHA-256

1. Убедитесь, что все коммиты в `main` запушены, затем поставьте тег:
   ```powershell
   git tag -a v0.2.0 -m "Bridge v0.2.0"
   git push origin main --tags
   ```
2. Дождитесь зелёного прогона **`.github/workflows/release.yml`** (jobs `create` → `build` + `android` → `finalize`).
3. Скачайте файл `SHA256SUMS` из релиза `v0.2.0`:
   ```powershell
   gh release download v0.2.0 -p SHA256SUMS
   Get-Content SHA256SUMS
   ```

---

## Шаг 5 (3 мин): Отправьте пакеты в каталоги и сторы

Подставьте реальные SHA-256 из `SHA256SUMS` вместо нулей в `packaging/` и проверьте валидатором (`node packaging/validate-packaging.mjs`):

1. **Winget (`microsoft/winget-pkgs`):**
   - Обновите `InstallerSha256` (из `Bridge_0.2.0_x64-setup.exe`) в `packaging/winget/LitrumCoder.Bridge.installer.yaml`.
   - Скопируйте 4 файла из `packaging/winget/` в форк `winget-pkgs` по пути `manifests/l/LitrumCoder/Bridge/0.2.0/` и откройте PR (или через `wingetcreate submit`).
2. **Scoop:**
   - Обновите `hash` (из `bridge-v0.2.0-windows-x64.zip`) в `packaging/scoop/bridge.json` и положите в ваш Scoop bucket (`bucket/bridge.json`). Дальше `autoupdate` сам подтягивает `SHA256SUMS`.
3. **Homebrew Cask (macOS):**
   - Обновите `sha256` (из `Bridge_0.2.0_aarch64.dmg`) в `packaging/homebrew/bridge.rb` и добавьте в репозиторий `LitrumCoder/homebrew-tap` (`Casks/bridge.rb`) — установка станет одной командой `brew install --cask litrumcoder/tap/bridge`.
4. **Arch AUR (`bridge-bin`):**
   - Обновите 2 суммы `sha256sums_x86_64` (`Bridge_0.2.0_amd64.deb` и `bridge-v0.2.0-linux-x64.tar.gz`) в `packaging/aur/PKGBUILD`, сгенерируйте `.SRCINFO` (`makepkg --printsrcinfo > .SRCINFO`) и запушьте в `ssh://aur@aur.archlinux.org/bridge-bin.git`.
5. **RuStore и Google Play (Android):**
   - Загрузите подписанный релизный `bridge-v0.2.0-android.apk` / AAB.
   - Скопируйте тексты (уже в лимитах символов!) из **`marketing/app-stores.md`** и укажите Privacy Policy: `https://litrumcoder.github.io/Bridge/privacy.html`.
6. **Microsoft Store (Windows):**
   - В `packaging/windows/AppxManifest.xml` подставьте ваш `Publisher="CN=..."` из Partner Center, соберите MSIX (`MakeAppx.exe pack`), загрузите в Partner Center и вставьте тексты из **`marketing/app-stores.md`**.

---

## Шаг 6 (1 мин): Публикация анонсов запуска

Все тексты готовы к копированию в `marketing/`:
- **Product Hunt:** `marketing/product-hunt.md` (запускать в 00:01 PT / 10:01 МСК, сразу оставить First Maker Comment)
- **Show HN, Habr, VC.ru, Reddit (`r/rust`, `r/selfhosted`, `r/windows`, `r/linux`, `r/macapps`):** `marketing/launch-posts.md`

Удачного запуска!
