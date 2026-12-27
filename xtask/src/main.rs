#![allow(clippy::print_stdout, clippy::print_stderr)]

mod bench;
mod deps;
mod license;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask <command>

commands:
  check-deps            fail if pure crates depend on OS, async or network crates
  bench-check [--strict]  compare criterion estimates with benches/targets.toml
  license-keygen [--out <path>] [--force]
                        generate an Ed25519 license signing keypair outside the repo
  sign-license --plan <pro|team> --holder <name> [--days <N> | --lifetime]
               [--max-devices <N>] [--license-id <id>] [--key-file <path>]
                        sign a BRIDGE-PRO-... offline license token
  verify-license <token> [--pubkey-hex <hex>] [--now <unix>]
                        verify a BRIDGE-PRO-... token using bridge-license";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("check-deps") => deps::run(&workspace_root()),
        Some("bench-check") => bench::run(&workspace_root(), args.iter().any(|a| a == "--strict")),
        Some("license-keygen") => license::run_keygen(&workspace_root(), &args[1..]),
        Some("sign-license") => license::run_sign(&args[1..]),
        Some("verify-license") => license::run_verify(&args[1..]),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}
