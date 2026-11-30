//! Replacing an existing disk needs `--force`; an input is never replaced.
use std::path::PathBuf;
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_build198x-adf");

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "build198x-adf-existing-{tag}-{}",
            std::process::id()
        ));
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

fn verb(words: &str) -> Vec<&str> {
    words.split_whitespace().collect()
}

#[test]
fn master_refuses_an_existing_disk_without_force() {
    let f = Fixture::new("master");
    f.write("game", b"not really a hunk, but the disk does not care");
    f.write("game.adf", b"keep me");
    let mut args = verb("master");
    args.extend(["game", "-o", "game.adf"]);
    let refused = f.run(&args);
    assert_eq!(refused.status.code(), Some(5), "{refused:?}");
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("pass --force"),
        "{refused:?}"
    );
    assert_eq!(f.read("game.adf"), b"keep me");

    args.push("--force");
    let replaced = f.run(&args);
    assert!(replaced.status.success(), "{replaced:?}");
    assert_eq!(
        f.read("game.adf").len(),
        901_120,
        "an 880K disk replaced the file"
    );
}

#[test]
fn create_refuses_an_existing_disk_without_force() {
    let f = Fixture::new("create");
    f.write("notes.txt", b"hello\n");
    f.write("data.adf", b"keep me");
    let mut args = verb(" create");
    args.extend(["data.adf", "--add", "notes.txt"]);
    let refused = f.run(&args);
    assert_eq!(refused.status.code(), Some(5), "{refused:?}");
    assert_eq!(f.read("data.adf"), b"keep me");

    args.push("--force");
    let replaced = f.run(&args);
    assert!(replaced.status.success(), "{replaced:?}");
    assert_eq!(f.read("data.adf").len(), 901_120);
}

#[test]
fn force_never_replaces_an_input() {
    let f = Fixture::new("alias");
    let game = b"not really a hunk, but the disk does not care";
    f.write("game", game);
    let mut args = verb("master");
    args.extend(["game", "-o", "game", "--force"]);
    let refused = f.run(&args);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert_eq!(f.read("game"), game);
}

#[test]
fn a_new_disk_needs_no_force() {
    let f = Fixture::new("fresh");
    f.write("game", b"not really a hunk, but the disk does not care");
    let mut args = verb("master");
    args.extend(["game", "-o", "new.adf"]);
    let made = f.run(&args);
    assert!(made.status.success(), "{made:?}");
}
