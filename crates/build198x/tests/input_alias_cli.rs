//! An output path that is also an input is refused, with or without
//! `--force`, and the input survives.
mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_build198x");

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("build198x-alias-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("unique fixture directory");
        Self(path)
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.0.join(name), bytes).expect("fixture file");
    }
    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.0.join(name)).expect("fixture file")
    }
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0)
            .expect("fixture directory")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(BIN)
            .current_dir(&self.0)
            .args(args)
            .output()
            .expect("run CLI")
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn assert_refused(f: &Fixture, out: &Output, code: i32, input: &str, original: &[u8]) {
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(said.contains("write to another path"), "{said}");
    assert_eq!(f.read(input), original, "{input} must survive");
}

#[test]
fn adf_master_refuses_to_write_over_its_executable() {
    let f = Fixture::new("adf-master");
    let game = b"not really a hunk, but the disk does not care";
    f.write("game", game);
    for args in [
        &["adf", "game", "-o", "game"][..],
        &["adf", "master", "game", "-o", "./game"],
    ] {
        let out = f.run(args);
        assert_refused(&f, &out, 5, "game", game);
    }
    assert_eq!(f.names(), ["game"]);
    let ok = f.run(&["adf", "game", "-o", "game.adf"]);
    assert!(ok.status.success(), "{ok:?}");
}

#[test]
fn adf_create_refuses_to_write_over_a_file_it_adds() {
    let f = Fixture::new("adf-create");
    f.write("notes.txt", b"keep me\n");
    let out = f.run(&["adf", "create", "notes.txt", "--add", "notes.txt"]);
    assert_refused(&f, &out, 5, "notes.txt", b"keep me\n");
    assert_eq!(f.names(), ["notes.txt"]);
    let ok = f.run(&["adf", "create", "notes.adf", "--add", "notes.txt"]);
    assert!(ok.status.success(), "{ok:?}");
}

#[test]
fn image_refuses_to_write_over_its_source_even_with_force() {
    let f = Fixture::new("image");
    let png = std::fs::read(common::fixtures().join("emu-smoke/source.png")).expect("fixture PNG");
    f.write("art.png", &png);
    let out = f.run(&[
        "image",
        "art.png",
        "--machine",
        "sinclair-zx-spectrum",
        "--format",
        "scr",
        "-o",
        "art.png",
        "--force",
    ]);
    assert_refused(&f, &out, 5, "art.png", &png);
    assert_eq!(f.names(), ["art.png"]);
    let ok = f.run(&[
        "image",
        "art.png",
        "--machine",
        "sinclair-zx-spectrum",
        "--format",
        "scr",
        "-o",
        "art.scr",
    ]);
    assert!(ok.status.success(), "{ok:?}");
}

#[test]
fn basic_refuses_to_write_over_its_listing() {
    let f = Fixture::new("basic");
    let listing = b"  10 PRINT \"HELLO\"\n";
    f.write("loader.tap", listing);
    let out = f.run(&[
        "basic",
        "loader.tap",
        "--machine",
        "sinclair-zx-spectrum",
        "-o",
        "loader.tap",
    ]);
    assert_refused(&f, &out, 5, "loader.tap", listing);
    assert_eq!(f.names(), ["loader.tap"]);
    let ok = f.run(&[
        "basic",
        "loader.tap",
        "--machine",
        "sinclair-zx-spectrum",
        "-o",
        "hello.tap",
    ]);
    assert!(ok.status.success(), "{ok:?}");
}
