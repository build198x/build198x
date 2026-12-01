//! Every verb exits with the same code for the same kind of failure, and with
//! the codes `build198x` uses, so a script can act on the code alone (#114).
//! Each case runs in a fresh directory holding the same inputs.
use std::path::PathBuf;
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_build198x-adf");

struct Fixture(PathBuf);
impl Fixture {
    fn new(case: usize) -> Self {
        let path = std::env::temp_dir().join(format!(
            "build198x-adf-exit-codes-{}-{case}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("unique fixture directory");
        let write = |name: &str, bytes: &[u8]| {
            std::fs::write(path.join(name), bytes).expect("fixture input");
        };
        write("game", b"any bytes make a hunk for mastering");
        write("big", &vec![0; 2_000_000]);
        write("junk.adf", b"not a disk");
        write("zero.adf", &vec![0; 901_120]);
        write("exists.adf", b"keep me");
        write("exists", b"keep me");
        Self(path)
    }

    fn run(&self, words: &str) -> Output {
        Command::new(BIN)
            .current_dir(&self.0)
            .args(words.split_whitespace())
            .output()
            .expect("run CLI")
    }

    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.0.join(name)).expect("fixture file")
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const DISK: &str = "master game -o d.adf";

#[test]
fn every_verb_shares_one_code_per_kind_of_failure() {
    // (setup that must succeed, the command, the expected code)
    let cases: &[(&str, &str, i32)] = &[
        // 1: a check ran and said no
        ("", "verify zero.adf", 1),
        // 2: usage or argument error
        ("", "master game -o d.adf --bogus", 2),
        ("", "verify", 2),
        (DISK, "mutate d.adf nonsense -o m.adf", 2),
        // 3: an input that's missing or in the wrong format
        ("", "master nope -o d.adf", 3),
        ("", "verify nope.adf", 3),
        ("", "info junk.adf", 3),
        ("", "extract junk.adf game -o out", 3),
        ("", "manifest junk.adf", 3),
        ("", "mutate junk.adf boot-checksum -o m.adf", 3),
        ("", "mutate zero.adf boot-checksum -o m.adf", 3),
        ("", "create d.adf --add nope", 3),
        // 4: valid input, but the output can't be built from it
        ("", "master big -o d.adf", 4),
        ("", "create d.adf --add big", 4),
        (DISK, "extract d.adf nothere -o out", 4),
        (DISK, "mutate d.adf bitmap-free --path nothere -o m.adf", 4),
        // 5: the output exists (without --force) or can't be written
        ("", "master game -o exists.adf", 5),
        ("", "master game -o nodir/d.adf", 5),
        ("", "master game -o game", 5),
        ("", "create exists.adf --add game", 5),
        (DISK, "extract d.adf game -o exists", 5),
        (DISK, "extract d.adf game -o nodir/out", 5),
        (DISK, "mutate d.adf boot-checksum -o exists.adf", 5),
        (DISK, "mutate d.adf boot-checksum -o d.adf", 5),
    ];

    let mut wrong = Vec::new();
    for (i, (setup, command, expected)) in cases.iter().enumerate() {
        let f = Fixture::new(i);
        if !setup.is_empty() {
            let prepared = f.run(setup);
            assert!(prepared.status.success(), "setup {setup}: {prepared:?}");
        }
        let out = f.run(command);
        if out.status.code() != Some(*expected) {
            wrong.push(format!(
                "{command}: expected {expected}, got {:?}: {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr)
                    .lines()
                    .next()
                    .unwrap_or("")
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn mutate_replaces_an_existing_output_only_with_force_and_never_its_source() {
    let f = Fixture::new(1000);
    assert!(f.run(DISK).status.success());
    let source = f.read("d.adf");

    let refused = f.run("mutate d.adf boot-checksum -o exists.adf");
    assert_eq!(refused.status.code(), Some(5), "{refused:?}");
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("--force"),
        "{refused:?}"
    );
    assert_eq!(f.read("exists.adf"), b"keep me");

    let replaced = f.run("mutate d.adf boot-checksum -o exists.adf --force");
    assert!(replaced.status.success(), "{replaced:?}");
    assert_eq!(f.read("exists.adf").len(), source.len());

    let onto_source = f.run("mutate d.adf boot-checksum -o d.adf --force");
    assert_eq!(onto_source.status.code(), Some(5), "{onto_source:?}");
    assert_eq!(f.read("d.adf"), source);
}

#[test]
fn help_prints_the_shared_table() {
    let help = Command::new(BIN).arg("--help").output().expect("run CLI");
    let help = String::from_utf8_lossy(&help.stdout);
    for code in 0..=6 {
        assert!(
            help.contains(&format!("\n  {code}  ")),
            "--help lists code {code}: {help}"
        );
    }
}
