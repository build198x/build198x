//! `build198x crt`: the committed example, the reports, and every refusal
//! leaving an existing output untouched.
mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("build198x-crt-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("unique fixture directory");
        std::fs::write(path.join("code.bin"), [0x60]).expect("CODE");
        std::fs::write(path.join("game.prg"), [0x20, 0x80, 0x60]).expect("PRG");
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&self.0)
            .args(["crt", "-o", "out.crt"])
            .args(args)
            .output()
            .expect("run CLI")
    }
    fn read(&self) -> Vec<u8> {
        std::fs::read(self.0.join("out.crt")).expect("file")
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

const CODE: [&str; 4] = ["--code", "code.bin", "--load-address", "32800"];

#[test]
fn rebuilds_the_committed_example() {
    let example = common::fixtures().join("crt").join("c64-border");
    let f = Fixture::new("example");
    std::fs::copy(example.join("border.bin"), f.0.join("code.bin")).expect("copy");
    let out = f.run(&[&CODE[..], &["--name", "BORDER"]].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    let expected = std::fs::read(example.join("border.crt")).expect("committed example");
    assert!(
        f.read() == expected,
        "the cartridge master's output changed"
    );
}

#[test]
fn reports_what_went_into_the_cartridge() {
    let f = Fixture::new("report");
    let out = f.run(&["--code", "game.prg"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    let says = "8K cartridge; CODE 1 bytes at 32800, started at 32800";
    assert!(report.contains(says), "{report}");
    let prg = f.read();
    let out = f.run(&[&CODE[..], &["--force", "--format", "json"]].concat());
    let report = text(&out.stdout);
    assert!(out.status.success(), "{}", text(&out.stderr));
    for field in [
        "\"machine\":\"commodore-c64\"",
        "\"format\":\"commodore-c64-crt\"",
        "\"rom_size\":8192",
        "\"entry\":32800",
    ] {
        assert!(report.contains(field), "{field} missing from {report}");
    }
    assert!(f.read() == prg, "the same program, the same cartridge");
}

#[test]
fn refusals_leave_an_existing_cartridge_alone() {
    let f = Fixture::new("refusals");
    std::fs::write(f.0.join("out.crt"), "keep").expect("sentinel");
    assert_eq!(f.run(&CODE).status.code(), Some(5), "needs --force");
    let cases: [(&[&str], i32); 8] = [
        (&[], 2),
        (&["--code", "code.bin"], 2),
        (&["--code", "absent.prg"], 3),
        (&["--code", "code.bin", "--load-address", "32768"], 4),
        (&["--code", "code.bin", "--load-address", "49152"], 4),
        (&["--code", "game.prg", "--entry", "32801"], 2),
        (&["--code", "game.prg", "--load-address", "32800"], 2),
        (&["--code", "game.prg", "--basic", "a.bas"], 2),
    ];
    for (args, code) in cases {
        let out = f.run(&[args, &["--force"]].concat());
        assert_eq!(
            out.status.code(),
            Some(code),
            "{args:?}: {}",
            text(&out.stderr)
        );
        assert_eq!(f.read(), b"keep", "{args:?}");
    }
}
