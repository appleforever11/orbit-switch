fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=native/Sidebar.m");
        println!("cargo:rustc-link-lib=framework=CoreServices");
        cc::Build::new()
            .file("native/Sidebar.m")
            .flag("-fobjc-arc")
            .flag("-Wno-deprecated-declarations")
            .compile("orbit_sidebar");
    }
}
