# Third-Party Notices

Bridge incorporates open-source software components across its Rust workspace, desktop UI/Tauri shell, and Android companion application. All runtime dependencies comply with `docs/adr/0013-licensing-and-dependencies.md` and `deny.toml` (permissive licenses only; no copyleft runtime dependencies).

## Permitted Runtime Licenses

All runtime dependencies are licensed under one or more of the following OSI-approved permissive licenses:

- `MIT`
- `Apache-2.0`
- `Apache-2.0 WITH LLVM-exception`
- `BSD-2-Clause`
- `BSD-3-Clause`
- `ISC`
- `Zlib`
- `Unicode-3.0`
- `0BSD`
- `CC0-1.0`

## Unmodified `MPL-2.0` Exceptions (`deny.toml`)

In accordance with `docs/adr/0013-licensing-and-dependencies.md`, the following unmodified Rust crates are explicitly permitted under `MPL-2.0`:

| Crate | Purpose |
| --- | --- |
| `option-ext` | Helper trait used by `directories` / `dirs-sys` |
| `cssparser` | CSS tokenizer used by Tauri WebView tooling |
| `cssparser-macros` | Compile-time proc-macro support for `cssparser` |
| `dtoa-short` | Float formatting used by `cssparser` |
| `selectors` | CSS selector engine used alongside `cssparser` |
| `uniffi` | Kotlin/Swift FFI bindings generator for `crates/ffi` |

## Ecosystems & Verification

1. **Rust Workspace (`crates/`, `xtask/`, `fuzz/`, `apps/desktop/src-tauri/`):**
   - Policy manifest: `deny.toml`
   - Major crates include `quinn` / `rustls` / `ring` (QUIC & TLS 1.3), `tokio` (async runtime), `serde` / `postcard` (wire framing), `blake3` (content integrity), `tauri` (desktop shell), `x11rb` (X11 backend), `windows` / `windows-sys` (Windows backend), `objc2` (macOS bindings), `midir` / `alsa` (MIDI routing), `uniffi` (mobile FFI), and `criterion` (benchmarks, dev-only).
   - Verify with:
     ```bash
     cargo deny --locked check bans licenses sources
     cargo deny --locked --manifest-path fuzz/Cargo.toml check licenses
     cargo xtask check-deps
     ```

2. **Desktop Frontend (`apps/desktop/`):**
   - Runtime bundle (`dependencies` in `apps/desktop/package-lock.json`, non-dev packages) uses `@tauri-apps/api`, `@tauri-apps/plugin-dialog`, and transitive runtime dependencies under `MIT OR Apache-2.0`.
   - Build/test tooling (`devDependencies`, such as Svelte, Vite, TypeScript, Vitest, Playwright) is not shipped in release binaries.
   - Verify with:
     ```bash
     cd apps/desktop && npm run check:licenses
     ```

3. **Android Application (`apps/android/`):**
   - Uses Jetpack Compose, AndroidX Core/Activity/Lifecycle/Navigation, Kotlin Coroutines, and JNA (`Apache-2.0`).

4. **Windows Installer Toolchain (`apps/desktop/src-tauri/windows/hooks.nsh`):**
   - Tauri NSIS installer hooks configure Windows Defender Firewall rules for Private networks without third-party runtime dependencies under the Apache-2.0 license.
