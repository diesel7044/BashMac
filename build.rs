// Optional stand-only owner consent UI. Default CLI remains a zero-dependency Rust binary.
// Cargo never runs the helper. There is no authentication prompt during build/test.
use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=tests/lab/owner_consent.m");
    if env::var_os("CARGO_FEATURE_REVIEWED_ADMIN_LAB").is_none()
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos")
    {
        return;
    }
    let dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    let obj = dir.join("owner_consent.o");
    let lib = dir.join("libBashMacOwnerConsent.a");
    let built = Command::new("/usr/bin/xcrun")
        .args([
            "--sdk",
            "macosx",
            "clang",
            "-fobjc-arc",
            "-fblocks",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-c",
            "tests/lab/owner_consent.m",
            "-o",
        ])
        .arg(&obj)
        .status();
    assert!(
        built.is_ok_and(|s| s.success()),
        "Cannot compile native owner confirmation; feature unavailable."
    );
    let arc = Command::new("/usr/bin/xcrun")
        .args(["--sdk", "macosx", "libtool", "-static", "-o"])
        .arg(&lib)
        .arg(&obj)
        .status();
    assert!(
        arc.is_ok_and(|s| s.success()),
        "Cannot link native owner confirmation; feature unavailable."
    );
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static=BashMacOwnerConsent");
    println!("cargo:rustc-link-lib=framework=LocalAuthentication");
    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-lib=objc");
}
