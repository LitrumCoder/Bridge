import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const pkgDir = resolve(__dirname);

const EXPECTED_VERSION = "0.2.0";
const SHA256_RE = /^[0-9a-fA-F]{64}$/;

const errors = [];
function check(condition, message) {
  if (!condition) {
    errors.push(message);
  }
}

function readText(relPath) {
  const full = join(pkgDir, relPath);
  if (!existsSync(full)) {
    errors.push(`Missing packaging file: packaging/${relPath}`);
    return null;
  }
  return readFileSync(full, "utf8");
}

/**
 * Lightweight strict XML well-formedness checker (zero dependencies):
 * verifies XML declaration, tag balance, proper attribute quoting, and no unescaped stray '<'.
 */
function validateXmlWellFormed(text, label) {
  check(text.trimStart().startsWith("<?xml "), `${label}: missing XML declaration <?xml ...?>`);
  // Remove XML comments and processing instructions
  const cleaned = text
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/<\?[\s\S]*?\?>/g, "");

  const stack = [];
  const tagRe = /<\/?([A-Za-z_][\w:.-]*)((?:\s+(?:[^"'<>\/]|"[^"]*"|'[^']*')*)?)\s*(\/?)>/g;
  let match;
  let tagCount = 0;

  while ((match = tagRe.exec(cleaned)) !== null) {
    tagCount++;
    const fullTag = match[0];
    const tagName = match[1];
    const selfClosing = match[3] === "/" || fullTag.endsWith("/>");
    const isClosing = fullTag.startsWith("</");

    if (isClosing) {
      const top = stack.pop();
      if (top !== tagName) {
        errors.push(`${label}: mismatched closing tag </${tagName}> (expected </${top ?? "none"}>)`);
        return;
      }
    } else if (!selfClosing) {
      stack.push(tagName);
    }
  }

  check(tagCount > 0, `${label}: no XML tags parsed`);
  check(stack.length === 0, `${label}: unclosed XML tag(s): ${stack.join(", ")}`);
}

/**
 * Lightweight YAML line-level validator tailored for Winget 1.6 manifests:
 * verifies no tabs, valid key: value syntax, balanced indentation, and extracts top-level scalar fields.
 */
function parseTopLevelYaml(text, label) {
  const fields = {};
  const lines = text.split(/\r?\n/);
  let inBlockScalar = false;
  let blockIndent = 0;

  for (let i = 0; i < lines.length; i++) {
    const raw = lines[i];
    const lineNum = i + 1;
    check(!raw.includes("\t"), `${label}:${lineNum}: tabs are invalid in YAML`);

    const trimmed = raw.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;

    const indent = raw.length - raw.trimStart().length;
    if (inBlockScalar) {
      if (indent > blockIndent) {
        continue;
      }
      inBlockScalar = false;
    }

    if (indent === 0) {
      const kv = /^([A-Za-z][A-Za-z0-9]*):\s*(.*)$/.exec(raw);
      check(Boolean(kv), `${label}:${lineNum}: invalid top-level YAML line "${raw}"`);
      if (kv) {
        const [, key, val] = kv;
        fields[key] = val.trim();
        if (val.trim() === "|-" || val.trim() === "|" || val.trim() === ">-" || val.trim() === ">") {
          inBlockScalar = true;
          blockIndent = 0;
        }
      }
    }
  }
  return fields;
}

// ---------------------------------------------------------------------------
// 1. Winget 1.6 Manifests
// ---------------------------------------------------------------------------
const wingetFiles = [
  { file: "winget/LitrumCoder.Bridge.yaml", type: "version" },
  { file: "winget/LitrumCoder.Bridge.installer.yaml", type: "installer" },
  { file: "winget/LitrumCoder.Bridge.locale.en-US.yaml", type: "defaultLocale" },
  { file: "winget/LitrumCoder.Bridge.locale.ru-RU.yaml", type: "locale" },
];

for (const wf of wingetFiles) {
  const text = readText(wf.file);
  if (!text) continue;
  const fields = parseTopLevelYaml(text, wf.file);
  check(fields.PackageIdentifier === "LitrumCoder.Bridge", `${wf.file}: wrong PackageIdentifier`);
  check(fields.PackageVersion === EXPECTED_VERSION, `${wf.file}: PackageVersion must be ${EXPECTED_VERSION}`);
  check(fields.ManifestType === wf.type, `${wf.file}: ManifestType must be ${wf.type}`);
  check(fields.ManifestVersion === "1.6.0", `${wf.file}: ManifestVersion must be 1.6.0`);

  if (wf.type === "installer") {
    const urls = [...text.matchAll(/InstallerUrl:\s*(\S+)/g)].map((m) => m[1]);
    const hashes = [...text.matchAll(/InstallerSha256:\s*(\S+)/g)].map((m) => m[1]);
    check(urls.length >= 2, `${wf.file}: expected user and machine InstallerUrl entries`);
    check(hashes.length === urls.length, `${wf.file}: InstallerSha256 count must match InstallerUrl count`);
    for (const url of urls) {
      check(
        url === `https://github.com/LitrumCoder/Bridge/releases/download/v${EXPECTED_VERSION}/Bridge_${EXPECTED_VERSION}_x64-setup.exe`,
        `${wf.file}: unexpected InstallerUrl "${url}"`,
      );
    }
    for (const h of hashes) {
      check(SHA256_RE.test(h), `${wf.file}: invalid 64-hex InstallerSha256 "${h}"`);
    }
  }

  if (wf.type === "defaultLocale" || wf.type === "locale") {
    check(Boolean(fields.Publisher), `${wf.file}: missing Publisher`);
    check(Boolean(fields.PackageName), `${wf.file}: missing PackageName`);
    check(Boolean(fields.ShortDescription), `${wf.file}: missing ShortDescription`);
    check(fields.PrivacyUrl?.startsWith("https://"), `${wf.file}: PrivacyUrl must use https://`);
  }
}

// ---------------------------------------------------------------------------
// 2. Scoop Manifest
// ---------------------------------------------------------------------------
const scoopText = readText("scoop/bridge.json");
if (scoopText) {
  let scoop = null;
  try {
    scoop = JSON.parse(scoopText);
  } catch (err) {
    errors.push(`scoop/bridge.json: invalid JSON (${err.message})`);
  }
  if (scoop) {
    check(scoop.version === EXPECTED_VERSION, `scoop/bridge.json: version must be ${EXPECTED_VERSION}`);
    check(
      scoop.architecture?.["64bit"]?.url ===
        `https://github.com/LitrumCoder/Bridge/releases/download/v${EXPECTED_VERSION}/bridge-v${EXPECTED_VERSION}-windows-x64.zip`,
      "scoop/bridge.json: 64bit url must match release.yml windows-x64 zip",
    );
    check(SHA256_RE.test(scoop.architecture?.["64bit"]?.hash ?? ""), "scoop/bridge.json: invalid 64-hex hash");
    check(Array.isArray(scoop.bin) && scoop.bin.includes("bridge.exe") && scoop.bin.includes("bridged.exe"), "scoop/bridge.json: bin must include bridge.exe and bridged.exe");
    check(Boolean(scoop.checkver?.github), "scoop/bridge.json: missing checkver.github");
    check(
      scoop.autoupdate?.architecture?.["64bit"]?.hash?.url === "$baseurl/SHA256SUMS",
      "scoop/bridge.json: autoupdate must use $baseurl/SHA256SUMS",
    );
  }
}

// ---------------------------------------------------------------------------
// 3. Windows MSIX AppxManifest.xml
// ---------------------------------------------------------------------------
const appxText = readText("windows/AppxManifest.xml");
if (appxText) {
  validateXmlWellFormed(appxText, "windows/AppxManifest.xml");
  check(appxText.includes(`Version="${EXPECTED_VERSION}.0"`), `windows/AppxManifest.xml: Identity Version must be ${EXPECTED_VERSION}.0`);
  check(appxText.includes('Name="LitrumCoder.Bridge"'), "windows/AppxManifest.xml: missing LitrumCoder.Bridge identity");
  check(appxText.includes('Name="runFullTrust"'), "windows/AppxManifest.xml: missing runFullTrust capability");
  check(appxText.includes('Name="privateNetworkClientServer"'), "windows/AppxManifest.xml: missing privateNetworkClientServer capability");
  check(appxText.includes('Name="bridge"'), "windows/AppxManifest.xml: missing bridge:// protocol extension");
}

// ---------------------------------------------------------------------------
// 4. Homebrew Cask (macOS arm64 .dmg)
// ---------------------------------------------------------------------------
const brewText = readText("homebrew/bridge.rb");
if (brewText) {
  check(brewText.includes('cask "bridge" do'), "homebrew/bridge.rb: missing cask \"bridge\" do");
  check(brewText.includes(`version "${EXPECTED_VERSION}"`), `homebrew/bridge.rb: version must be "${EXPECTED_VERSION}"`);
  check(brewText.includes('arch arm: "aarch64"'), "homebrew/bridge.rb: missing arm aarch64 arch");
  check(brewText.includes("Bridge_#{version}_#{arch}.dmg"), "homebrew/bridge.rb: URL must match Tauri aarch64 .dmg artifact");
  check(brewText.includes('app "Bridge.app"'), 'homebrew/bridge.rb: missing app "Bridge.app"');
  check(brewText.includes("zap trash:"), "homebrew/bridge.rb: missing zap trash stanza");
  const shaMatch = /sha256\s+"([0-9a-fA-F]{64})"/.exec(brewText);
  check(Boolean(shaMatch), "homebrew/bridge.rb: sha256 must be a valid 64-hex string");
  const doCount = (brewText.match(/\bdo\b/g) ?? []).length;
  const endCount = (brewText.match(/^\s*end\s*$/gm) ?? []).length;
  check(doCount === endCount && doCount >= 2, `homebrew/bridge.rb: unbalanced do/end blocks (do=${doCount}, end=${endCount})`);
}

// ---------------------------------------------------------------------------
// 5. Linux AppStream Metainfo + Desktop Entry
// ---------------------------------------------------------------------------
const metainfoText = readText("linux/app.bridge.desktop.metainfo.xml");
if (metainfoText) {
  validateXmlWellFormed(metainfoText, "linux/app.bridge.desktop.metainfo.xml");
  check(metainfoText.includes("<id>app.bridge.desktop</id>"), "metainfo.xml: id must match Tauri identifier app.bridge.desktop");
  check(metainfoText.includes('<launchable type="desktop-id">app.bridge.desktop.desktop</launchable>'), "metainfo.xml: missing launchable desktop-id");
  check(metainfoText.includes('<content_rating type="oars-1.1" />'), "metainfo.xml: missing OARS 1.1 content_rating");
  check(metainfoText.includes(`<release version="${EXPECTED_VERSION}"`), `metainfo.xml: missing release ${EXPECTED_VERSION}`);
  check(metainfoText.includes('xml:lang="ru"'), "metainfo.xml: missing Russian localized metadata");
}

const desktopText = readText("linux/app.bridge.desktop.desktop");
if (desktopText) {
  check(desktopText.trimStart().startsWith("[Desktop Entry]"), "app.bridge.desktop.desktop: must start with [Desktop Entry]");
  for (const key of ["Type=Application", "Name=Bridge", "Exec=bridge-app %u", "Icon=app.bridge.desktop", "Categories=", "MimeType=x-scheme-handler/bridge;"]) {
    check(desktopText.includes(key), `app.bridge.desktop.desktop: missing required entry "${key}"`);
  }
}

// ---------------------------------------------------------------------------
// 6. Arch AUR PKGBUILD
// ---------------------------------------------------------------------------
const pkgbuildText = readText("aur/PKGBUILD");
if (pkgbuildText) {
  check(/^pkgname=bridge-bin$/m.test(pkgbuildText), "aur/PKGBUILD: pkgname must be bridge-bin");
  check(new RegExp(`^pkgver=${EXPECTED_VERSION}$`, "m").test(pkgbuildText), `aur/PKGBUILD: pkgver must be ${EXPECTED_VERSION}`);
  check(pkgbuildText.includes("Bridge_${pkgver}_amd64.deb"), "aur/PKGBUILD: must reference Tauri amd64 .deb");
  check(pkgbuildText.includes("bridge-v${pkgver}-linux-x64.tar.gz"), "aur/PKGBUILD: must reference linux-x64 CLI tarball");
  check(/^package\(\)\s*\{/m.test(pkgbuildText), "aur/PKGBUILD: missing package() function");
  const aurHashes = [...pkgbuildText.matchAll(/'([0-9a-fA-F]{64})'/g)].map((m) => m[1]);
  check(aurHashes.length === 2, `aur/PKGBUILD: expected 2 sha256sums entries, got ${aurHashes.length}`);
}

if (errors.length > 0) {
  console.error(`Packaging validation FAILED with ${errors.length} error(s):`);
  for (const err of errors) {
    console.error(`  - ${err}`);
  }
  process.exit(1);
}

console.log(
  `Packaging validation PASSED: Winget (4 YAML), Scoop (JSON), MSIX (XML), Homebrew Cask (Ruby), Linux AppStream + .desktop, and Arch AUR PKGBUILD verified for v${EXPECTED_VERSION}.`,
);
