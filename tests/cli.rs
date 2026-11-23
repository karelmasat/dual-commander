//! Command-line flags of the real binary. The release pipeline relies on
//! `--version` printing the Cargo.toml version (it smoke-tests the packages with it).

use std::process::Command;

fn run(arg: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_dual-commander"))
        .arg(arg)
        .output()
        .expect("run dual-commander");
    assert!(out.status.success(), "{arg}: exit status {}", out.status);
    String::from_utf8(out.stdout).expect("UTF-8 output")
}

#[test]
fn version_flag_prints_the_cargo_version() {
    let expected = format!("Dual Commander {}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(run("--version"), expected);
    assert_eq!(run("-V"), expected);
}

#[test]
fn help_flag_prints_usage_and_options() {
    let help = run("--help");
    assert!(
        help.starts_with(&format!("Dual Commander {}", env!("CARGO_PKG_VERSION"))),
        "{help}"
    );
    assert!(help.contains("Usage: dual-commander [LEFT_DIR] [RIGHT_DIR]"), "{help}");
    assert!(help.contains("--version"), "{help}");
    assert_eq!(run("-h"), help);
}
