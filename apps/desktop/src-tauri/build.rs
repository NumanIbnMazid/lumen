fn main() {
    for name in [
        "LUMEN_PERSONAL_BUILD",
        "LUMEN_MANAGED_RELEASE",
        "LUMEN_API_URL",
        "LUMEN_ENTITLEMENT_PUBLIC_KEY",
        "LUMEN_SUPABASE_URL",
        "LUMEN_SUPABASE_ANON_KEY",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let personal = matches!(
        std::env::var("LUMEN_PERSONAL_BUILD").as_deref(),
        Ok("1") | Ok("true")
    );
    if personal {
        for name in [
            "LUMEN_API_URL",
            "LUMEN_ENTITLEMENT_PUBLIC_KEY",
            "LUMEN_SUPABASE_URL",
            "LUMEN_SUPABASE_ANON_KEY",
        ] {
            assert!(
                std::env::var(name).unwrap_or_default().trim().is_empty(),
                "Personal builds cannot embed {name}; use pnpm desktop:personal build"
            );
        }
        assert!(
            !matches!(
                std::env::var("LUMEN_MANAGED_RELEASE").as_deref(),
                Ok("1") | Ok("true") | Ok("TRUE")
            ),
            "Choose a personal or managed build, not both"
        );
    }
    println!(
        "cargo:rustc-env=LUMEN_BUILD_TARGET={}",
        std::env::var("TARGET").expect("Cargo provides TARGET")
    );
    tauri_build::build()
}
