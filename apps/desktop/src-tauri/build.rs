use std::path::{Path, PathBuf};

fn main() {
    // Expose Cargo's `TARGET` to `main.rs` so we can find the Tauri `externalBin` file
    // (`lumen-sidecar-<triple>.exe` / `lumen-sidecar-<triple>`) next to the main executable.
    println!(
        "cargo:rustc-env=LUMEN_BUILD_TARGET={}",
        std::env::var("TARGET").expect("Cargo always sets TARGET for build.rs")
    );

    ensure_sidecar_external_bin_resource();

    tauri_build::build()
}

fn is_nonempty_file(path: &Path) -> bool {
    path.is_file() && path.metadata().map(|m| m.len()).unwrap_or(0) > 0
}

/// `bundle.externalBin` in `tauri.conf.json` requires `binaries/lumen-sidecar-<TARGET>{.exe}`
/// to exist before `tauri_build::build()` runs. Release CI copies the PyInstaller output
/// into `binaries/` first; for local dev we copy `apps/sidecar/dist/...` when present, or
/// write a **0-byte stub** so `tauri dev` compiles. Runtime treats empty stubs as absent
/// and uses the venv Python sidecar (`main.rs` / `is_real_binary`).
fn ensure_sidecar_external_bin_resource() {
    let target = std::env::var("TARGET").expect("TARGET");
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bin_dir = manifest_dir.join("binaries");
    let filename = if target.contains("windows") {
        format!("lumen-sidecar-{target}.exe")
    } else {
        format!("lumen-sidecar-{target}")
    };
    let dest = bin_dir.join(&filename);

    if is_nonempty_file(&dest) {
        println!("cargo:rerun-if-changed={}", dest.display());
        return;
    }

    let dist_dir = manifest_dir.join("../../sidecar/dist/lumen-sidecar");
    let dist_bin = if target.contains("windows") {
        dist_dir.join("lumen-sidecar.exe")
    } else {
        dist_dir.join("lumen-sidecar")
    };

    std::fs::create_dir_all(&bin_dir).expect("create src-tauri/binaries/");

    if is_nonempty_file(&dist_bin) {
        std::fs::copy(&dist_bin, &dest).unwrap_or_else(|e| {
            panic!(
                "copy PyInstaller sidecar {} -> {}: {e}",
                dist_bin.display(),
                dest.display()
            );
        });
        println!("cargo:rerun-if-changed={}", dist_bin.display());
        println!("cargo:rerun-if-changed={}", dest.display());
        return;
    }

    if dest.exists() && !is_nonempty_file(&dest) {
        if dist_bin.exists() {
            println!("cargo:rerun-if-changed={}", dist_bin.display());
        }
        println!("cargo:rerun-if-changed={}", dest.display());
        return;
    }

    std::fs::write(&dest, []).expect("write 0-byte sidecar stub for tauri externalBin");
    if dist_bin.exists() {
        println!("cargo:rerun-if-changed={}", dist_bin.display());
    }
    println!("cargo:rerun-if-changed={}", dest.display());
}
