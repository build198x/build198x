//! `build198x amsdos`: the committed example, the reports, and every refusal
//! leaving an existing output untouched.
mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("build198x-amsdos-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("unique fixture directory");
        std::fs::write(path.join("code.bin"), [0xc9]).expect("CODE");
        std::fs::write(path.join("game.bas"), "10 PRINT \"HI\"\n").expect("BASIC");
        std::fs::write(path.join("frame.bas"), "10 FRAME\n").expect("BASIC 1.1");
        std::fs::write(path.join("screen.bin"), [0x5a; 16384]).expect("screen");
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&self.0)
            .arg("amsdos")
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
    "16384",
    "-o",
    "out.dsk",
];
const BASIC: [&str; 4] = ["--basic", "game.bas", "-o", "out.dsk"];

#[test]
fn rebuilds_the_committed_example() {
    let example = common::fixtures().join("amsdos").join("cpc-border");
    let f = Fixture::new("example");
    std::fs::copy(example.join("border.bin"), f.0.join("code.bin")).expect("copy");
    let out = f.run(&CODE);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let disc = f.read("out.dsk");
    let expected = std::fs::read(example.join("border.dsk")).expect("committed example");
    assert_eq!(disc.len(), 194_816);
    assert_eq!(
        disc[..expected.len()],
        expected,
        "the disc master's output changed"
    );
    for track in disc[expected.len()..].chunks(256 + 9 * 512) {
        assert!(
            track[256..].iter().all(|b| *b == 0xe5),
            "nothing else on it"
        );
    }
}

#[test]
fn reports_what_the_player_types() {
    let f = Fixture::new("report");
    let more = ["--name", "GAME", "--format", "json"];
    let out = f.run(&[&BASIC[..], &more].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    for part in [
        "\"machine\":\"amstrad-cpc\"",
        "\"run\":\"RUN\\\"GAME\"",
        "{\"name\":\"GAME.BAS\",\"length\":",
    ] {
        assert!(report.contains(part), "{part} in {report}");
    }

    let screen = ["--screen", "screen.bin", "--screen-mode", "1", "--force"];
    let colours = ["--palette", "0,26,6,24", "--border", "0"];
    let out = f.run(&[&CODE[..], &screen, &colours].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(report.contains("start it with RUN\"DISC"), "{report}");
    assert!(
        report.contains("SCREEN.BIN 16384 bytes, CODE.BIN 1 bytes"),
        "{report}"
    );
}

#[test]
fn a_listing_can_be_plain_text_or_basic_1_1() {
    let f = Fixture::new("basic");
    let holds = |text: &[u8]| f.read("out.dsk").windows(text.len()).any(|w| w == text);
    let out = f.run(&[&BASIC[..], &["--ascii"]].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(holds(b"10 PRINT \"HI\"\r\n\x1a"));
    let frame = ["--basic", "frame.bas", "-o", "out.dsk", "--force"];
    assert!(f.run(&frame).status.success());
    assert!(!holds(&[0x0a, 0, 0xe0, 0]), "a variable in BASIC 1.0");
    let out = f.run(&[&frame[..], &["--dialect", "1.1"]].concat());
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(holds(&[0x0a, 0, 0xe0, 0]), "a keyword in BASIC 1.1");
}

#[test]
fn refusals_leave_an_existing_disc_alone() {
    let f = Fixture::new("refusals");
    std::fs::write(f.0.join("out.dsk"), "keep").expect("sentinel");
    assert_eq!(f.run(&CODE).status.code(), Some(5), "no --force");
    let screen = ["--screen", "screen.bin", "--screen-mode"];
    for (args, code) in [
        (CODE[..4].to_vec(), 2),
        (vec!["-o", "out.dsk"], 2),
        (vec!["--code", "code.bin", "-o", "out.dsk"], 2),
        ([&CODE[..], &BASIC[..2]].concat(), 2),
        ([&BASIC[..], &["--entry", "16384"]].concat(), 2),
        ([&BASIC[..], &["--border", "0"]].concat(), 2),
        ([&BASIC[..], &["--dialect", "2"]].concat(), 2),
        ([&CODE[..], &["--ascii"]].concat(), 2),
        ([&CODE[..], &["--dialect", "1.0"]].concat(), 2),
        ([&CODE[..], &["--screen", "screen.bin"]].concat(), 2),
        ([&CODE[..], &["--palette", "0,4"]].concat(), 2),
        ([&CODE[..], &screen, &["3"]].concat(), 2),
        ([&CODE[..], &screen, &["1", "--name", "CODE"]].concat(), 2),
        ([&CODE[..], &["--entry", "17000"]].concat(), 2),
        ([&CODE[..], &["--name", "game"]].concat(), 2),
        ([&CODE[..], &["--name", "A", "--name", "B"]].concat(), 2),
        ([&CODE[..], &["--what"]].concat(), 2),
        (
            vec![
                "--code",
                "code.bin",
                "--load-address",
                "42752",
                "-o",
                "out.dsk",
            ],
            4,
        ),
        (
            [&CODE[..], &["--screen", "code.bin", "--screen-mode", "1"]].concat(),
            3,
        ),
        (vec!["--basic", "absent.bas", "-o", "out.dsk"], 3),
        (vec!["--basic", "code.bin", "-o", "out.dsk"], 3),
    ] {
        let out = f.run(&[&args[..], &["--force"]].concat());
        let message = text(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{args:?}: {message}");
        assert_eq!(f.read("out.dsk"), b"keep", "{args:?}");
    }
    let out = f.run(&["--basic", "game.bas", "-o", "game.cdt"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
}
