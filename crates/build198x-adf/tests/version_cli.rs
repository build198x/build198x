use std::process::Command;

#[test]
fn version_flags_print_the_package_version() {
    for flag in ["--version", "-V"] {
        let output = Command::new(env!("CARGO_BIN_EXE_build198x-adf"))
            .arg(flag)
            .output()
            .expect("run standalone ADF CLI");
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).expect("UTF-8 version"),
            format!("build198x-adf {}\n", env!("CARGO_PKG_VERSION"))
        );
    }
}
