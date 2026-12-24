//! Native output, metadata, repeatability and failure preservation at the CLI.
mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("build198x-plus3-{tag}-{}", std::process::id()));
        std::fs::create_dir(&path).expect("unique fixture directory");
        std::fs::write(
            path.join("loader.bas"),
            "  10 CLEAR 32767\n  20 LOAD \"DIAG.BIN\"CODE\n  30 RANDOMIZE USR 32768\n",
        )
        .expect("loader");
        std::fs::write(path.join("code.bin"), [0xc9]).expect("CODE");
        Self(path)
    }
    fn run(&self, extra: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&self.0)
            .args([
                "plus3",
                "--basic",
                "loader.bas",
                "--code",
                "code.bin",
                "--load-address",
                "32768",
                "-o",
                "out.dsk",
            ])
            .args(extra)
            .output()
            .expect("run CLI")
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn disk_build_and_failures_preserve_inputs_and_outputs() {
    let fixture = Fixture::new("authored");
    let result = fixture.run(&["--format", "json"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report = String::from_utf8(result.stdout).expect("UTF-8");
    assert!(report.contains("\"autorun\":10"));
    let original = std::fs::read(fixture.0.join("out.dsk")).expect("DSK");
    let parsed = format198x_amstrad_cpc_dsk::parse(&original).expect("DSK parse");
    // Resolve the directory allocation pointer, rather than assuming the writer's
    // placement for CODE. Then check its +3DOS header and the authored payload.
    let directory = &parsed.sector(1, 0, 1).expect("directory").data;
    let entry = &directory[32..64];
    assert_eq!(&entry[1..12], b"DIAG    BIN");
    let physical_sector = 9 + usize::from(entry[16]) * 2;
    let file = &parsed
        .sector(
            (physical_sector / 9) as u8,
            0,
            (physical_sector % 9 + 1) as u8,
        )
        .expect("allocated sector")
        .data;
    assert_eq!(&file[..9], b"PLUS3DOS\x1a");
    assert_eq!(&file[15..20], &[3, 1, 0, 0, 128]);
    assert_eq!(file[128], 0xc9);
    assert!(!fixture.run(&[]).status.success());
    assert!(fixture.run(&["--force"]).status.success());
    assert_eq!(
        original,
        std::fs::read(fixture.0.join("out.dsk")).expect("repeat")
    );
    std::fs::write(fixture.0.join("code.bin"), []).expect("empty CODE");
    assert!(!fixture.run(&["--force"]).status.success());
    assert_eq!(
        original,
        std::fs::read(fixture.0.join("out.dsk")).expect("preserved")
    );
    std::fs::remove_file(fixture.0.join("code.bin")).expect("remove prerequisite");
    assert_eq!(fixture.run(&["--force"]).status.code(), Some(3));
    assert_eq!(
        original,
        std::fs::read(fixture.0.join("out.dsk")).expect("preserved")
    );
}

/// Runs `plus3` without the authored loader that [`Fixture::run`] always gives.
fn run_generated(fixture: &Fixture, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_build198x"))
        .current_dir(&fixture.0)
        .args(["plus3", "--code", "code.bin", "--load-address", "32768"])
        .args(["-o", "border.dsk", "--force"])
        .args(extra)
        .output()
        .expect("run CLI")
}

#[test]
fn the_generated_loader_rebuilds_the_committed_example() {
    let example = common::fixtures().join("plus3").join("border");
    let fixture = Fixture::new("example");
    std::fs::copy(example.join("border.bin"), fixture.0.join("code.bin")).expect("copy");
    let out = run_generated(&fixture, &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let built = std::fs::read(fixture.0.join("border.dsk")).expect("disk");
    let expected = std::fs::read(example.join("border.dsk")).expect("committed example");
    assert!(built == expected, "the +3 disk master's output changed");
}

#[test]
fn a_loading_screen_goes_between_the_loader_and_the_program() {
    let fixture = Fixture::new("screen");
    std::fs::write(fixture.0.join("title.scr"), [0x55; 6912]).expect("screen");
    let args = ["--screen", "title.scr", "--name", "my game"];
    let out = run_generated(&fixture, &[&args[..], &["--format", "json"]].concat());
    let report = String::from_utf8(out.stdout).expect("UTF-8");
    for field in [
        "\"code_file\":\"MYGAME.BIN\"",
        "\"screen_file\":\"SCREEN.SCR\"",
        "\"entry\":32768",
    ] {
        assert!(report.contains(field), "{field} missing from {report}");
    }
    let disk = std::fs::read(fixture.0.join("border.dsk")).expect("disk");
    let parsed = format198x_amstrad_cpc_dsk::parse(&disk).expect("DSK parse");
    let directory = &parsed.sector(1, 0, 1).expect("directory").data;
    let names: Vec<&[u8]> = (0..3)
        .map(|n| &directory[n * 32 + 1..n * 32 + 12])
        .collect();
    assert_eq!(names, [b"DISK       ", b"SCREEN  SCR", b"MYGAME  BIN"]);
}

#[test]
fn loader_options_are_refused_when_wrong_or_with_an_authored_loader() {
    let fixture = Fixture::new("refusals");
    std::fs::write(fixture.0.join("border.dsk"), "keep").expect("sentinel");
    std::fs::write(fixture.0.join("short.scr"), [0; 100]).expect("screen");
    let cases: [(&[&str], i32); 6] = [
        (&["--basic", "loader.bas", "--entry", "32768"], 2),
        (&["--basic", "loader.bas", "--name", "game"], 2),
        (&["--border", "8"], 2),
        (&["--entry", "32769"], 2),
        (&["--screen", "short.scr"], 3),
        (&["--screen", "absent.scr"], 3),
    ];
    for (args, code) in cases {
        let out = run_generated(&fixture, args);
        let error = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(code), "{args:?}: {error}");
        let kept = std::fs::read(fixture.0.join("border.dsk")).expect("sentinel");
        assert_eq!(kept, b"keep", "{args:?}");
    }
}

#[test]
fn a_disk_fills_the_banks_it_is_given_and_never_overwrites_their_files() {
    let fixture = Fixture::new("banks");
    std::fs::write(fixture.0.join("music.dsk"), [1, 2, 3]).expect("music");
    let run = |output: &str, extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&fixture.0)
            .args(["plus3", "--code", "code.bin", "--load-address", "32768"])
            .args(["-o", output])
            .args(extra)
            .output()
            .expect("run CLI")
    };
    let ok = run("out.dsk", &["--bank", "3=music.dsk@50000"]);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let report = String::from_utf8(ok.stdout).expect("UTF-8");
    assert!(report.contains("; bank 3: 3 bytes at 50000"), "{report}");
    let both = run(
        "both.dsk",
        &["--bank", "0=music.dsk", "--bank", "7=code.bin"],
    );
    assert!(
        both.status.success(),
        "{}",
        String::from_utf8_lossy(&both.stderr)
    );
    let alias = run("music.dsk", &["--bank", "3=music.dsk", "--force"]);
    assert!(!alias.status.success());
    let kept = std::fs::read(fixture.0.join("music.dsk")).expect("music");
    assert_eq!(kept, [1, 2, 3]);
    let authored = fixture.run(&["--bank", "3=music.dsk"]);
    assert_eq!(authored.status.code(), Some(2));
}
