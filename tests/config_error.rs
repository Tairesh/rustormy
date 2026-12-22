//! Runs the real binary. Linux only: other platforms ignore `XDG_CONFIG_HOME`.
#![cfg(target_os = "linux")]

use std::fs;
use std::process::Command;

/// Stderr of a run that fails before it fetches anything
fn startup_error(name: &str, config: &str, envs: &[(&str, &str)]) -> String {
    let home = std::env::temp_dir().join(format!("rustormy_{name}_{}", std::process::id()));
    fs::create_dir_all(home.join("rustormy")).unwrap();
    fs::write(home.join("rustormy/config.toml"), config).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rustormy"))
        .env("XDG_CONFIG_HOME", &home)
        .envs(envs.iter().copied())
        .output()
        .unwrap();
    fs::remove_dir_all(home).unwrap();
    assert_eq!(output.status.code(), Some(1));
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn config_error_names_the_option_and_does_not_print_api_keys() {
    let stderr = startup_error(
        "config_error",
        "[api_keys]\nopen_weather_mpa = \"secret\"\n",
        &[],
    );
    assert!(
        stderr.starts_with("Error: Failed to parse config file: "),
        "{stderr}"
    );
    assert!(stderr.contains("line 2"), "{stderr}");
    assert!(
        stderr.contains("unknown field `open_weather_mpa`"),
        "{stderr}"
    );
    assert!(!stderr.contains("secret"), "{stderr}");
}

#[test]
fn http_client_error_shows_its_cause() {
    let stderr = startup_error(
        "http_client_error",
        "city = \"Paris\"\nproviders = [\"om\"]\n",
        &[
            ("SSL_CERT_FILE", "/nonexistent"),
            ("SSL_CERT_DIR", "/nonexistent"),
        ],
    );
    assert!(stderr.contains("builder error: "), "{stderr}");
}
