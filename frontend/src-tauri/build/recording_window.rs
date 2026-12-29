//! Compiles the recording window (SwiftUI) into a static library.

use std::path::{Path, PathBuf};
use std::process::Command;

const SOURCES: &str = "recording-window";
/// The same as in .cargo/config.toml
const MACOS: &str = "14.2";

pub fn build() {
    println!("cargo:rerun-if-changed={SOURCES}");
    let mut sources: Vec<PathBuf> = std::fs::read_dir(SOURCES)
        .expect("The recording window is missing")
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "swift"))
        .collect();
    sources.sort();

    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64".to_string(),
        other => other.to_string(),
    };
    let target = format!("{arch}-apple-macosx{MACOS}");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let library = out.join("librecording_window.a");

    let mut swiftc = Command::new("xcrun");
    swiftc.args(["--sdk", "macosx", "swiftc", "-emit-library", "-static", "-parse-as-library", "-swift-version", "5"]);
    swiftc.args(["-module-name", "RecordingWindow", "-target", &target, "-o"]).arg(&library).args(&sources);
    // Debug builds of Swift are slow to draw, so always optimized
    swiftc.arg("-O");
    let status = swiftc.status().expect("Install Xcode or its command line tools: xcode-select --install");
    assert!(status.success(), "The recording window does not compile");

    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=recording_window");
    for framework in ["AppKit", "SwiftUI", "Carbon", "QuartzCore", "CoreAudio", "AudioToolbox", "ScreenCaptureKit", "IOKit", "EventKit", "UserNotifications", "SystemConfiguration"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    for path in runtime_paths(&target) {
        println!("cargo:rustc-link-search=native={path}");
    }
}

/// Where the linker finds the Swift runtime. The app uses the one of the system.
fn runtime_paths(target: &str) -> Vec<String> {
    let output = Command::new("xcrun")
        .args(["--sdk", "macosx", "swiftc", "-target", target, "-print-target-info"])
        .output()
        .expect("swiftc does not run");
    let info: serde_json::Value = serde_json::from_slice(&output.stdout).expect("swiftc -print-target-info");
    let paths = info["paths"]["runtimeLibraryPaths"].as_array().cloned().unwrap_or_default();
    paths.iter().filter_map(|path| path.as_str()).filter(|path| Path::new(path).exists()).map(String::from).collect()
}
