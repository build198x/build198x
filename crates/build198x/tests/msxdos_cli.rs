//! `build198x msxdos`: the committed example, the reports, and every refusal
//! leaving an existing output untouched.
mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("build198x-msxdos-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("unique fixture directory");
        std::fs::write(path.join("code.bin"), [0xc9]).expect("CODE");
        std::fs::write(path.join("game.bas"), "10 PRINT \"HI\"\n").expect("BASIC");
        std::fs::write(path.join("screen.bin"), [0x5a; 12288]).expect("screen");
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&self.0)
            .arg("msxdos")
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
    "36864",
    "-o",
    "out.dsk",
];
const BASIC: [&str; 4] = ["--basic", "game.bas", "-o", "out.dsk"];

#[test]
fn rebuilds_the_committed_example() {
    let example = common::fixtures().join("msxdos").join("msx-border");
    let f = Fixture::new("example");
    std::fs::copy(example.join("border.bin"), f.0.join("code.bin")).expect("copy");
    let out = f.run(&CODE);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let disk = f.read("out.dsk");
    let expected = std::fs::read(example.join("border.dsk")).expect("committed example");
    assert_eq!(disk.len(), 368_640);
    assert_eq!(
        disk[..expected.len()],
        expected,
        "the disk master's output changed"
    );
    assert!(
        disk[expected.len()..].iter().all(|b| *b == 0),
        "nothing else on it"
    );
}

#[test]
fn reports_what_is_on_the_disk() {
    let f = Fixture::new("report");
    let more = ["--ascii", "--sides", "2", "--format", "json"];
    let out = f.run(&[&BASIC[..], &more].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    for part in [
        "\"machine\":\"microsoft-msx1\"",
        "\"bytes\":737280",
        "{\"name\":\"AUTOEXEC.BAS\",\"length\":16}",
    ] {
        assert!(report.contains(part), "{part} in {report}");
    }

    let screen = ["--screen", "screen.bin", "--border", "1", "--force"];
    let out = f.run(&[&CODE[..], &screen].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(
        report.contains("TITLE.SC2 14343 bytes, GAME.BIN 8 bytes"),
        "{report}"
    );
}

#[test]
fn refusals_leave_an_existing_disk_alone() {
    let f = Fixture::new("refusals");
    std::fs::write(f.0.join("out.dsk"), "keep").expect("sentinel");
    assert_eq!(f.run(&CODE).status.code(), Some(5), "no --force");
    let high = "--code code.bin --load-address 56064 -o out.dsk";
    for (args, code) in [
        (CODE[..4].to_vec(), 2),
        (vec!["-o", "out.dsk"], 2),
        (vec!["--code", "code.bin", "-o", "out.dsk"], 2),
        ([&CODE[..], &BASIC[..2]].concat(), 2),
        ([&BASIC[..], &["--entry", "36864"]].concat(), 2),
        ([&BASIC[..], &["--screen", "screen.bin"]].concat(), 2),
        ([&CODE[..], &["--ascii"]].concat(), 2),
        ([&CODE[..], &["--sides", "3"]].concat(), 2),
        ([&CODE[..], &["--border", "1"]].concat(), 2),
        (
            [&CODE[..], &["--screen", "screen.bin", "--border", "16"]].concat(),
            2,
        ),
        ([&CODE[..], &["--entry", "37000"]].concat(), 2),
        ([&CODE[..], &["--entry", "1", "--entry", "2"]].concat(), 2),
        ([&CODE[..], &["--what"]].concat(), 2),
        (high.split(' ').collect(), 4),
        ([&CODE[..], &["--screen", "code.bin"]].concat(), 3),
        (vec!["--basic", "absent.bas", "-o", "out.dsk"], 3),
        (vec!["--basic", "code.bin", "-o", "out.dsk"], 3),
    ] {
        let out = f.run(&[&args[..], &["--force"]].concat());
        let message = text(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{args:?}: {message}");
        assert_eq!(f.read("out.dsk"), b"keep", "{args:?}");
    }
    let out = f.run(&["--basic", "game.bas", "-o", "game.cas"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
}
