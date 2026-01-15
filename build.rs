fn main() {
    // Only link libvterm if the feature is enabled
    if std::env::var("CARGO_FEATURE_BACKEND_LIBVTERM").is_ok() {
        // Add Homebrew paths for macOS (Apple Silicon)
        // This ensures the linker finds libvterm even if it's not in standard system paths
        println!("cargo:rustc-link-search=native=/opt/homebrew/lib");
        println!("cargo:rustc-link-search=native=/opt/homebrew/Cellar/libvterm/0.3.3/lib");

        // Link against system libvterm
        println!("cargo:rustc-link-lib=vterm");
    }
    
    println!("cargo:rerun-if-changed=build.rs");
}
