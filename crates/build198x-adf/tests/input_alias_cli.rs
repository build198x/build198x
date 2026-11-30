//! An output path that is also an input is refused, and the input survives.
use std::path::PathBuf;
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_build198x-adf");

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("build198x-adf-alias-{tag}-{}", std::process::id()));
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

const GAME: &[u8] = b"not really a hunk, but the disk does not care";

fn assert_refused(f: &Fixture, out: &Output, input: &str, original: &[u8]) {
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("write to another path"),
        "{out:?}"
    );
    assert_eq!(f.read(input), original, "{input} must survive");
}

#[test]
fn master_refuses_to_write_over_its_executable() {
    let f = Fixture::new("master");
    f.write("game", GAME);
    for output in ["game", "./game"] {
        let out = f.run(&["master", "game", "-o", output]);
        assert_refused(&f, &out, "game", GAME);
    }
    let shorthand = f.run(&["game", "-o", "game"]);
    assert_refused(&f, &shorthand, "game", GAME);
    assert_eq!(f.names(), ["game"], "nothing else is written");

    let ok = f.run(&["master", "game", "-o", "game.adf"]);
    assert!(ok.status.success(), "{ok:?}");
}

#[cfg(unix)]
#[test]
fn master_refuses_a_symlink_to_its_executable() {
    let f = Fixture::new("symlink");
    f.write("game", GAME);
    std::os::unix::fs::symlink("game", f.0.join("link.adf")).expect("symlink");
    let out = f.run(&["master", "game", "-o", "link.adf"]);
    assert_refused(&f, &out, "game", GAME);
}

#[test]
fn create_refuses_to_write_over_a_file_it_adds() {
    let f = Fixture::new("create");
    f.write("notes.txt", b"keep me\n");
    let out = f.run(&["create", "notes.txt", "--add", "notes.txt"]);
    assert_refused(&f, &out, "notes.txt", b"keep me\n");
    let renamed = f.run(&["create", "notes.txt", "--add", "notes.txt=docs/notes"]);
    assert_refused(&f, &renamed, "notes.txt", b"keep me\n");
    assert_eq!(f.names(), ["notes.txt"], "nothing else is written");

    let ok = f.run(&["create", "notes.adf", "--add", "notes.txt"]);
    assert!(ok.status.success(), "{ok:?}");
}
