use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

fn main() {
    // A non-existent path makes cargo treat it as "changed" on every build, so
    // this script re-runs each compile and BUILD_UNIX always reflects the build
    // that actually produced the running binary (the whole point: telling apart
    // "latest build" from a stale one).
    println!("cargo:rerun-if-changed=NT_FORCE_RERUN");

    let hash = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let dirty = match git(&["status", "--porcelain"]) {
        Some(s) if !s.is_empty() => "+dirty",
        _ => "",
    };
    let build_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    println!("cargo:rustc-env=NT_GIT_HASH={}{}", hash, dirty);
    println!("cargo:rustc-env=NT_BUILD_UNIX={}", build_unix);

    tauri_build::build()
}
