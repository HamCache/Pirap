use std::process::Command;

fn pirap(arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_pirap"))
        .args(arguments)
        .output()
        .expect("cargo builds the binary before this test")
}

#[test]
fn version_is_the_workspace_version() {
    let output = pirap(&["--version"]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        concat!("pirap ", env!("CARGO_PKG_VERSION"), "\n")
    );
}

#[test]
fn every_other_call_says_the_app_is_not_built() {
    let output = pirap(&[]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("no window yet"));
}
