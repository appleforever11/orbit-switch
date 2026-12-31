fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=native/Sidebar.m");
        println!("cargo:rustc-link-lib=framework=CoreServices");
        println!("cargo:rerun-if-changed=native/Vision.m");
        println!("cargo:rustc-link-lib=framework=Vision");
        println!("cargo:rustc-link-lib=framework=Security");
        println!("cargo:rerun-if-changed=native/Capture.m");
        println!("cargo:rerun-if-changed=native/EclipseMedia.m");
        for framework in [
            "AVFoundation",
            "CoreGraphics",
            "CoreMedia",
            "CoreVideo",
            "Accelerate",
            "AudioToolbox",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
        println!("cargo:rerun-if-changed=native/Settings.m");
        println!("cargo:rerun-if-changed=native/AgentBar.m");
        println!("cargo:rerun-if-changed=native/DirectTouch.m");
        println!("cargo:rerun-if-changed=native/Gamepad.m");
        println!("cargo:rustc-link-lib=framework=GameController");
        println!("cargo:rustc-link-lib=framework=CoreWLAN");
        cc::Build::new()
            .file("native/AgentBar.m")
            .file("native/DirectTouch.m")
            .file("native/Gamepad.m")
            .file("native/Settings.m")
            .file("native/Capture.m")
            .file("native/EclipseMedia.m")
            .flag("-fblocks")
            .file("native/Vision.m")
            .file("native/Sidebar.m")
            .flag("-fobjc-arc")
            .flag("-Wno-deprecated-declarations")
            .compile("orbit_sidebar");
    }
}
