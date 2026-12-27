import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const siteDir = resolve(__dirname, "..");

const errors = [];
function check(condition, message) {
  if (!condition) {
    errors.push(message);
  }
}

// 1. Required files check
const requiredFiles = [
  "config.json",
  "index.html",
  "privacy.html",
  "terms.html",
  "styles.css",
  "app.js",
  "i18n.js",
  "favicon.svg",
  "assets/screenshots/desktop-light.png",
  "assets/screenshots/desktop-dark.png",
  "assets/screenshots/layout-light.png",
  "assets/screenshots/network-light.png",
  "assets/screenshots/desktop-light-en.png",
  "assets/screenshots/desktop-dark-en.png",
  "assets/screenshots/layout-light-en.png",
  "assets/screenshots/network-light-en.png",
  "assets/screenshots/desktop-light.svg",
  "assets/screenshots/desktop-dark.svg",
  "assets/screenshots/layout-light.svg",
  "assets/screenshots/network-light.svg",
];

for (const rel of requiredFiles) {
  check(existsSync(join(siteDir, rel)), `Missing required site file: site/${rel}`);
}

// 2. Validate site/config.json schema & HTTPS links
let config = null;
try {
  config = JSON.parse(readFileSync(join(siteDir, "config.json"), "utf8"));
} catch (err) {
  errors.push(`Invalid JSON in site/config.json: ${err.message}`);
}

if (config) {
  check(/^\d+\.\d+\.\d+/.test(config.version ?? ""), `config.json version must be semver, got "${config.version}"`);
  check(config.tag === `v${config.version}`, `config.json tag "${config.tag}" must match v${config.version}`);
  check(config.pricing?.trialDays === 14, "config.json pricing.trialDays must be 14");
  check(config.pricing?.free?.maxDevices === 2, "config.json pricing.free.maxDevices must be 2");
  check(typeof config.pricing?.pro?.priceUsd === "number" && config.pricing.pro.priceUsd > 0, "config.json pricing.pro.priceUsd must be positive");
  check(typeof config.pricing?.team?.priceUsd === "number" && config.pricing.team.priceUsd > 0, "config.json pricing.team.priceUsd must be positive");

  const requiredCheckoutKeys = ["lemonSqueezy", "gumroad", "boosty", "paddle"];
  for (const key of requiredCheckoutKeys) {
    const val = config.checkout?.[key];
    check(typeof val === "string" && val.startsWith("https://"), `config.json checkout.${key} must be an https:// URL`);
  }

  const requiredLinkKeys = ["github", "releases", "sponsors", "issues", "docs"];
  for (const key of requiredLinkKeys) {
    const val = config.links?.[key];
    check(typeof val === "string" && val.startsWith("https://"), `config.json links.${key} must be an https:// URL`);
  }

  check(
    typeof config.contact?.email === "string" && config.contact.email.includes("@"),
    "config.json contact.email must be a valid email string",
  );

  for (const mapKey of ["screenshots", "screenshotsEn"]) {
    const mapObj = config[mapKey];
    check(Boolean(mapObj && Object.keys(mapObj).length === 4), `config.json ${mapKey} must have 4 screenshot slots`);
    for (const [slot, relPath] of Object.entries(mapObj ?? {})) {
      check(
        typeof relPath === "string" && relPath.endsWith(".png") && existsSync(join(siteDir, relPath)),
        `config.json ${mapKey}.${slot} must point to an existing .png file, got "${relPath}"`,
      );
    }
  }
}

// 3. Validate 100% RU / EN parity in site/i18n.js
const i18nMod = await import(pathToFileURL(join(siteDir, "i18n.js")).href);
const I18N = i18nMod.I18N;
check(Boolean(I18N?.ru && I18N?.en), "site/i18n.js must export I18N with ru and en objects");

const ruKeys = new Set(Object.keys(I18N.ru ?? {}));
const enKeys = new Set(Object.keys(I18N.en ?? {}));

for (const key of ruKeys) {
  check(enKeys.has(key), `i18n key "${key}" present in ru but missing in en`);
  check(typeof I18N.ru[key] === "string" && I18N.ru[key].trim().length > 0, `i18n ru["${key}"] must be non-empty`);
}
for (const key of enKeys) {
  check(ruKeys.has(key), `i18n key "${key}" present in en but missing in ru`);
  check(typeof I18N.en[key] === "string" && I18N.en[key].trim().length > 0, `i18n en["${key}"] must be non-empty`);
}

// 4. Validate HTML pages (links, i18n keys, security, basic tag balance, zero http:// external links)
const htmlPages = ["index.html", "privacy.html", "terms.html"];
const disallowedEmojiRe = /[\u{1F300}-\u{1FAFF}]/u;

for (const page of htmlPages) {
  const fullPath = join(siteDir, page);
  const html = readFileSync(fullPath, "utf8");

  check(html.trimStart().startsWith("<!DOCTYPE html>"), `${page}: missing <!DOCTYPE html>`);
  check(/<html\s+[^>]*lang=/.test(html), `${page}: missing lang attribute on <html>`);
  check(/<meta\s+charset="UTF-8"/i.test(html), `${page}: missing UTF-8 charset meta`);
  check(/<meta\s+name="viewport"/i.test(html), `${page}: missing viewport meta`);
  check(/<title>[^<]+<\/title>/.test(html), `${page}: missing <title>`);
  check(!/javascript:/i.test(html), `${page}: forbidden javascript: URL found`);
  check(!disallowedEmojiRe.test(html), `${page}: system emoji found; use original SVG icons instead`);

  // Check balanced critical tags
  for (const tag of ["html", "head", "body", "header", "main", "footer", "section", "article", "table", "svg"]) {
    const opens = (html.match(new RegExp(`<${tag}(?:\\s|>)`, "gi")) ?? []).length;
    const closes = (html.match(new RegExp(`</${tag}>`, "gi")) ?? []).length;
    check(opens === closes, `${page}: mismatched <${tag}> tags (open=${opens}, close=${closes})`);
  }

  // Collect all IDs on page for #anchor checks
  const pageIds = new Set();
  for (const match of html.matchAll(/\bid="([^"]+)"/g)) {
    pageIds.add(match[1]);
  }

  // Verify every data-i18n and data-i18n-aria key exists in both ru and en
  for (const match of html.matchAll(/data-i18n(?:-aria)?="([^"]+)"/g)) {
    const key = match[1];
    check(ruKeys.has(key) && enKeys.has(key), `${page}: unknown i18n key "${key}"`);
  }

  // Verify every data-config-href references a real config key
  const knownConfigKeys = new Set([
    ...Object.keys(config?.links ?? {}),
    ...Object.keys(config?.checkout ?? {}),
  ]);
  for (const match of html.matchAll(/data-config-href="([^"]+)"/g)) {
    const key = match[1];
    check(knownConfigKeys.has(key), `${page}: unknown data-config-href key "${key}"`);
  }

  // Verify all real href and src attributes (excluding data-config-href)
  for (const match of html.matchAll(/(?<![\w-])(?:href|src)="([^"]+)"/g)) {
    const ref = match[1];
    if (ref.startsWith("http://")) {
      errors.push(`${page}: insecure http:// link found: "${ref}"`);
    } else if (ref.startsWith("https://") || ref.startsWith("mailto:")) {
      // Valid external/mailto link
    } else if (ref.startsWith("#")) {
      const targetId = ref.slice(1);
      check(pageIds.has(targetId), `${page}: broken anchor link "#${targetId}"`);
    } else {
      const cleanRel = ref.split("#")[0].split("?")[0];
      check(existsSync(join(siteDir, cleanRel)), `${page}: broken internal asset/link "${ref}"`);
    }
  }
}

// 5. Check CSS for banned AI-slop glassmorphism
const cssText = readFileSync(join(siteDir, "styles.css"), "utf8");
check(!/backdrop-filter\s*:/i.test(cssText), "styles.css: glassmorphism backdrop-filter is forbidden by Sky, Honey & Ink guidelines");
check(cssText.includes("#8ee0ff"), "styles.css: missing Day Sky #8EE0FF palette token");
check(cssText.includes("#f7c927"), "styles.css: missing Honey #F7C927 palette token");
check(cssText.includes("#121b28"), "styles.css: missing Dusk Hive #121B28 dark theme token");

// 6. Validate SVG assets & production PNG screenshots
const pngMagic = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const pngFiles = [
  "assets/screenshots/desktop-light.png",
  "assets/screenshots/desktop-dark.png",
  "assets/screenshots/layout-light.png",
  "assets/screenshots/network-light.png",
  "assets/screenshots/desktop-light-en.png",
  "assets/screenshots/desktop-dark-en.png",
  "assets/screenshots/layout-light-en.png",
  "assets/screenshots/network-light-en.png",
];
for (const rel of pngFiles) {
  const full = join(siteDir, rel);
  if (existsSync(full)) {
    const buf = readFileSync(full);
    check(buf.length > 10_000, `${rel}: PNG unexpectedly small (${buf.length} bytes)`);
    check(buf.subarray(0, 8).equals(pngMagic), `${rel}: invalid PNG magic signature`);
  }
}

const svgFiles = [
  "favicon.svg",
  "assets/screenshots/desktop-light.svg",
  "assets/screenshots/desktop-dark.svg",
  "assets/screenshots/layout-light.svg",
  "assets/screenshots/network-light.svg",
];

for (const rel of svgFiles) {
  const svg = readFileSync(join(siteDir, rel), "utf8");
  check(svg.trimStart().startsWith("<svg "), `${rel}: must start with <svg`);
  check(svg.trimEnd().endsWith("</svg>"), `${rel}: must end with </svg>`);
  check(svg.includes('xmlns="http://www.w3.org/2000/svg"'), `${rel}: missing SVG xmlns`);
  check(!/<script/i.test(svg), `${rel}: SVG must not contain <script>`);
}

// 7. Check no raw http:// external URLs in JS files (excluding SVG xmlns if any)
for (const jsFile of ["app.js", "i18n.js"]) {
  const src = readFileSync(join(siteDir, jsFile), "utf8");
  const stripped = src.replace(/http:\/\/www\.w3\.org\/2000\/svg/g, "");
  check(!/http:\/\//.test(stripped), `${jsFile}: insecure http:// URL detected`);
  check(!disallowedEmojiRe.test(src), `${jsFile}: system emoji found in UI text`);
}

if (errors.length > 0) {
  console.error(`Site validation FAILED with ${errors.length} error(s):`);
  for (const err of errors) {
    console.error(`  - ${err}`);
  }
  process.exit(1);
}

assert.equal(ruKeys.size, enKeys.size);
console.log(
  `Site validation PASSED: ${requiredFiles.length} files, ${htmlPages.length} HTML pages, ${pngFiles.length} production PNGs, ${svgFiles.length} SVGs, ${ruKeys.size} RU/EN i18n keys verified (100% parity).`,
);
