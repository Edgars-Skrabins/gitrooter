use std::process::Command;

#[test]
fn the_app_binary_answers_askpass_prompts() {
    let output = Command::new(env!("CARGO_BIN_EXE_gitrooter"))
        .arg("Password for 'https://x-access-token@github.com': ")
        .env("GITROOTER_ASKPASS", "1")
        .env("GITROOTER_ASKPASS_USERNAME", "x-access-token")
        .env("GITROOTER_ASKPASS_TOKEN", "gho_secret")
        .env("GITROOTER_ASKPASS_HOST", "github.com")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "gho_secret");
}

#[test]
fn the_app_binary_refuses_unknown_askpass_prompts() {
    let output = Command::new(env!("CARGO_BIN_EXE_gitrooter"))
        .arg("Are you sure you want to continue connecting? ")
        .env("GITROOTER_ASKPASS", "1")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
}

#[test]
fn the_app_binary_refuses_prompts_for_other_hosts() {
    let output = Command::new(env!("CARGO_BIN_EXE_gitrooter"))
        .arg("Password for 'https://x-access-token@evil.example': ")
        .env("GITROOTER_ASKPASS", "1")
        .env("GITROOTER_ASKPASS_USERNAME", "x-access-token")
        .env("GITROOTER_ASKPASS_TOKEN", "gho_secret")
        .env("GITROOTER_ASKPASS_HOST", "github.com")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
}
