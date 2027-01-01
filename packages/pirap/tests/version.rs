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
fn a_wrong_call_is_refused_before_a_window_opens() {
    for arguments in [&["--nonsense"][..], &["--workspace"]] {
        let output = pirap(arguments);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("usage: pirap"));
    }
}
