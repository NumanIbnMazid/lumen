fn main() {
    // Expose Cargo's `TARGET` to `main.rs` so we can find the Tauri `externalBin` file
    // (`lumen-sidecar-<triple>.exe` / `lumen-sidecar-<triple>`) next to the main executable.
    println!(
        "cargo:rustc-env=LUMEN_BUILD_TARGET={}",
        std::env::var("TARGET").expect("Cargo always sets TARGET for build.rs")
    );
    tauri_build::build()
}
