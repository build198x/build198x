//! `build198x gemdos`: what goes on the disk, the reports, and every refusal leaving an
//! existing output untouched.

use format198x_fat12::Disk;
use std::path::PathBuf;
use std::process::{Command, Output};

/// `clr.w -(sp)`, `trap #1`: a program that ends at once, with nothing to fix up.
fn program() -> Vec<u8> {
    let mut program = vec![0x60, 0x1a, 0, 0, 0, 4];
    program.resize(28, 0);
    program.extend([0x42, 0x67, 0x4e, 0x41, 0, 0, 0, 0]);
    program
}

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("build198x-gemdos-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("unique fixture directory");
        std::fs::write(path.join("game.prg"), program()).expect("program");
        std::fs::write(path.join("title.pi1"), [0; 32_034]).expect("picture");
        std::fs::write(path.join("raw.bin"), [0xc9; 64]).expect("raw");
        Self(path)
    }
    fn run(&self, args: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&self.0)
            .arg("gemdos")
            .args(args.split_whitespace())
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

#[test]
fn puts_the_picture_before_the_program() {
    let f = Fixture::new("order");
    let out = f.run("--program game.prg --screen title.pi1 -o out.st");
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(
        report.contains("AUTO/TITLE.PRG 32144 bytes, AUTO/GAME.PRG 36 bytes"),
        "{report}"
    );
    let disk = Disk::read(&f.read("out.st")).expect("a FAT12 disk");
    let names: Vec<_> = (disk.folders[0].files.iter())
        .map(|file| file.full_name())
        .collect();
    assert_eq!(names, ["TITLE.PRG", "GAME.PRG"]);
    assert_eq!(disk.folders[0].files[1].data, program());
}

#[test]
fn reports_json_and_makes_a_two_sided_disk() {
    let f = Fixture::new("json");
    let out = f.run("--program game.prg --sides 2 --format json -o out.st");
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    for part in [
        "\"machine\":\"atari-st\"",
        "\"bytes\":737280",
        "{\"name\":\"AUTO/GAME.PRG\",\"length\":36}",
    ] {
        assert!(report.contains(part), "{part} in {report}");
    }
}

#[test]
fn refusals_leave_an_existing_disk_alone() {
    let f = Fixture::new("refusals");
    std::fs::write(f.0.join("out.st"), "keep").expect("sentinel");
    let out = f.run("--program game.prg -o out.st");
    assert_eq!(out.status.code(), Some(5), "no --force");
    for (args, code) in [
        ("--program game.prg", 2),
        ("-o out.st", 2),
        ("--program game.prg -o out.st --sides 3", 2),
        ("--program game.prg -o out.st --what", 2),
        ("--program game.prg --program game.prg -o out.st", 2),
        ("--program game.prg -o out.dsk", 2),
        ("--program absent.prg -o out.st", 3),
        ("--program raw.bin -o out.st", 3),
        ("--program game.prg --screen raw.bin -o out.st", 3),
    ] {
        let out = f.run(&format!("{args} --force"));
        let message = text(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{args}: {message}");
        assert_eq!(f.read("out.st"), b"keep", "{args}");
    }
}
