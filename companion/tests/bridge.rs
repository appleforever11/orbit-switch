//! Exercise the same C exchange and USB state machines as the NRO on a
//! simulated card. No hardware, SD mounts, console SDKs or network required.
#![cfg(all(unix, feature = "unified"))]

use std::process::Command;

#[test]
fn offline_transport() {
    let model = orbit_link::MODEL;
    let exe = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("orbit-bridge-test-{model}"));
    let result = Command::new("cc")
        .arg(format!("-DORBIT_MODEL={model}"))
        .args([
            "-std=gnu11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "tests/bridge.c",
            "-o",
        ])
        .arg(&exe)
        .status()
        .expect("run the host C compiler");
    assert!(result.success());
    assert!(Command::new(&exe).status().unwrap().success());
}
