fn main() {
    // Only link libvterm if the feature is enabled
    if std::env::var("CARGO_FEATURE_BACKEND_LIBVTERM").is_ok() {
        // Try pkg-config first for cross-platform support
        if let Ok(lib) = pkg_config::probe_library("vterm") {
            // pkg-config found libvterm, paths are automatically added
            for path in &lib.link_paths {
                println!("cargo:rustc-link-search=native={}", path.display());
            }
            // Use dynamic linking when found via pkg-config
            println!("cargo:rustc-link-lib=vterm");
        } else {
            // Fallback: manual path configuration
            let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

            match target_os.as_str() {
                "macos" => {
                    // macOS: Homebrew paths (Apple Silicon and Intel)
                    let brew_prefixes = ["/opt/homebrew", "/usr/local"];
                    for prefix in &brew_prefixes {
                        let lib_path = format!("{}/lib", prefix);
                        let cellar_path = format!("{}/Cellar/libvterm/0.3.3/lib", prefix);
                        println!("cargo:rustc-link-search=native={}", lib_path);
                        println!("cargo:rustc-link-search=native={}", cellar_path);
                    }
                    // Prefer static linking on macOS for portability
                    println!("cargo:rustc-link-lib=static=vterm");
                }
                "linux" => {
                    // Linux: standard system paths
                    println!("cargo:rustc-link-search=native=/usr/lib");
                    println!("cargo:rustc-link-search=native=/usr/lib/x86_64-linux-gnu");
                    println!("cargo:rustc-link-search=native=/usr/local/lib");
                    // Use dynamic linking on Linux (static libs often not available)
                    println!("cargo:rustc-link-lib=vterm");
                }
                _ => {
                    // Other platforms: try dynamic linking
                    println!("cargo:rustc-link-lib=vterm");
                }
            }
        }
    }

    println!("cargo:rerun-if-changed=build.rs");
}
