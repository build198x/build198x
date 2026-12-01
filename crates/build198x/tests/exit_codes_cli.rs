//! Every command exits with the same code for the same kind of failure, so a
//! script wrapping several commands can act on the code alone (#114). Each
//! case runs in a fresh directory holding the same inputs.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_build198x");
const ZX: [&str; 2] = ["--machine", "sinclair-zx-spectrum"];

struct Fixture(PathBuf);
impl Fixture {
    fn new(case: usize) -> Self {
        let path = std::env::temp_dir().join(format!(
            "build198x-exit-codes-{}-{case}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("unique fixture directory");
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let copy = |from: &str, to: &str| {
            std::fs::copy(fixtures.join(from), path.join(to)).expect("fixture input");
        };
        copy("emu-smoke/source.png", "in.png");
        copy("gloaming-phrases.bpr", "in.bpr");
        let write = |name: &str, bytes: &[u8]| {
            std::fs::write(path.join(name), bytes).expect("fixture input");
        };
        write("ok.bas", b"  10 PRINT \"HI\"\n");
        write("bad.bas", b"  10 PRINT \"HI\n");
        write("unlisted.bas", b"10 print \"hi\"\n");
        write("game", b"any bytes make a hunk for mastering");
        write("code.bin", &[0xc9; 200]);
        write("huge.bin", &vec![0; 70_000]);
        write("big", &vec![0; 2_000_000]);
        write("junk.png", b"not an image");
        write("junk.adf", b"not a disk");
        write("zero.adf", &vec![0; 901_120]);
        write("short.scr", &[0; 100]);
        for existing in [
            "exists.scr",
            "exists.adf",
            "exists",
            "exists.tap",
            "exists.dsk",
        ] {
            write(existing, b"keep me");
        }
        Self(path)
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

fn args<'a>(words: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    let mut all: Vec<&str> = words.split_whitespace().collect();
    all.extend_from_slice(extra);
    all
}

#[test]
fn every_command_shares_one_code_per_kind_of_failure() {
    let image = |w| args(w, &["--format", "scr", ZX[0], ZX[1]]);
    let basic = |w| args(w, &ZX);
    let tape = |w: &'static str| {
        let mut all = vec!["tape", ZX[0], ZX[1], "--load-address", "32768"];
        all.extend(w.split_whitespace());
        all
    };
    let plus3 = |w: &'static str| {
        let mut all = vec!["plus3", "--load-address", "32768"];
        all.extend(w.split_whitespace());
        all
    };
    let master = |w| args(w, &[]);

    // (setup that must succeed, the command, the expected code)
    let cases: Vec<(Vec<&str>, Vec<&str>, i32)> = vec![
        // 1: a check ran and said no
        (vec![], master("adf verify zero.adf"), 1),
        (vec![], basic("basic lint unlisted.bas"), 1),
        // 2: usage or argument error
        (vec![], image("image in.png --bogus"), 2),
        (vec![], master("beeper in.bpr --bogus"), 2),
        (vec![], master("adf master game -o d.adf --bogus"), 2),
        (vec![], basic("basic ok.bas -o out.tap --bogus"), 2),
        (vec![], basic("basic lint ok.bas --bogus"), 2),
        (
            vec![],
            plus3("--basic ok.bas --code code.bin -o out.dsk --bogus"),
            2,
        ),
        (vec![], tape("--code code.bin -o out.tap --bogus"), 2),
        (vec![], tape("--code code.bin -o out.tap --border 9"), 2),
        // 3: an input that's missing or in the wrong format
        (vec![], image("image nope.png"), 3),
        (vec![], image("image junk.png"), 3),
        (vec![], master("beeper nope.bpr"), 3),
        (vec![], master("beeper junk.png"), 3),
        (vec![], master("adf master nope -o d.adf"), 3),
        (vec![], master("adf verify nope.adf"), 3),
        (vec![], master("adf info nope.adf"), 3),
        (vec![], master("adf info junk.adf"), 3),
        (vec![], master("adf extract junk.adf game -o out"), 3),
        (vec![], master("adf create d.adf --add nope"), 3),
        (vec![], basic("basic nope.bas -o out.tap"), 3),
        (vec![], basic("basic bad.bas -o out.tap"), 3),
        (vec![], basic("basic unlisted.bas -o out.tap"), 3),
        (vec![], basic("basic lint nope.bas"), 3),
        (
            vec![],
            plus3("--basic ok.bas --code nope.bin -o out.dsk"),
            3,
        ),
        (
            vec![],
            plus3("--basic bad.bas --code code.bin -o out.dsk"),
            3,
        ),
        (vec![], tape("--code nope.bin -o out.tap"), 3),
        (
            vec![],
            tape("--code code.bin --screen short.scr -o out.tap"),
            3,
        ),
        // 4: valid input, but the output can't be built from it
        (vec![], master("adf master big -o d.adf"), 4),
        (vec![], master("adf create d.adf --add big"), 4),
        (
            master("adf master game -o d.adf"),
            master("adf extract d.adf nothere -o out"),
            4,
        ),
        (
            vec![],
            plus3("--basic ok.bas --code huge.bin -o out.dsk"),
            4,
        ),
        (vec![], tape("--code huge.bin -o out.tap"), 4),
        // 5: the output exists (without --force) or can't be written
        (vec![], image("image in.png -o exists.scr"), 5),
        (vec![], image("image in.png -o nodir/out.scr"), 5),
        (
            master("beeper in.bpr --out-dir ."),
            master("beeper in.bpr --out-dir ."),
            5,
        ),
        (vec![], master("beeper in.bpr --out-dir nodir"), 5),
        (vec![], master("adf master game -o exists.adf"), 5),
        (vec![], master("adf master game -o nodir/d.adf"), 5),
        (vec![], master("adf master game -o game"), 5),
        (vec![], master("adf create exists.adf --add game"), 5),
        (
            master("adf master game -o d.adf"),
            master("adf extract d.adf game -o exists"),
            5,
        ),
        (vec![], basic("basic ok.bas -o exists.tap"), 5),
        (vec![], basic("basic ok.bas -o nodir/out.tap"), 5),
        (
            vec![],
            plus3("--basic ok.bas --code code.bin -o exists.dsk"),
            5,
        ),
        (vec![], tape("--code code.bin -o exists.tap"), 5),
        (vec![], tape("--code code.bin -o nodir/out.tap"), 5),
        // 6: a batch where some inputs succeeded
        (vec![], image("image in.png junk.png"), 6),
    ];

    let mut wrong = Vec::new();
    for (i, (setup, command, expected)) in cases.iter().enumerate() {
        let f = Fixture::new(i);
        if !setup.is_empty() {
            let prepared = f.run(setup);
            assert!(prepared.status.success(), "setup {setup:?}: {prepared:?}");
        }
        let out = f.run(command);
        if out.status.code() != Some(*expected) {
            wrong.push(format!(
                "{command:?}: expected {expected}, got {:?}: {}",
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
fn basic_keeps_an_existing_output_unless_forced() {
    let f = Fixture::new(1000);
    let refused = f.run(&args("basic ok.bas -o exists.tap", &ZX));
    assert_eq!(refused.status.code(), Some(5), "{refused:?}");
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("--force"),
        "{refused:?}"
    );
    assert_eq!(
        std::fs::read(f.0.join("exists.tap")).expect("kept"),
        b"keep me"
    );

    let replaced = f.run(&args("basic ok.bas -o exists.tap --force", &ZX));
    assert!(replaced.status.success(), "{replaced:?}");
    assert_ne!(
        std::fs::read(f.0.join("exists.tap")).expect("built"),
        b"keep me"
    );
}

/// The table `build198x-adf` prints must be this binary's table, word for
/// word, or the two tools would disagree about what a code means.
#[test]
fn both_binaries_print_the_same_table() {
    let table = |path: &str| {
        let source = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
            .expect("binary source");
        let start = source
            .find("pub const TABLE: &str = ")
            .expect("an exit::TABLE constant");
        let end = start + source[start..].find("\";").expect("the end of TABLE");
        source[start..end].to_owned()
    };
    let ours = table("src/main.rs");
    assert_eq!(ours, table("../build198x-adf/src/main.rs"));

    let help = Command::new(BIN).arg("--help").output().expect("run CLI");
    let help = String::from_utf8_lossy(&help.stdout);
    for code in 0..=6 {
        assert!(
            help.contains(&format!("\n  {code}  ")),
            "--help lists code {code}: {help}"
        );
    }
}
