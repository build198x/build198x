//! `build198x d64`: the committed example, the reports, and every refusal
//! leaving an existing output untouched.
mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("build198x-d64-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("unique fixture directory");
        std::fs::write(path.join("code.bin"), [0x60]).expect("CODE");
        std::fs::write(path.join("game.prg"), [0x00, 0xc0, 0x60]).expect("PRG");
        std::fs::write(path.join("game.bas"), "10 PRINT \"HI\"\n").expect("BASIC");
        let mut koala = [0; 10_003];
        koala[1] = 0x60;
        std::fs::write(path.join("screen.koa"), koala).expect("screen");
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&self.0)
            .arg("d64")
            .args(args)
            .output()
            .expect("run CLI")
    }
    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.0.join(name)).expect("file")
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

const CODE: [&str; 6] = [
    "--code",
    "code.bin",
    "--load-address",
    "49152",
    "-o",
    "out.d64",
];
const PRG: [&str; 4] = ["--code", "game.prg", "-o", "out.d64"];
const BASIC: [&str; 4] = ["--basic", "game.bas", "-o", "out.d64"];

#[test]
fn rebuilds_the_committed_example() {
    let example = common::fixtures().join("d64").join("c64-border");
    let f = Fixture::new("example");
    std::fs::copy(example.join("border.bin"), f.0.join("code.bin")).expect("copy");
    let out = f.run(&[&CODE[..], &["--name", "BORDER"]].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    let expected = std::fs::read(example.join("border.d64")).expect("committed example");
    assert_eq!(expected.len(), 174_848);
    assert!(
        f.read("out.d64") == expected,
        "the disk master's output changed"
    );
}

#[test]
fn a_prg_says_where_it_loads() {
    let f = Fixture::new("prg");
    assert!(f.run(&CODE).status.success());
    let raw = f.read("out.d64");
    let out = f.run(&[&PRG[..], &["--force"]].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(f.read("out.d64") == raw, "the same program, the same disk");
}

#[test]
fn reports_what_went_onto_the_disk() {
    let f = Fixture::new("report");
    let out = f.run(&[&BASIC[..], &["--name", "MY GAME", "--format", "json"]].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    for part in [
        "\"machine\":\"commodore-c64\"",
        "\"run\":[\"LOAD\\\"*\\\",8\",\"RUN\"]",
        "{\"name\":\"MY GAME\",\"length\":",
    ] {
        assert!(report.contains(part), "{part} in {report}");
    }
    let screen = ["--screen", "screen.koa", "--border", "6", "--force"];
    let out = f.run(&[&BASIC[..], &screen].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(
        report.contains("start it with LOAD\"*\",8 and RUN"),
        "{report}"
    );
    assert!(report.contains("CODE "), "the loader's program: {report}");
}

#[test]
fn refusals_leave_an_existing_disk_alone() {
    let f = Fixture::new("refusals");
    std::fs::write(f.0.join("out.d64"), "keep").expect("sentinel");
    assert_eq!(f.run(&CODE).status.code(), Some(5), "needs --force");
    let cases: [(&[&str], i32); 14] = [
        (&[&CODE[..], &["--entry", "49153"]].concat(), 2),
        (&[&CODE[..], &["--name", "game"]].concat(), 2),
        (&[&CODE[..], &["--border", "1"]].concat(), 2),
        (&[&CODE[..], &["--screen", "code.bin"]].concat(), 3),
        (&[&CODE[..], &["--screen", "absent.koa"]].concat(), 3),
        (
            &[&CODE[..], &["--screen", "screen.koa", "--border", "16"]].concat(),
            2,
        ),
        (&[&PRG[..], &["--load-address", "49152"]].concat(), 2),
        (&[&BASIC[..], &["--entry", "2049"]].concat(), 2),
        (&[&BASIC[..], &["--code", "code.bin"]].concat(), 2),
        (&["--code", "code.bin", "-o", "out.d64"], 2),
        (
            &[
                "--code",
                "code.bin",
                "--load-address",
                "2048",
                "-o",
                "out.d64",
            ],
            4,
        ),
        (
            &[
                "--code",
                "code.bin",
                "--load-address",
                "40960",
                "-o",
                "out.d64",
            ],
            2,
        ),
        (&["--code", "absent.prg", "-o", "out.d64"], 3),
        (&["--basic", "game.bas", "-o", "out.dsk"], 2),
    ];
    for (args, code) in cases {
        let out = f.run(&[args, &["--force"]].concat());
        assert_eq!(
            out.status.code(),
            Some(code),
            "{args:?}: {}",
            text(&out.stderr)
        );
        assert_eq!(f.read("out.d64"), b"keep", "{args:?}");
    }
}

#[test]
fn a_vic_20_disk_is_made_for_the_ram_it_is_told() {
    let f = Fixture::new("vic-20");
    let vic = ["--machine", "commodore-vic-20", "--force"];
    for (ram, start) in [("none", 0x1001_u16), ("3k", 0x0401), ("8k", 0x1201)] {
        let out = f.run(&[&BASIC[..], &vic, &["--ram", ram, "--format", "json"]].concat());
        assert!(out.status.success(), "{}", text(&out.stderr));
        let report = text(&out.stdout);
        assert!(
            report.contains("\"machine\":\"commodore-vic-20\""),
            "{report}"
        );
        let [low, high] = start.to_le_bytes();
        let stored = [low, high, low + 11, high, 10, 0, 0x99];
        let disk = f.read("out.d64");
        assert!(disk.windows(7).any(|w| w == stored), "{ram}");
    }
    let disk = f.read("out.d64");
    for args in [
        &["--screen", "screen.koa"][..],
        &["--ram", "4k"],
        &["--machine", "commodore-c64", "--ram", "8k"],
        &["--machine", "commodore-pet"],
    ] {
        let base = if args[0] == "--machine" {
            &vic[2..]
        } else {
            &vic[..]
        };
        let out = f.run(&[&BASIC[..], base, args].concat());
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(f.read("out.d64") == disk, "{args:?}");
    }
}
