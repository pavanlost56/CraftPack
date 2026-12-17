fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=src/settings.m");
        println!("cargo:rustc-link-lib=framework=AppKit");
        cc::Build::new()
            .file("src/settings.m")
            .flag("-fobjc-arc")
            .compile("craftpack_ui");
    }
}
