//! Personal distributions do not inherit managed-service configuration.

pub fn is_personal_build() -> bool {
    matches!(
        option_env!("LUMEN_PERSONAL_BUILD"),
        Some("1") | Some("true")
    )
}

fn is_managed_environment_key(key: &str) -> bool {
    let key = key.to_ascii_uppercase();
    let key = key.strip_prefix("VITE_").unwrap_or(&key);
    [
        "LUMEN_API_",
        "LUMEN_ENTITLEMENT_",
        "LUMEN_SUPABASE_",
        "LUMEN_CLOUD_",
        "LUMEN_PADDLE_",
        "LUMEN_TEST_API_",
        "LUMEN_SONIOX_",
        "LUMEN_SPEECHMATICS_",
        "LUMEN_ELEVENLABS_",
        "LUMEN_ASSEMBLYAI_",
        "LUMEN_META_",
        "LUMEN_GLADIA_",
    ]
    .iter()
    .any(|prefix| key.starts_with(prefix))
}

/// Called only at process startup, before any worker or network client starts.
/// This changes this process's environment, never the shell or another process.
pub fn clear_managed_environment() {
    if ["LUMEN_TEST_REPLAY", "LUMEN_TEST_DATA_DIR"]
        .iter()
        .any(|key| std::env::var_os(key).is_some_and(|value| !value.is_empty()))
    {
        eprintln!("Personal builds cannot run the managed replay harness. Use the documented isolated replay build; the normal library was not opened.");
        std::process::exit(2);
    }
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(is_managed_environment_key) {
            std::env::remove_var(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_managed_environment_key;

    #[test]
    fn inherited_managed_configuration_is_removed_in_an_isolated_process() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "personal_mode::tests::isolated_environment_probe",
                "--ignored",
            ])
            .env("LUMEN_API_URL", "https://synthetic.invalid")
            .env("LUMEN_CLOUD_SYNC_URL", "libsql://synthetic.invalid")
            .env("LUMEN_CLOUD_SYNC_AUTH_TOKEN", "synthetic-test-token")
            .env("LUMEN_CLOUD_SYNC_HEADLESS", "1")
            .env("LUMEN_SUPABASE_ANON_KEY", "synthetic-test-key")
            .env_remove("LUMEN_TEST_REPLAY")
            .env_remove("LUMEN_TEST_DATA_DIR")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "isolated personal environment probe failed"
        );
    }

    #[test]
    #[ignore = "runs only in the isolated child process"]
    fn isolated_environment_probe() {
        super::clear_managed_environment();
        for key in [
            "LUMEN_API_URL",
            "LUMEN_CLOUD_SYNC_URL",
            "LUMEN_CLOUD_SYNC_AUTH_TOKEN",
            "LUMEN_CLOUD_SYNC_HEADLESS",
            "LUMEN_SUPABASE_ANON_KEY",
        ] {
            assert!(
                std::env::var_os(key).is_none(),
                "managed setting survived: {key}"
            );
        }
    }

    #[test]
    fn personal_startup_excludes_every_managed_channel_and_preserves_device_runtime() {
        for key in [
            "LUMEN_API_URL",
            "LUMEN_SUPABASE_ANON_KEY",
            "LUMEN_CLOUD_SYNC_HEADLESS",
            "LUMEN_CLOUD_SYNC_AUTH_TOKEN",
            "VITE_LUMEN_API_URL",
            "LUMEN_TEST_API_TOKEN",
            "LUMEN_SONIOX_API_KEY",
        ] {
            assert!(is_managed_environment_key(key), "{key}");
        }
        for key in [
            "HOME",
            "PATH",
            "LUMEN_TEST_DATA_DIR",
            "LUMEN_PERSONAL_BUILD",
            "LUMEN_MANAGED_RELEASE",
            "CARGO_TARGET_DIR",
        ] {
            assert!(!is_managed_environment_key(key), "{key}");
        }
    }
}
