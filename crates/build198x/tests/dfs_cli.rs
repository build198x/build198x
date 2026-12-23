//! `build198x dfs`: the committed example, the reports, and every refusal
//! leaving an existing output untouched.
mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("build198x-dfs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("unique fixture directory");
        std::fs::write(path.join("code.bin"), [0x60]).expect("CODE");
        std::fs::write(path.join("game.bas"), "   10 PRINT \"HI\"\n").expect("BASIC");
        std::fs::write(path.join("screen.bin"), [0x5a; 10240]).expect("screen");
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&self.0)
            .arg("dfs")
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
    "6400",
    "-o",
    "out.ssd",
];

#[test]
fn rebuilds_the_committed_example() {
    let example = common::fixtures().join("dfs").join("bbc-hello");
    let f = Fixture::new("example");
    std::fs::copy(example.join("hello.bin"), f.0.join("code.bin")).expect("copy");
    let out = f.run(&[&CODE[..], &["--name", "HELLO"]].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    let disc = f.read("out.ssd");
    let expected = std::fs::read(example.join("hello.ssd")).expect("committed example");
    assert_eq!(disc.len(), 204_800);
    assert_eq!(
        disc[..expected.len()],
        expected,
        "the disc master's output changed"
    );
    assert!(disc[expected.len()..].iter().all(|b| *b == 0));
}

#[test]
fn reports_what_boot_does() {
    let f = Fixture::new("report");
    let out = f.run(&[
        "--basic",
        "game.bas",
        "--tracks",
        "40",
        "--title",
        "MY GAME",
        "--format",
        "json",
        "-o",
        "my.game.ssd",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(f.read("my.game.ssd").len(), 102_400);
    let report = text(&out.stdout);
    for part in [
        "\"title\":\"MY GAME\"",
        "\"boot\":\"CHAIN\\\"my_game\\\"\"",
        "{\"name\":\"my_game\",\"length\":",
    ] {
        assert!(report.contains(part), "{part} in {report}");
    }

    let screen = ["--screen", "screen.bin", "--screen-mode", "5"];
    let out = f.run(&[&CODE[..], &screen, &["--palette", "0,4,6,7"]].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(
        report.contains("SCREEN 10240 bytes, CODE 1 bytes"),
        "{report}"
    );
}

#[test]
fn refusals_leave_an_existing_disc_alone() {
    let f = Fixture::new("refusals");
    std::fs::write(f.0.join("out.ssd"), "keep").expect("sentinel");
    assert_eq!(f.run(&CODE).status.code(), Some(5), "no --force");
    let basic = ["--basic", "game.bas", "-o", "out.ssd"];
    let screen = ["--screen", "screen.bin", "--screen-mode"];
    for (args, code) in [
        (CODE[..4].to_vec(), 2),
        (vec!["-o", "out.ssd"], 2),
        (vec!["--code", "code.bin", "-o", "out.ssd"], 2),
        ([&CODE[..], &basic[..2]].concat(), 2),
        ([&basic[..], &["--entry", "6400"]].concat(), 2),
        ([&basic[..], &screen, &["5"]].concat(), 2),
        ([&CODE[..], &["--screen", "screen.bin"]].concat(), 2),
        ([&CODE[..], &["--palette", "0,4"]].concat(), 2),
        ([&CODE[..], &screen, &["2"]].concat(), 3),
        ([&CODE[..], &["--entry", "7000"]].concat(), 2),
        ([&CODE[..], &["--name", "EIGHTCHR"]].concat(), 2),
        ([&CODE[..], &["--title", "THIRTEEN CHAR"]].concat(), 2),
        ([&CODE[..], &["--tracks", "35"]].concat(), 2),
        ([&CODE[..], &["--name", "A", "--name", "B"]].concat(), 2),
        ([&CODE[..], &["--what"]].concat(), 2),
        (vec!["--basic", "absent.bas", "-o", "out.ssd"], 3),
        (vec!["--basic", "screen.bin", "-o", "out.ssd"], 3),
    ] {
        let out = f.run(&[&args[..], &["--force"]].concat());
        let message = text(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{args:?}: {message}");
        assert_eq!(f.read("out.ssd"), b"keep", "{args:?}");
    }
    let out = f.run(&["--basic", "game.bas", "-o", "game.dsk"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
}
