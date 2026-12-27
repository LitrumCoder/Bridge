# Third-Party Notices

Bridge incorporates open-source software components across its Rust workspace, desktop UI/Tauri shell, Android companion application, and optional license webhook server. All runtime dependencies comply with `docs/adr/0013-licensing-and-dependencies.md` and `deny.toml` (permissive licenses only; no copyleft runtime dependencies).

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
| `uniffi` (`uniffi_bindgen`, `uniffi_build`, `uniffi_core`, `uniffi_internal_macros`, `uniffi_macros`, `uniffi_meta`, `uniffi_pipeline`, `uniffi_udl`) | Kotlin/Swift FFI bindings generator for `crates/ffi` |

## Ecosystems & Verification

1. **Rust Workspace (`crates/`, `xtask/`, `fuzz/`, `apps/desktop/src-tauri/`):**
   - Policy manifest: `deny.toml`
   - Key runtime crates:
     - **Transport, Crypto & Licensing:** `quinn` (`MIT OR Apache-2.0`), `rustls` (`Apache-2.0 OR ISC OR MIT`), `ring` (`Apache-2.0 AND ISC` — TLS 1.3, Ed25519 offline licenses, manifest signatures, SAS derivation), `spake2` (`MIT OR Apache-2.0`), `blake3` (`CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception`), `sha2` (`MIT OR Apache-2.0`).
     - **Discovery & Networking:** `mdns-sd` (`Apache-2.0 OR MIT`), `if-addrs` (`MIT OR BSD-3-Clause` — interface enumeration for VPN-safe LAN selection & Network Doctor), `socket2` (`MIT OR Apache-2.0` — UDP LAN Broadcast Beacon).
     - **Auto-Updater & HTTP:** `reqwest` (`MIT OR Apache-2.0`), `hyper` (`MIT`), `hyper-rustls` (`Apache-2.0 OR ISC OR MIT`), `tokio-rustls` (`MIT OR Apache-2.0`), `rustls-platform-verifier` (`MIT OR Apache-2.0`), `rustls-native-certs` (`Apache-2.0 OR ISC OR MIT`), `semver` (`MIT OR Apache-2.0`), `futures-util` (`MIT OR Apache-2.0`).
     - **Async, Serialization & CLI:** `tokio` (`MIT`), `serde` / `postcard` (`MIT OR Apache-2.0`), `clap` (`MIT OR Apache-2.0`), `qrcode` (`MIT OR Apache-2.0`).
     - **Desktop Shell & Platform Backends:** `tauri`, `tauri-plugin-dialog`, `tauri-plugin-single-instance` (`Apache-2.0 OR MIT`), `x11rb` (`MIT OR Apache-2.0`), `windows` / `windows-sys` (`MIT OR Apache-2.0`), `objc2` (`MIT`), `midir` (`MIT`), `uniffi` (`MPL-2.0`), and `criterion` (benchmarks, dev-only).
   - Verify with:
     ```bash
     cargo deny --locked check bans licenses sources
     cargo deny --locked --manifest-path fuzz/Cargo.toml check licenses
     cargo deny --locked --manifest-path apps/desktop/src-tauri/Cargo.toml check licenses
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
   - Uses Jetpack Compose, AndroidX Core/Activity/Lifecycle/DocumentFile, CameraX, ZXing Core, Kotlin Coroutines, and JNA (`Apache-2.0`).

4. **License Webhook Server (`services/license-webhook/`):**
   - Zero third-party runtime dependencies (uses built-in WebCrypto and Fetch API on Cloudflare Workers and Node 22+); `typescript` and `@types/node` are `devDependencies` only.

5. **Windows Installer Toolchain (`apps/desktop/src-tauri/windows/hooks.nsh`):**
   - Tauri NSIS installer hooks configure Windows Defender Firewall rules for Private networks (UDP `47800`, UDP `47801`, and `bridged.exe`) without third-party runtime dependencies.
