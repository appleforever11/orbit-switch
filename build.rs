fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=native/Sidebar.m");
        println!("cargo:rustc-link-lib=framework=CoreServices");
        println!("cargo:rerun-if-changed=native/Vision.m");
        println!("cargo:rustc-link-lib=framework=Vision");
        println!("cargo:rerun-if-changed=native/Capture.m");
        for framework in [
            "AVFoundation",
            "CoreMedia",
            "CoreVideo",
            "Accelerate",
            "AudioToolbox",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
        cc::Build::new()
            .file("native/Capture.m")
            .flag("-fblocks")
            .file("native/Vision.m")
            .file("native/Sidebar.m")
            .flag("-fobjc-arc")
            .flag("-Wno-deprecated-declarations")
            .compile("orbit_sidebar");
    }
}
