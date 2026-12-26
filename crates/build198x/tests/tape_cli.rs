//! `build198x tape`: the committed example, the report, and every refusal
//! leaving inputs and any existing output untouched.
mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("build198x-tape-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("unique fixture directory");
        std::fs::write(path.join("code.bin"), [0x3e, 0x02, 0xd3, 0xfe, 0x18, 0xfe]).expect("CODE");
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&self.0)
            .arg("tape")
            .args(args)
            .output()
            .expect("run CLI")
    }
    /// The standard invocation plus `extra`.
    fn master(&self, extra: &[&str]) -> Output {
        let mut args = vec![
            "--machine",
            "sinclair-zx-spectrum",
            "--code",
            "code.bin",
            "--load-address",
            "32768",
            "-o",
            "out.tap",
        ];
        args.extend_from_slice(extra);
        self.run(&args)
    }
    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.0.join(name)).expect("file")
    }
    fn exists(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn rebuilds_the_committed_test_card_example() {
    let example = common::fixtures().join("tape").join("test-card");
    let f = Fixture::new("example");
    std::fs::copy(example.join("border.bin"), f.0.join("border.bin")).expect("copy");
    let out = f.run(&[
        "--machine",
        "sinclair-zx-spectrum",
        "--code",
        "border.bin",
        "--load-address",
        "32768",
        "-o",
        "border.tap",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        f.read("border.tap"),
        std::fs::read(example.join("border.tap")).expect("committed tape"),
        "the tape master's output changed; regenerate the example only if that was intended"
    );
}

#[test]
fn reports_what_went_onto_the_tape() {
    let f = Fixture::new("report");
    let out = f.master(&["--entry", "32770", "--format", "json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let report = String::from_utf8(out.stdout).expect("UTF-8");
    for field in [
        "\"machine\":\"sinclair-zx-spectrum\"",
        "\"model\":\"48k\"",
        "\"loader\":\"generated\"",
        "\"clear\":32767",
        "\"screen\":\"test-card\"",
        "\"code_length\":6",
        "\"entry\":32770",
    ] {
        assert!(report.contains(field), "{field} missing from {report}");
    }
}

#[test]
fn an_authored_loader_and_a_supplied_screen_are_used() {
    let f = Fixture::new("authored");
    std::fs::write(
        f.0.join("loader.bas"),
        "  10 CLEAR 32767\n  20 LOAD \"\"SCREEN$ \n  30 LOAD \"\"CODE \n  40 RANDOMIZE USR 32768\n",
    )
    .expect("loader");
    std::fs::write(f.0.join("title.scr"), [0x55u8; 6912]).expect("screen");
    let out = f.master(&["--basic", "loader.bas", "--screen", "title.scr"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let tape = f.read("out.tap");
    assert!(
        tape.windows(6912).any(|w| w.iter().all(|&b| b == 0x55)),
        "the supplied screen is on the tape"
    );
}

#[test]
fn usage_errors_exit_2_and_write_nothing() {
    let f = Fixture::new("usage");
    let no_machine = f.run(&[
        "--code",
        "code.bin",
        "--load-address",
        "32768",
        "-o",
        "out.tap",
    ]);
    assert_eq!(no_machine.status.code(), Some(2));
    assert!(stderr(&no_machine).contains("--machine"));

    let unknown = f.run(&[
        "--machine",
        "nintendo-nes",
        "--code",
        "code.bin",
        "--load-address",
        "32768",
        "-o",
        "out.tap",
    ]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(stderr(&unknown).contains("no tape master for `nintendo-nes`"));

    std::fs::write(f.0.join("loader.bas"), "  10 STOP\n").expect("loader");
    for extra in [
        vec!["--basic", "loader.bas", "--entry", "32768"],
        vec!["--basic", "loader.bas", "--border", "1"],
        vec!["--border", "8"],
        vec!["--model", "64k"],
        vec!["--load-address", "1"],
    ] {
        assert_eq!(f.master(&extra).status.code(), Some(2), "{extra:?}");
    }
    let wrong_extension = f.run(&[
        "--machine",
        "sinclair-zx-spectrum",
        "--code",
        "code.bin",
        "--load-address",
        "32768",
        "-o",
        "out.bin",
    ]);
    assert_eq!(wrong_extension.status.code(), Some(2));
    assert!(!f.exists("out.tap") && !f.exists("out.bin"));
}

#[test]
fn refusals_keep_inputs_and_any_existing_output() {
    let f = Fixture::new("refuse");
    assert!(f.master(&[]).status.success());
    let original = f.read("out.tap");

    let again = f.master(&[]);
    assert_eq!(
        again.status.code(),
        Some(5),
        "an existing output needs --force"
    );
    assert!(f.master(&["--force"]).status.success());
    assert_eq!(
        f.read("out.tap"),
        original,
        "the same inputs give the same tape"
    );

    // Refusals leave the existing tape alone: an entry outside the CODE is
    // an argument error (2), CODE past the 16K's RAM can't be built (4).
    for (extra, code) in [
        (vec!["--force", "--entry", "40000"], 2),
        (vec!["--force", "--model", "16k"], 4),
    ] {
        let out = f.master(&extra);
        assert_eq!(out.status.code(), Some(code), "{extra:?}: {}", stderr(&out));
        assert_eq!(f.read("out.tap"), original, "{extra:?}");
    }
    // A SCREEN$ of the wrong length is an input in the wrong format (3).
    std::fs::write(f.0.join("short.scr"), [0u8; 100]).expect("screen");
    assert_eq!(
        f.master(&["--force", "--screen", "short.scr"])
            .status
            .code(),
        Some(3)
    );

    // An unreadable input is exit 3.
    assert_eq!(
        f.master(&["--force", "--screen", "absent.scr"])
            .status
            .code(),
        Some(3)
    );

    // The output may not be one of the inputs.
    let alias = f.run(&[
        "--machine",
        "sinclair-zx-spectrum",
        "--code",
        "out.tap",
        "--load-address",
        "32768",
        "-o",
        "out.tap",
        "--force",
    ]);
    assert_eq!(alias.status.code(), Some(5));
    assert_eq!(f.read("out.tap"), original);
    assert_eq!(f.read("code.bin"), [0x3e, 0x02, 0xd3, 0xfe, 0x18, 0xfe]);
}

/// The CPC invocation, writing `out.cdt`, plus `extra`.
fn cpc(f: &Fixture, extra: &[&str]) -> Output {
    let mut args = vec!["--machine", "amstrad-cpc", "--code", "code.bin"];
    args.extend_from_slice(&["--load-address", "16384", "-o", "out.cdt"]);
    args.extend_from_slice(extra);
    f.run(&args)
}

#[test]
fn rebuilds_the_committed_cpc_example() {
    let example = common::fixtures().join("tape").join("cpc-border");
    let f = Fixture::new("cpc-example");
    std::fs::copy(example.join("border.bin"), f.0.join("code.bin")).expect("copy");
    let out = cpc(&f, &["--name", "border"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        f.read("out.cdt"),
        std::fs::read(example.join("border.cdt")).expect("committed tape"),
        "the tape master's output changed; regenerate the example only if that was intended"
    );
}

#[test]
fn a_cpc_tape_reports_what_went_onto_it() {
    let f = Fixture::new("cpc-report");
    let out = cpc(&f, &["--entry", "16386", "--format", "json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let report = String::from_utf8(out.stdout).expect("UTF-8");
    for field in [
        "\"machine\":\"amstrad-cpc\"",
        "\"format\":\"amstrad-cpc-cdt\"",
        "\"name\":\"OUT\"",
        "\"baud\":1000",
        "\"blocks\":1",
        "\"code_length\":6",
        "\"entry\":16386",
    ] {
        assert!(report.contains(field), "{field} missing from {report}");
    }
    let tape = f.read("out.cdt");
    assert!(tape.starts_with(b"ZXTape!\x1a"));
    assert!(cpc(&f, &["--entry", "16386", "--force"]).status.success());
    assert_eq!(f.read("out.cdt"), tape, "the same inputs, the same tape");
}

#[test]
fn a_cpc_loading_screen_goes_between_a_loader_and_the_program() {
    let f = Fixture::new("cpc-screen");
    std::fs::write(f.0.join("title.bin"), vec![0x5a; 16384]).expect("write screen");
    let screen = ["--screen", "title.bin", "--screen-mode", "1"];
    let more = [
        "--palette",
        "0,26,6,24",
        "--border",
        "0",
        "--format",
        "json",
    ];
    let out = cpc(&f, &[&screen[..], &more[..4]].concat());
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(String::from_utf8_lossy(&out.stdout).contains("MODE 1 loading screen, CODE 6 bytes"));
    let out = cpc(&f, &[&["--force"], &screen[..], &more[..]].concat());
    let report = String::from_utf8(out.stdout).expect("UTF-8");
    assert!(report.contains("\"screen_mode\":1"), "{report}");
    let tape = f.read("out.cdt");
    let find = |name: &[u8]| tape.windows(name.len()).position(|w| w == name);
    let (loader, picture, code) = (
        find(b"\x2cOUT\0"),
        find(b"\x2cSCREEN\0"),
        find(b"\x2cCODE\0"),
    );
    assert!(loader.is_some() && loader < picture && picture < code);

    for (extra, status) in [
        (&["--screen", "title.bin"][..], 2),
        (&["--screen", "title.bin", "--screen-mode", "3"], 2),
        (&["--screen-mode", "1"], 2),
        (&["--border", "0"], 2),
        (
            &[
                "--screen",
                "title.bin",
                "--screen-mode",
                "1",
                "--palette",
                "1,2",
            ],
            2,
        ),
        (
            &[
                "--screen",
                "title.bin",
                "--screen-mode",
                "2",
                "--border",
                "27",
            ],
            2,
        ),
        (&["--screen", "code.bin", "--screen-mode", "1"], 3),
        (&["--screen", "absent.bin", "--screen-mode", "1"], 3),
    ] {
        let out = cpc(&f, &[&["--force"], extra].concat());
        assert_eq!(
            out.status.code(),
            Some(status),
            "{extra:?}: {}",
            stderr(&out)
        );
    }
    assert_eq!(f.read("out.cdt"), tape);
}

#[test]
fn cpc_refusals_leave_an_existing_tape_alone() {
    let f = Fixture::new("cpc-refuse");
    assert!(cpc(&f, &[]).status.success());
    let original = f.read("out.cdt");
    assert_eq!(cpc(&f, &[]).status.code(), Some(5), "needs --force");
    for (extra, code) in [
        (vec!["--entry", "40000"], 2),
        (vec!["--name", "longer than sixteen"], 2),
        (vec!["--speed", "3000"], 2),
        (vec!["--border", "1"], 2),
        (vec!["--screen", "code.bin"], 2),
    ] {
        let out = cpc(&f, &[&["--force"], extra.as_slice()].concat());
        assert_eq!(out.status.code(), Some(code), "{extra:?}: {}", stderr(&out));
    }
    for (code, load, output, status) in [
        ("code.bin", "45307", "out.cdt", 4),
        ("code.bin", "63", "out.cdt", 4),
        ("absent.bin", "16384", "out.cdt", 3),
        ("out.cdt", "16384", "out.cdt", 5),
        ("code.bin", "16384", "out.tap", 2),
    ] {
        let out = f.run(&[
            "--machine",
            "amstrad-cpc",
            "--code",
            code,
            "--load-address",
            load,
            "-o",
            output,
            "--force",
        ]);
        assert_eq!(out.status.code(), Some(status), "{code} at {load}");
    }
    assert_eq!(f.read("out.cdt"), original);
    assert_eq!(
        f.master(&["--speed", "2000"]).status.code(),
        Some(2),
        "--speed is the CPC's"
    );
}

fn bbc(f: &Fixture, extra: &[&str]) -> Output {
    let mut args = vec!["--machine", "acorn-bbc-micro", "--code", "code.bin"];
    args.extend_from_slice(&["--load-address", "6400", "-o", "out.uef"]);
    args.extend_from_slice(extra);
    f.run(&args)
}

#[test]
fn rebuilds_the_committed_bbc_example_with_the_block_the_rom_saves() {
    let example = common::fixtures().join("tape").join("bbc-hello");
    let read = |name: &str| std::fs::read(example.join(name)).expect("committed example");
    let f = Fixture::new("bbc-example");
    std::fs::copy(example.join("hello.bin"), f.0.join("code.bin")).expect("copy");
    let out = bbc(&f, &["--name", "HELLO"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let tape = f.read("out.uef");
    assert_eq!(
        tape,
        read("hello.uef"),
        "the tape master's output changed; regenerate the example only if that was intended"
    );
    let block = read("rom-block.bin");
    assert!(tape.windows(block.len()).any(|w| w == block));
}

#[test]
fn a_bbc_tape_reports_what_went_onto_it() {
    let f = Fixture::new("bbc-report");
    let out = bbc(&f, &["--entry", "6402", "--format", "json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let report = String::from_utf8(out.stdout).expect("UTF-8");
    for field in [
        "\"machine\":\"acorn-bbc-micro\"",
        "\"format\":\"acorn-uef\"",
        "\"name\":\"out\"",
        "\"blocks\":1",
        "\"code_length\":6",
        "\"load_address\":6400",
        "\"entry\":6402",
    ] {
        assert!(report.contains(field), "{field} missing from {report}");
    }
}

#[test]
fn a_bbc_loading_screen_goes_between_a_loader_and_the_program() {
    let f = Fixture::new("bbc-screen");
    std::fs::write(f.0.join("screen.bin"), [0x5a; 10240]).expect("screen");
    let screen = ["--screen", "screen.bin", "--screen-mode", "5"];
    let out = bbc(
        &f,
        &[&screen[..], &["--palette", "0,4,6,7", "--format", "json"]].concat(),
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let report = String::from_utf8(out.stdout).expect("UTF-8");
    assert!(report.contains("\"screen_mode\":5"), "{report}");
    let tape = f.read("out.uef");
    let at = |name: &[u8]| tape.windows(name.len()).position(|w| w == name);
    let order = [at(b"*out\0"), at(b"*SCREEN\0"), at(b"*CODE\0")];
    assert!(order.iter().all(Option::is_some) && order.is_sorted());

    for (extra, code) in [
        (vec!["--screen", "screen.bin"], 2),
        (vec!["--screen-mode", "5"], 2),
        (vec!["--palette", "0,4"], 2),
        (vec!["--screen", "screen.bin", "--screen-mode", "8"], 2),
        (vec!["--screen", "screen.bin", "--screen-mode", "2"], 3),
        (vec!["--screen", "absent.bin", "--screen-mode", "5"], 3),
        ([&screen[..], &["--palette", "0,4"]].concat(), 2),
        ([&screen[..], &["--palette", "red"]].concat(), 2),
    ] {
        let out = bbc(&f, &[&["--force"], extra.as_slice()].concat());
        assert_eq!(out.status.code(), Some(code), "{extra:?}: {}", stderr(&out));
    }
    assert_eq!(f.read("out.uef"), tape);
    let out = cpc(&f, &["--screen-mode", "1"]);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
}

#[test]
fn bbc_refusals_leave_an_existing_tape_alone() {
    let f = Fixture::new("bbc-refuse");
    assert!(bbc(&f, &[]).status.success());
    let original = f.read("out.uef");
    assert_eq!(bbc(&f, &[]).status.code(), Some(5), "needs --force");
    for (extra, code) in [
        (vec!["--entry", "6406"], 2),
        (vec!["--name", "MY GAME"], 2),
        (vec!["--speed", "1000"], 2),
        (vec!["--screen", "code.bin"], 2),
    ] {
        let out = bbc(&f, &[&["--force"], extra.as_slice()].concat());
        assert_eq!(out.status.code(), Some(code), "{extra:?}: {}", stderr(&out));
    }
    for (code, load, output, status) in [
        ("code.bin", "3583", "out.uef", 4),
        ("code.bin", "31739", "out.uef", 4),
        ("absent.bin", "6400", "out.uef", 3),
        ("out.uef", "6400", "out.uef", 5),
        ("code.bin", "6400", "out.tap", 2),
    ] {
        let out = f.run(&[
            "--machine",
            "acorn-bbc-micro",
            "--code",
            code,
            "--load-address",
            load,
            "-o",
            output,
            "--force",
        ]);
        assert_eq!(out.status.code(), Some(status), "{code} at {load}");
    }
    assert_eq!(f.read("out.uef"), original);
}

fn c64(f: &Fixture, extra: &[&str]) -> Output {
    f.run(&[&["--machine", "commodore-c64", "-o", "out.tap"], extra].concat())
}

#[test]
fn a_c64_tape_takes_a_prg_or_a_raw_file() {
    let f = Fixture::new("c64");
    std::fs::write(f.0.join("game.prg"), [0x00, 0xc0, 0x60]).expect("write PRG");
    std::fs::write(f.0.join("game.bin"), [0x60]).expect("write CODE");
    let out = c64(&f, &["--code", "game.prg"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        text.contains("start it with SHIFT and RUN/STOP; \"OUT\" "),
        "{text}"
    );
    assert!(text.contains("\"CODE\" 1 bytes at 49152"), "{text}");
    let tape = f.read("out.tap");
    assert!(tape.starts_with(b"C64-TAPE-RAW\x01\0\0\0"));
    let raw = ["--code", "game.bin", "--load-address", "49152", "--force"];
    let out = c64(&f, &[&raw[..], &["--format", "json"]].concat());
    assert!(out.status.success(), "{}", stderr(&out));
    let report = String::from_utf8_lossy(&out.stdout).into_owned();
    for field in [
        "\"machine\":\"commodore-c64\"",
        "\"format\":\"commodore-c64-tap\"",
        "{\"name\":\"CODE\",\"load_address\":49152,\"length\":1}",
    ] {
        assert!(report.contains(field), "{field} missing from {report}");
    }
    assert!(f.read("out.tap") == tape, "the same program, the same tape");
}

#[test]
fn a_refused_c64_tape_leaves_the_old_one_alone() {
    let f = Fixture::new("c64-refused");
    std::fs::write(f.0.join("game.prg"), [0x00, 0xc0, 0x60]).expect("write PRG");
    std::fs::write(f.0.join("game.bin"), [0x60]).expect("write CODE");
    std::fs::write(f.0.join("out.tap"), "keep").expect("write sentinel");
    let prg = ["--code", "game.prg"];
    assert_eq!(c64(&f, &prg).status.code(), Some(5), "needs --force");
    for (args, status, says) in [
        (
            &["--code", "game.prg", "--screen", "a.koa"][..],
            2,
            "blanks the picture",
        ),
        (
            &["--code", "game.prg", "--basic", "a.bas"],
            2,
            "build198x basic",
        ),
        (
            &["--code", "game.prg", "--speed", "2000"],
            2,
            "not for the C64",
        ),
        (
            &["--code", "game.prg", "--load-address", "49152"],
            2,
            "its own load address",
        ),
        (
            &["--code", "game.prg", "--name", "game"],
            2,
            "capital letters",
        ),
        (&["--code", "game.bin"], 2, "needs --load-address"),
        (
            &["--code", "game.bin", "--load-address", "40960"],
            4,
            "BASIC ROM",
        ),
        (&["--code", "absent.prg"], 3, "cannot read"),
        (&[], 2, "are required"),
    ] {
        let out = c64(&f, &[args, &["--force"]].concat());
        assert_eq!(
            out.status.code(),
            Some(status),
            "{args:?}: {}",
            stderr(&out)
        );
        assert!(stderr(&out).contains(says), "{args:?}: {}", stderr(&out));
        assert_eq!(f.read("out.tap"), b"keep", "{args:?}");
    }
}

#[test]
fn a_128k_tape_fills_the_banks_it_is_given() {
    let f = Fixture::new("banks");
    std::fs::write(f.0.join("music.bin"), [1, 2, 3]).expect("music");
    let ok = f.master(&[
        "--model",
        "128k",
        "--bank",
        "1=music.bin",
        "--bank",
        "7=music.bin@60000",
        "--format",
        "json",
    ]);
    assert!(ok.status.success(), "{}", stderr(&ok));
    let report = String::from_utf8(ok.stdout).expect("UTF-8");
    assert!(report.contains("\"model\":\"128k\""), "{report}");
    assert!(
        report.contains(
            "\"banks\":[{\"bank\":1,\"load_address\":49152,\"length\":3},{\"bank\":7,\"load_address\":60000,\"length\":3}]"
        ),
        "{report}"
    );
    for extra in [
        vec!["--bank", "1=music.bin"],
        vec!["--model", "128k", "--bank", "music.bin"],
        vec!["--model", "128k", "--bank", "1="],
        vec!["--model", "128k", "--bank", "2=music.bin"],
        vec!["--model", "128k", "--bank", "1=music.bin@65536"],
        vec!["--model", "128k", "--bank"],
    ] {
        let refused = f.master(&[&["--force"], extra.as_slice()].concat());
        assert_eq!(refused.status.code(), Some(2), "{extra:?}");
    }
}

#[test]
fn a_vic_20_tape_is_made_for_the_ram_it_is_told() {
    let f = Fixture::new("vic-20");
    std::fs::write(f.0.join("game.prg"), [0x00, 0x1a, 0x60]).expect("write PRG");
    std::fs::write(f.0.join("out.tap"), "keep").expect("write sentinel");
    let run = |args: &[&str]| {
        let base = ["--machine", "commodore-vic-20", "--code", "game.prg"];
        f.run(&[&base[..], &["-o", "out.tap", "--force"], args].concat())
    };
    for (args, says) in [
        (&["--ram", "64k"][..], "none, 3k, 8k, 16k or 24k"),
        (&["--screen", "a.koa"], "no loading screen"),
        (&["--speed", "2000"], "not for the VIC-20"),
    ] {
        let out = run(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {}", stderr(&out));
        assert!(stderr(&out).contains(says), "{args:?}: {}", stderr(&out));
        assert_eq!(f.read("out.tap"), b"keep", "{args:?}");
    }
    for (ram, start) in [("none", 4097), ("3k", 1025), ("24k", 4609)] {
        let out = run(&["--ram", ram, "--format", "json"]);
        assert!(out.status.success(), "{}", stderr(&out));
        let report = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            report.contains("\"machine\":\"commodore-vic-20\""),
            "{report}"
        );
        let loader = format!("{{\"name\":\"OUT\",\"load_address\":{start},");
        assert!(report.contains(&loader), "{report}");
        // Byte 13 of the header names the machine: 1 is the VIC-20.
        assert_eq!(f.read("out.tap")[13], 1);
    }
    let c64 = c64(&f, &["--code", "game.prg", "--ram", "8k", "--force"]);
    assert_eq!(c64.status.code(), Some(2));
    assert!(stderr(&c64).contains("--ram is for the VIC-20"));
}

#[test]
fn an_msx_tape_is_an_image_or_sound() {
    let f = Fixture::new("msx");
    let msx = |extra: &[&str]| {
        let mut args = vec!["--machine", "microsoft-msx1", "--code", "code.bin"];
        args.extend(["--load-address", "36864"]);
        args.extend_from_slice(extra);
        f.run(&args)
    };
    let out = msx(&["-o", "my game.cas", "--entry", "36866"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let report = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(report.contains("\"my gam\", CODE 6 bytes at 36864, started at 36866"));
    let mut want = b"\x1F\xA6\xDE\xBA\xCC\x13\x7D\x74".to_vec();
    want.extend([0xD0; 10]);
    want.extend(b"my gam\x1F\xA6\xDE\xBA\xCC\x13\x7D\x74");
    // First, last and start addresses, then the bytes.
    want.extend([0x00, 0x90, 0x05, 0x90, 0x02, 0x90]);
    want.extend([0x3e, 0x02, 0xd3, 0xfe, 0x18, 0xfe]);
    assert_eq!(f.read("my game.cas"), want);

    let out = msx(&["-o", "slow.wav", "--format", "json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let report = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        report.contains("\"format\":\"microsoft-msx-wav\""),
        "{report}"
    );
    assert!(report.contains("\"baud\":1200"), "{report}");
    assert!(msx(&["-o", "fast.wav", "--speed", "2400"]).status.success());
    assert_eq!(&f.read("slow.wav")[..4], b"RIFF");
    assert_ne!(f.read("slow.wav"), f.read("fast.wav"));

    std::fs::write(f.0.join("p.sc2"), [0x55; 12288]).expect("picture");
    let picture = ["-o", "picture.cas", "--screen", "p.sc2", "--border", "1"];
    let out = msx(&picture);
    assert!(out.status.success(), "{}", stderr(&out));
    let report = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(report.contains("loading screen, CODE 6 bytes"), "{report}");
    assert!(report.contains("start it with RUN\"CAS:\""), "{report}");
    let tape = f.read("picture.cas");
    let marks = tape.chunks(8).filter(|c| *c == &want[..8]).count();
    assert_eq!(marks, 8, "four files of two records");

    for (extra, wanted) in [
        (vec!["-o", "x.tap"], ".cas or .wav"),
        (vec!["-o", "x.cas", "--speed", "1200"], "has no speed"),
        (vec!["-o", "x.wav", "--speed", "1000"], "1200 or 2400"),
        (vec!["-o", "x.cas", "--name", "TOOLONG"], "up to 6"),
        (vec!["-o", "x.cas", "--border", "1"], "needs --screen"),
        (
            vec!["-o", "x.cas", "--screen", "p.sc2", "--border", "16"],
            "0..15",
        ),
        (vec!["-o", "x.cas", "--palette", "1"], "--palette is not"),
        (vec!["-o", "x.cas", "--basic", "a.bas"], "build198x basic"),
    ] {
        let out = msx(&extra);
        assert_eq!(out.status.code(), Some(2), "{extra:?}");
        assert!(stderr(&out).contains(wanted), "{}", stderr(&out));
        assert!(!f.exists(extra[1]));
    }
}
