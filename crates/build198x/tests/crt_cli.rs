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

#[test]
fn a_vic_20_cartridge_is_a_crt_or_a_bare_rom() {
    let f = Fixture::new("vic-20");
    let run = |args: &[&str]| {
        let vic = ["crt", "--machine", "commodore-vic-20", "--code", "code.bin"];
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&f.0)
            .args(vic)
            .args(["--load-address", "40992"])
            .args(args)
            .output()
            .expect("run CLI")
    };
    let read = |name: &str| std::fs::read(f.0.join(name)).expect("file");
    let out = run(&["-o", "out.crt", "--format", "json"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(
        report.contains("\"format\":\"commodore-vic-20-crt\""),
        "{report}"
    );
    assert!(run(&["-o", "out.a0"]).status.success());
    assert!(run(&["-o", "out.ROM"]).status.success());
    let rom = read("out.a0");
    assert_eq!((rom.len(), rom[0x20]), (0x2000, 0x60));
    assert!(rom == read("out.ROM") && read("out.crt").ends_with(&rom));
    let named = run(&["-o", "out.a0", "--name", "GAME", "--force"]);
    assert_eq!(named.status.code(), Some(2), "a ROM has no name");
    assert_eq!(run(&["-o", "out.bin"]).status.code(), Some(2));
}

#[test]
fn an_msx_cartridge_holds_a_program_or_a_listing() {
    let f = Fixture::new("msx");
    std::fs::write(f.0.join("game.bas"), "10 PRINT \"HI\"\n").expect("BASIC");
    let run = |args: &str| {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&f.0)
            .args(["crt", "--machine", "microsoft-msx1"])
            .args(args.split(' '))
            .output()
            .expect("run CLI")
    };
    let read = |name: &str| std::fs::read(f.0.join(name)).expect("file");
    let out = run("--code code.bin --load-address 16448 -o out.rom --format json");
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    for part in ["\"machine\":\"microsoft-msx1\"", "\"rom_size\":16384"] {
        assert!(report.contains(part), "{part} in {report}");
    }
    assert!(read("out.rom").starts_with(b"AB\x10\x40"));
    let out = run("--basic game.bas -o basic.rom");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("32K cartridge; BASIC"));
    assert_eq!(read("basic.rom")[0x4008..0x400a], [0x10, 0x80]);

    std::fs::write(f.0.join("keep.rom"), "keep").expect("sentinel");
    let refused = run("--basic game.bas -o keep.rom");
    assert_eq!(refused.status.code(), Some(5), "no --force");
    for (args, code) in [
        ("--code code.bin", 2),
        ("--code code.bin --basic game.bas --load-address 16448", 2),
        ("--code code.bin --load-address 16448 --name GAME", 2),
        ("--code code.bin --load-address 16448 --entry 16449", 2),
        ("--basic game.bas --entry 16448", 2),
        ("--code code.bin --load-address 16384", 4),
        ("--code code.bin --load-address 49152", 4),
        ("--basic code.bin", 3),
        ("--basic absent.bas", 3),
    ] {
        let out = run(&format!("{args} -o keep.rom --force"));
        let message = text(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{args}: {message}");
        assert_eq!(read("keep.rom"), b"keep", "{args}");
    }
    let wrong_name = run("--basic game.bas -o out.crt");
    assert_eq!(wrong_name.status.code(), Some(2));
    let c64 = f.run(&["--basic", "game.bas"]);
    assert_eq!(c64.status.code(), Some(2), "only the MSX runs BASIC there");
}

#[test]
fn a_master_system_cartridge_gets_its_header() {
    let f = Fixture::new("sms");
    let run = |args: &str| {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&f.0)
            .args(["crt", "--machine", "sega-master-system"])
            .args(args.split(' '))
            .output()
            .expect("run CLI")
    };
    let out = run("--code code.bin -o out.sms --format json");
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    for part in ["\"machine\":\"sega-master-system\"", "\"rom_size\":32768"] {
        assert!(report.contains(part), "{part} in {report}");
    }
    let rom = std::fs::read(f.0.join("out.sms")).expect("ROM");
    assert_eq!(rom.len(), 0x8000);
    assert!(rom[0x7ff0..].starts_with(b"TMR SEGA"));
    assert_eq!(rom[0x7fff], 0x4c);

    std::fs::write(f.0.join("full.bin"), vec![1; 0x8000]).expect("full ROM");
    for (args, code) in [
        ("--code code.bin -o out.sms", 5),
        ("--code code.bin -o out.rom", 2),
        ("--code code.bin -o new.sms --load-address 0", 2),
        ("--code code.bin -o new.sms --name GAME", 2),
        ("-o new.sms", 2),
        ("--code missing.bin -o new.sms", 3),
        ("--code full.bin -o new.sms", 4),
    ] {
        let refused = run(args);
        assert_eq!(refused.status.code(), Some(code), "{args}");
    }
    assert!(!f.0.join("new.sms").exists());
}

#[test]
fn a_mega_drive_cartridge_gets_its_end_and_checksum() {
    let f = Fixture::new("mega-drive");
    let run = |machine: &str, args: &str| {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&f.0)
            .args(["crt", "--machine", machine])
            .args(args.split(' '))
            .output()
            .expect("run CLI")
    };
    let mut game = vec![0; 0x300];
    game[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
    std::fs::write(f.0.join("game.bin"), &game).expect("program");
    std::fs::write(f.0.join("bare.bin"), [0; 0x300]).expect("no header");

    let out = run(
        "sega-mega-drive",
        "--code game.bin -o game.md --format json",
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    for part in [
        "\"machine\":\"sega-mega-drive\"",
        "\"rom_size\":131072",
        "\"entry\":null",
    ] {
        assert!(report.contains(part), "{part} in {report}");
    }
    let rom = std::fs::read(f.0.join("game.md")).expect("ROM");
    assert_eq!(rom.len(), 0x2_0000);
    assert_eq!(rom[0x1a4..0x1a8], [0, 1, 0xff, 0xff]);
    assert!(
        run("sega-mega-drive", "--code game.bin -o copy.bin")
            .status
            .success()
    );

    for (args, code) in [
        ("--code game.bin -o game.md", 5),
        ("--code game.bin -o game.bin --force", 5),
        ("--code game.bin -o new.rom", 2),
        ("--code game.bin -o new.md --entry 512", 2),
        ("--code bare.bin -o new.md", 4),
    ] {
        let refused = run("sega-mega-drive", args);
        assert_eq!(refused.status.code(), Some(code), "{args}");
    }
    assert!(!f.0.join("new.md").exists());
    // The message names the extension the machine wants.
    for (machine, extension) in [("sega-mega-drive", ".md"), ("sega-master-system", ".sms")] {
        let refused = run(machine, "--code game.bin -o new.rom");
        assert!(text(&refused.stderr).contains(extension), "{machine}");
    }
}
