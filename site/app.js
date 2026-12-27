import { I18N } from "./i18n.js";

const DEFAULT_CONFIG = {
  version: "0.2.0",
  tag: "v0.2.0",
  releaseDate: "2026-12-27",
  pricing: {
    trialDays: 14,
    free: { priceUsd: 0, priceRub: 0, maxDevices: 2 },
    pro: { priceUsd: 29, priceRub: 2490, annualUsd: 15, annualRub: 1290 },
    team: { priceUsd: 99, priceRub: 8900, minDevices: 10 },
  },
  checkout: {
    lemonSqueezy: "https://bridge-app.lemonsqueezy.com/checkout/buy/REPLACE_WITH_PRO_VARIANT_ID",
    lemonSqueezyTeam: "https://bridge-app.lemonsqueezy.com/checkout/buy/REPLACE_WITH_TEAM_VARIANT_ID",
    gumroad: "https://litrumcoder.gumroad.com/l/bridge-pro",
    boosty: "https://boosty.to/litrumcoder/posts/REPLACE_WITH_BRIDGE_PRO_POST",
    paddle: "https://pay.paddle.io/checkout/REPLACE_WITH_BRIDGE_PRO_PRICE_ID",
  },
  links: {
    site: "https://litrumcoder.github.io/Bridge/",
    github: "https://github.com/LitrumCoder/Bridge",
    releases: "https://github.com/LitrumCoder/Bridge/releases/latest",
    releaseTag: "https://github.com/LitrumCoder/Bridge/releases/tag/v0.2.0",
    sponsors: "https://github.com/sponsors/LitrumCoder",
    issues: "https://github.com/LitrumCoder/Bridge/issues",
    docs: "https://github.com/LitrumCoder/Bridge/tree/main/docs",
    downloads: {
      windows: "https://github.com/LitrumCoder/Bridge/releases/latest",
      macos: "https://github.com/LitrumCoder/Bridge/releases/latest",
      linux: "https://github.com/LitrumCoder/Bridge/releases/latest",
      android: "https://github.com/LitrumCoder/Bridge/releases/latest",
      cli: "https://github.com/LitrumCoder/Bridge/releases/latest",
    },
    artifacts: {
      windows: "Bridge_0.2.0_x64-setup.exe",
      macos: "Bridge_0.2.0_aarch64.dmg",
      linux: "Bridge_0.2.0_amd64.AppImage",
      android: "bridge-v0.2.0-android.apk",
      cli: "bridge-v0.2.0-windows-x64.zip",
    },
  },
  contact: {
    publisher: "LitrumCoder",
    email: "support@bridge.app",
    securityEmail: "security@bridge.app",
  },
  screenshots: {
    fleet: "assets/screenshots/desktop-light.png",
    layout: "assets/screenshots/layout-light.png",
    doctor: "assets/screenshots/network-light.png",
    dark: "assets/screenshots/desktop-dark.png",
  },
  screenshotsEn: {
    fleet: "assets/screenshots/desktop-light-en.png",
    layout: "assets/screenshots/layout-light-en.png",
    doctor: "assets/screenshots/network-light-en.png",
    dark: "assets/screenshots/desktop-dark-en.png",
  },
};

const PLATFORM_COMMANDS = {
  windows: "winget install LitrumCoder.Bridge",
  macos: "brew install --cask bridge",
  linux: "yay -S bridge-bin  # or .AppImage / .deb / .rpm",
  android: "adb install bridge-v0.2.0-android.apk",
  cli: "bridged & bridge pair --show",
};

const PLATFORM_LABELS = {
  windows: "Windows 10/11 (x64)",
  macos: "macOS 13+ (Apple Silicon)",
  linux: "Linux (X11 & Wayland)",
  android: "Android 10+ (APK)",
  cli: "CLI + Daemon",
};

const FEATURE_KEYS = ["input", "fleet", "network", "files", "security"];

let state = {
  config: DEFAULT_CONFIG,
  lang: "ru",
  theme: "light",
  platform: "windows",
  activeScreen: "fleet",
  activeFeature: "input",
};

function detectPlatform() {
  const uaData = navigator.userAgentData?.platform?.toLowerCase() ?? "";
  const ua = (navigator.userAgent ?? "").toLowerCase();
  const src = `${uaData} ${ua}`;
  if (src.includes("android")) return "android";
  if (src.includes("mac") || src.includes("darwin")) return "macos";
  if (src.includes("linux") || src.includes("x11")) return "linux";
  return "windows";
}

function detectInitialLang() {
  const saved = window.localStorage?.getItem("bridge-lang");
  if (saved === "ru" || saved === "en") return saved;
  const navLang = (navigator.language || "en").toLowerCase();
  return navLang.startsWith("ru") ? "ru" : "en";
}

function detectInitialTheme() {
  const saved = window.localStorage?.getItem("bridge-theme");
  if (saved === "dark" || saved === "light") return saved;
  return "light";
}

function t(key) {
  return I18N[state.lang]?.[key] ?? I18N.en[key] ?? key;
}

function formatPrice(usd, rub, lang) {
  if (lang === "ru") {
    if (rub === 0) return "0 ₽";
    return `${rub.toLocaleString("ru-RU")} ₽`;
  }
  return `$${usd}`;
}

function applyTheme(theme) {
  state.theme = theme;
  document.documentElement.setAttribute("data-theme", theme);
  try {
    window.localStorage.setItem("bridge-theme", theme);
  } catch {
    // Ignore storage quota / private mode errors.
  }
  const themeBtn = document.getElementById("theme-toggle");
  if (themeBtn) {
    const labelEl = themeBtn.querySelector("[data-theme-label]");
    const sunEl = themeBtn.querySelector("[data-icon-sun]");
    const moonEl = themeBtn.querySelector("[data-icon-moon]");
    if (labelEl) {
      labelEl.textContent = theme === "dark" ? t("nav.themeDay") : t("nav.themeDusk");
    }
    if (sunEl && moonEl) {
      sunEl.style.display = theme === "dark" ? "block" : "none";
      moonEl.style.display = theme === "dark" ? "none" : "block";
    }
    themeBtn.setAttribute("aria-pressed", String(theme === "dark"));
  }
}

function applyTranslations() {
  document.documentElement.lang = state.lang;
  const pageId = document.body.dataset.page || "home";
  const titleKey = `meta.title.${pageId}`;
  if (I18N[state.lang]?.[titleKey]) {
    document.title = t(titleKey);
  }

  document.querySelectorAll("[data-i18n]").forEach((el) => {
    const key = el.getAttribute("data-i18n");
    if (key) el.textContent = t(key);
  });

  document.querySelectorAll("[data-i18n-aria]").forEach((el) => {
    const key = el.getAttribute("data-i18n-aria");
    if (key) el.setAttribute("aria-label", t(key));
  });

  const langToggle = document.getElementById("lang-toggle");
  if (langToggle) {
    langToggle.textContent = state.lang === "ru" ? "EN" : "RU";
  }

  applyTheme(state.theme);
  renderPricing();
  renderDownloadWidget();
  renderScreenshot();
  renderFeatureDetail();
}

function hydrateConfigLinks() {
  const cfg = state.config;
  document.querySelectorAll("[data-version]").forEach((el) => {
    el.textContent = `v${cfg.version}`;
  });

  const linkMap = {
    github: cfg.links.github,
    releases: cfg.links.releases,
    sponsors: cfg.links.sponsors,
    issues: cfg.links.issues,
    docs: cfg.links.docs,
    lemonSqueezy: cfg.checkout.lemonSqueezy,
    lemonSqueezyTeam: cfg.checkout.lemonSqueezyTeam || cfg.checkout.lemonSqueezy,
    gumroad: cfg.checkout.gumroad,
    boosty: cfg.checkout.boosty,
    paddle: cfg.checkout.paddle,
  };

  document.querySelectorAll("[data-config-href]").forEach((el) => {
    const key = el.getAttribute("data-config-href");
    if (key && linkMap[key]) {
      el.setAttribute("href", linkMap[key]);
    }
  });

  document.querySelectorAll("[data-contact-email]").forEach((el) => {
    el.textContent = cfg.contact.email;
    if (el.tagName === "A") {
      el.setAttribute("href", `mailto:${cfg.contact.email}`);
    }
  });
}

function renderPricing() {
  const cfg = state.config.pricing;
  const freeEl = document.getElementById("price-free");
  const proEl = document.getElementById("price-pro");
  const teamEl = document.getElementById("price-team");
  if (freeEl) freeEl.textContent = formatPrice(cfg.free.priceUsd, cfg.free.priceRub, state.lang);
  if (proEl) proEl.textContent = formatPrice(cfg.pro.priceUsd, cfg.pro.priceRub, state.lang);
  if (teamEl) teamEl.textContent = formatPrice(cfg.team.priceUsd, cfg.team.priceRub, state.lang);
}

function renderDownloadWidget() {
  const cta = document.getElementById("hero-download-cta");
  const ctaText = document.getElementById("hero-download-label");
  const artifactEl = document.getElementById("hero-artifact-name");
  const platformLabelEl = document.getElementById("hero-platform-label");
  const snippetEl = document.getElementById("install-snippet-code");
  if (!cta) return;

  const plat = state.platform;
  const cfg = state.config;
  const url = cfg.links.downloads?.[plat] || cfg.links.releases;
  const artifact = cfg.links.artifacts?.[plat] || "";

  cta.setAttribute("href", url);
  if (ctaText) {
    ctaText.textContent = `${t("hero.downloadDetected")} ${t(`hero.plat.${plat}`)}`;
  }
  if (artifactEl) {
    artifactEl.textContent = artifact;
  }
  if (platformLabelEl) {
    platformLabelEl.textContent = PLATFORM_LABELS[plat] || plat;
  }
  if (snippetEl) {
    snippetEl.textContent = (PLATFORM_COMMANDS[plat] || "").replace("0.2.0", cfg.version);
  }

  document.querySelectorAll("[data-platform]").forEach((btn) => {
    const isSelected = btn.getAttribute("data-platform") === plat;
    btn.setAttribute("aria-pressed", String(isSelected));
  });
}

function renderScreenshot() {
  const img = document.getElementById("showcase-image");
  const caption = document.getElementById("showcase-caption");
  if (!img) return;

  const key = state.activeScreen;
  const map =
    state.lang === "en" && state.config.screenshotsEn
      ? state.config.screenshotsEn
      : state.config.screenshots;
  const src = map?.[key] || state.config.screenshots?.[key] || DEFAULT_CONFIG.screenshots.fleet;
  img.setAttribute("src", src);
  img.setAttribute("alt", t(`screens.cap.${key}`));
  if (caption) {
    caption.textContent = t(`screens.cap.${key}`);
  }

  document.querySelectorAll("[data-screen-tab]").forEach((btn) => {
    const selected = btn.getAttribute("data-screen-tab") === key;
    btn.setAttribute("aria-selected", String(selected));
  });
}

function renderFeatureDetail() {
  const panel = document.getElementById("feature-detail-panel");
  if (!panel) return;

  const key = FEATURE_KEYS.includes(state.activeFeature) ? state.activeFeature : "input";
  const badgeEl = panel.querySelector("[data-feat-badge]");
  const titleEl = panel.querySelector("[data-feat-title]");
  const descEl = panel.querySelector("[data-feat-desc]");
  const specEl = panel.querySelector("[data-feat-spec]");

  if (badgeEl) badgeEl.textContent = t(`feat.${key}.badge`);
  if (titleEl) titleEl.textContent = t(`feat.${key}.title`);
  if (descEl) descEl.textContent = t(`feat.${key}.desc`);
  if (specEl) specEl.textContent = t(`feat.${key}.spec`);

  for (let i = 1; i <= 4; i++) {
    const bEl = panel.querySelector(`[data-feat-b="${i}"]`);
    if (bEl) bEl.textContent = t(`feat.${key}.b${i}`);
  }

  document.querySelectorAll("[data-feature-tab]").forEach((btn) => {
    const selected = btn.getAttribute("data-feature-tab") === key;
    btn.setAttribute("aria-selected", String(selected));
  });
}

function bindEvents() {
  const langToggle = document.getElementById("lang-toggle");
  if (langToggle) {
    langToggle.addEventListener("click", () => {
      state.lang = state.lang === "ru" ? "en" : "ru";
      try {
        window.localStorage.setItem("bridge-lang", state.lang);
      } catch {
        // Ignore storage errors.
      }
      applyTranslations();
    });
  }

  const themeToggle = document.getElementById("theme-toggle");
  if (themeToggle) {
    themeToggle.addEventListener("click", () => {
      applyTheme(state.theme === "dark" ? "light" : "dark");
    });
  }

  document.querySelectorAll("[data-platform]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const plat = btn.getAttribute("data-platform");
      if (plat) {
        state.platform = plat;
        renderDownloadWidget();
      }
    });
  });

  const copyBtn = document.getElementById("copy-install-btn");
  if (copyBtn) {
    copyBtn.addEventListener("click", async () => {
      const code = document.getElementById("install-snippet-code")?.textContent ?? "";
      if (!code) return;
      try {
        await navigator.clipboard.writeText(code);
        copyBtn.textContent = t("hero.copied");
        window.setTimeout(() => {
          copyBtn.textContent = t("hero.copy");
        }, 1600);
      } catch {
        // Fallback selection if clipboard API unavailable.
      }
    });
  }

  document.querySelectorAll("[data-screen-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const key = btn.getAttribute("data-screen-tab");
      if (key) {
        state.activeScreen = key;
        renderScreenshot();
      }
    });
  });

  document.querySelectorAll("[data-feature-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const key = btn.getAttribute("data-feature-tab");
      if (key) {
        state.activeFeature = key;
        renderFeatureDetail();
      }
    });
  });
}

async function loadConfig() {
  try {
    const res = await fetch("./config.json", { cache: "no-cache" });
    if (res.ok) {
      const parsed = await res.json();
      state.config = {
        ...DEFAULT_CONFIG,
        ...parsed,
        pricing: { ...DEFAULT_CONFIG.pricing, ...(parsed.pricing || {}) },
        checkout: { ...DEFAULT_CONFIG.checkout, ...(parsed.checkout || {}) },
        links: {
          ...DEFAULT_CONFIG.links,
          ...(parsed.links || {}),
          downloads: { ...DEFAULT_CONFIG.links.downloads, ...(parsed.links?.downloads || {}) },
          artifacts: { ...DEFAULT_CONFIG.links.artifacts, ...(parsed.links?.artifacts || {}) },
        },
        contact: { ...DEFAULT_CONFIG.contact, ...(parsed.contact || {}) },
        screenshots: { ...DEFAULT_CONFIG.screenshots, ...(parsed.screenshots || {}) },
        screenshotsEn: { ...DEFAULT_CONFIG.screenshotsEn, ...(parsed.screenshotsEn || {}) },
      };
    }
  } catch {
    // Keep DEFAULT_CONFIG when previewed via file:// protocol.
  }
}

async function init() {
  state.lang = detectInitialLang();
  state.theme = detectInitialTheme();
  state.platform = detectPlatform();

  bindEvents();
  hydrateConfigLinks();
  applyTranslations();

  await loadConfig();
  hydrateConfigLinks();
  applyTranslations();
}

init();
