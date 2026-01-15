fn main() {
    // Only link libvterm if the feature is enabled
    if std::env::var("CARGO_FEATURE_BACKEND_LIBVTERM").is_ok() {
        // Add Homebrew paths for macOS (Apple Silicon)
        // This ensures the linker finds libvterm even if it's not in standard system paths
        let brew_prefix = "/opt/homebrew";
        let lib_path = format!("{}/lib", brew_prefix);
        let cellar_path = format!("{}/Cellar/libvterm/0.3.3/lib", brew_prefix);

        println!("cargo:rustc-link-search=native={}", lib_path);
        println!("cargo:rustc-link-search=native={}", cellar_path);

        // Link against system libvterm statically
        // This avoids runtime dependency issues (module-init-failed) and makes the module portable
        println!("cargo:rustc-link-lib=static=vterm");
    }
    
    println!("cargo:rerun-if-changed=build.rs");
}
