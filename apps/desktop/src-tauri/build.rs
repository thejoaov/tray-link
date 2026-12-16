fn main() {
    println!("cargo:rerun-if-changed=../../../package.json");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        build_swift_ui();
    }
    tauri_build::build();
}

fn build_swift_ui() {
    use std::{env, path::PathBuf, process::Command};

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Missing Cargo output directory"));
    let sources = [
        "../native/macos/Presenter.swift",
        "../native/macos/SurfaceView.swift",
    ];
    for source in sources {
        println!("cargo:rerun-if-changed={source}");
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => panic!("Unsupported architecture for the macOS UI"),
    };
    let swift = Command::new("xcrun")
        .args(["--find", "swiftc"])
        .output()
        .expect("Xcode is required to compile the native interface");
    assert!(swift.status.success(), "Could not locate swiftc");
    let swift = PathBuf::from(String::from_utf8_lossy(&swift.stdout).trim());
    let status = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "swiftc",
            "-emit-library",
            "-static",
            "-parse-as-library",
            "-O",
            "-module-name",
            "TrayLinkUI",
        ])
        .arg("-target")
        .arg(format!("{arch}-apple-macosx13.0"))
        .args(sources)
        .arg("-o")
        .arg(out.join("libtray_link_ui.a"))
        .status()
        .expect("Could not run swiftc");
    assert!(status.success(), "Could not compile the SwiftUI interface");
    let toolchain = swift
        .parent()
        .and_then(std::path::Path::parent)
        .expect("Invalid Swift toolchain path");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!(
        "cargo:rustc-link-search=native={}/lib/swift/macosx",
        toolchain.display()
    );
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-lib=static=tray_link_ui");
    println!("cargo:rustc-link-lib=framework=SwiftUI");
    println!("cargo:rustc-link-lib=framework=AppKit");
}
