//! Integration tests for `build198x basic`: a listing in, the file its machine
//! loads out, checked by decoding the output with the container crate.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use format198x_sinclair_zx_spectrum_tap::{Header, HeaderKind, decode};

static DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A unique, self-cleaning temp directory.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "build198x-basic-{tag}-{}-{}",
            std::process::id(),
            DIR_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run the binary in `dir`, returning (exit code, stdout, stderr).
fn run_in(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_build198x"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run build198x binary");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The program header of a Spectrum tape: its first block.
fn tap_header(path: &Path) -> Header {
    let tap = std::fs::read(path).expect("read tap");
    let blocks = decode(&tap).expect("decode tap");
    assert!(blocks[0].is_header(), "first block is a header");
    Header::from_payload(&blocks[0].data).expect("parse header")
}

#[test]
fn spectrum_listing_builds_an_autorunning_tap() {
    let dir = TempDir::new("zx");
    std::fs::write(
        dir.path().join("hello.bas"),
        "  10 PRINT \"HELLO\"\n  20 GO TO 10\n",
    )
    .expect("write listing");
    let (code, _, err) = run_in(
        dir.path(),
        &[
            "basic",
            "hello.bas",
            "--machine",
            "sinclair-zx-spectrum",
            "-o",
            "hello.tap",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let tap = std::fs::read(dir.path().join("hello.tap")).expect("read tap");
    let blocks = decode(&tap).expect("decode tap");
    assert_eq!(blocks.len(), 2);
    let header = Header::from_payload(&blocks[0].data).expect("parse header");
    assert_eq!(header.kind, HeaderKind::Program);
    assert_eq!(header.name, "hello"); // from the -o stem
    assert_eq!(header.param1, 10); // autorun line
    // Length and program length (no variables) both name the data block.
    let program_length = u16::try_from(blocks[1].data.len()).expect("fits u16");
    assert_eq!(header.length, program_length);
    assert_eq!(header.param2, program_length);
    assert!(!blocks[1].is_header());
}

#[test]
fn c64_listing_builds_a_prg_at_0801() {
    let dir = TempDir::new("c64");
    std::fs::write(dir.path().join("a.bas"), "10 PRINT CHR$(147)\n").expect("write listing");
    let (code, _, err) = run_in(
        dir.path(),
        &[
            "basic",
            "a.bas",
            "--machine",
            "commodore-c64",
            "-o",
            "a.prg",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let prg = std::fs::read(dir.path().join("a.prg")).expect("read prg");
    assert_eq!(&prg[..2], &[0x01, 0x08]);
}

#[test]
fn c64_listing_builds_a_tape_when_the_output_is_one() {
    let dir = TempDir::new("c64-tape");
    std::fs::write(dir.path().join("a.bas"), "10 PRINT CHR$(147)\n").expect("write listing");
    let build = |name: &str| {
        let args = ["basic", "a.bas", "--machine", "commodore-c64"];
        let more = ["-o", "my_game.tap", "--force"];
        run_in(dir.path(), &[&args[..], &more, &["--name", name]].concat())
    };
    let (code, out, err) = build("my_game");
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("commodore-c64 BASIC, 1 lines"), "{out}");
    assert!(out.contains("start it with SHIFT and RUN/STOP"), "{out}");
    let tape = std::fs::read(dir.path().join("my_game.tap")).expect("read tape");
    assert!(tape.starts_with(b"C64-TAPE-RAW\x01"));
    assert_eq!(build("MY-GAME").0, 0);
    let named = std::fs::read(dir.path().join("my_game.tap")).expect("read tape");
    assert!(named == tape, "the name is made one the C64 can show");
}

#[test]
fn bbc_micro_listing_builds_a_uef_tape() {
    let dir = TempDir::new("bbc");
    std::fs::write(dir.path().join("a.bas"), "   10 PRINT \"HELLO\"\n").expect("write listing");
    let build = |out: &str| {
        run_in(
            dir.path(),
            &[
                "basic",
                "a.bas",
                "--machine",
                "acorn-bbc-micro",
                "-o",
                out,
                "--name",
                "MY GAME",
            ],
        )
    };
    let (code, _, err) = build("a.uef");
    assert_eq!(code, 0, "{err}");
    let uef = std::fs::read(dir.path().join("a.uef")).expect("read uef");
    assert!(uef.starts_with(b"UEF File!\0"));
    assert!(uef.windows(9).any(|w| w == b"*MY_GAME\0"));
    let (code, _, err) = build("a.tap");
    assert_ne!(code, 0);
    assert!(err.contains(".uef"), "{err}");
}

#[test]
fn cpc_listing_builds_a_cdt_tape_of_either_kind() {
    let dir = TempDir::new("cpc");
    std::fs::write(dir.path().join("a.bas"), "10 PRINT \"HELLO\"\n").expect("write listing");
    std::fs::write(dir.path().join("frame.bas"), "10 FRAME:FILL 2\n").expect("write listing");
    let build = |listing: &str, out: &str, more: &[&str]| {
        let mut args = vec!["basic", listing, "--machine", "amstrad-cpc", "-o", out];
        args.extend(more);
        run_in(dir.path(), &args)
    };
    let tape = |out: &str| std::fs::read(dir.path().join(out)).expect("read cdt");
    let holds = |tape: &[u8], text: &[u8]| tape.windows(text.len()).any(|w| w == text);

    let (code, report, err) = build("a.bas", "a-long-tape-name.cdt", &[]);
    assert_eq!(code, 0, "{err}");
    assert!(report.contains("amstrad-cpc BASIC, 1 lines"), "{report}");
    let stored = tape("a-long-tape-name.cdt");
    assert!(stored.starts_with(b"ZXTape!\x1a"));
    assert!(holds(&stored, b"\x2cA-LONG-TAPE-NAME\x01\xff\x00"));
    assert!(!holds(&stored, b"PRINT"), "stored as a token");

    let (code, _, err) = build("a.bas", "text.cdt", &["--ascii", "--name", "hi"]);
    assert_eq!(code, 0, "{err}");
    let text = tape("text.cdt");
    assert!(holds(&text, b"\x2cHI\0"));
    assert!(holds(&text, b"\x1610 PRINT \"HELLO\"\r\n"));

    let (code, _, err) = build("frame.bas", "frame.cdt", &["--dialect", "1.1"]);
    assert_eq!(code, 0, "{err}");
    assert!(holds(&tape("frame.cdt"), &[0x0a, 0, 0xe0, 0x01]));

    let (code, _, err) = build("a.bas", "b.cdt", &["--dialect", "2"]);
    assert_eq!((code, err.contains("use 1.0 or 1.1")), (2, true), "{err}");
    let (code, _, err) = build("a.bas", "b.uef", &[]);
    assert_eq!((code, err.contains(".cdt")), (2, true), "{err}");
}

#[test]
fn msx_listing_builds_a_tape_of_either_kind() {
    let dir = TempDir::new("msx");
    std::fs::write(dir.path().join("a.bas"), "10 PRINT \"£♥\"\n").expect("write listing");
    let build = |out: &str, more: &[&str]| {
        let mut args = vec!["basic", "a.bas", "--machine", "microsoft-msx1", "-o", out];
        args.extend(more);
        run_in(dir.path(), &args)
    };
    let tape = |out: &str| std::fs::read(dir.path().join(out)).expect("read tape");
    let holds = |tape: &[u8], text: &[u8]| tape.windows(text.len()).any(|w| w == text);

    let (code, report, err) = build("long-name.cas", &[]);
    assert_eq!(code, 0, "{err}");
    assert!(report.contains("microsoft-msx1 BASIC, 1 lines"), "{report}");
    let stored = tape("long-name.cas");
    assert!(holds(&stored, b"\xD3\xD3long-n"));
    assert!(holds(&stored, b"\x0D\x80\x0A\0\x91 \"\x9C\x01\x43\"\0\0\0"));

    let (code, _, err) = build("text.cas", &["--ascii"]);
    assert_eq!(code, 0, "{err}");
    let text = tape("text.cas");
    assert!(holds(&text, b"\xEA\xEAtext  "));
    assert!(holds(&text, b"10 PRINT \"\x9C\x01\x43\"\r\n\x1A"));

    let (code, _, err) = build("a.wav", &["--speed", "2400"]);
    assert_eq!(code, 0, "{err}");
    assert!(tape("a.wav").starts_with(b"RIFF"));

    let (code, _, err) = build("b.cas", &["--speed", "2400"]);
    assert_eq!((code, err.contains("has no speed")), (2, true), "{err}");
    let (code, _, err) = build("b.tap", &[]);
    assert_eq!((code, err.contains(".cas or .wav")), (2, true), "{err}");
}

#[test]
fn cpc_options_are_refused_for_other_machines() {
    let dir = TempDir::new("cpc-only");
    std::fs::write(dir.path().join("a.bas"), "10 PRINT\n").expect("write listing");
    let c64 = [
        "basic",
        "a.bas",
        "--machine",
        "commodore-c64",
        "-o",
        "a.prg",
    ];
    for more in [&["--ascii"][..], &["--dialect", "1.0"]] {
        let (code, _, err) = run_in(dir.path(), &[&c64[..], more].concat());
        assert_eq!(code, 2, "{err}");
        assert!(err.contains("is for the Amstrad CPC"), "{err}");
    }
    assert!(!dir.path().join("a.prg").exists());
}

#[test]
fn wrong_extension_and_bad_lines_fail_and_write_nothing() {
    let dir = TempDir::new("err");
    std::fs::write(dir.path().join("a.bas"), "  10 PRINT 1\nPRINT 2\n").expect("write listing");
    let (code, _, err) = run_in(
        dir.path(),
        &[
            "basic",
            "a.bas",
            "--machine",
            "commodore-c64",
            "-o",
            "a.d64",
        ],
    );
    assert_ne!(code, 0);
    assert!(err.contains("a .prg or .tap file"), "{err}");
    let (code, _, err) = run_in(
        dir.path(),
        &[
            "basic",
            "a.bas",
            "--machine",
            "sinclair-zx-spectrum",
            "-o",
            "a.tap",
        ],
    );
    assert_ne!(code, 0);
    assert!(err.contains("a.bas:2:"), "{err}");
    assert!(!dir.path().join("a.tap").exists());
}

#[test]
fn no_autorun_writes_line_32768() {
    let dir = TempDir::new("noauto");
    std::fs::write(dir.path().join("a.bas"), "  10 STOP\n").expect("write listing");
    let (code, _, err) = run_in(
        dir.path(),
        &[
            "basic",
            "a.bas",
            "--machine",
            "sinclair-zx-spectrum",
            "-o",
            "a.tap",
            "--no-autorun",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(tap_header(&dir.path().join("a.tap")).param1, 32768);
}

#[test]
fn name_defaults_to_ten_characters_of_the_stem_and_can_be_set() {
    let dir = TempDir::new("name");
    std::fs::write(dir.path().join("a.bas"), "  10 STOP\n").expect("write listing");
    let (code, _, err) = run_in(
        dir.path(),
        &[
            "basic",
            "a.bas",
            "--machine",
            "sinclair-zx-spectrum",
            "-o",
            "shadowkeep-unit-01.tap",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        tap_header(&dir.path().join("shadowkeep-unit-01.tap")).name,
        "shadowkeep"
    );
    let (code, _, err) = run_in(
        dir.path(),
        &[
            "basic",
            "a.bas",
            "--machine",
            "sinclair-zx-spectrum",
            "-o",
            "b.tap",
            "--name",
            "Game",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(tap_header(&dir.path().join("b.tap")).name, "Game");
}

#[test]
fn json_report_names_the_build() {
    let dir = TempDir::new("json");
    std::fs::write(dir.path().join("a.bas"), "10 PRINT 1\n20 GOTO 10\n").expect("write listing");
    let (code, out, err) = run_in(
        dir.path(),
        &[
            "basic",
            "a.bas",
            "--machine",
            "commodore-c64",
            "-o",
            "a.prg",
            "--format",
            "json",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let prg_len = std::fs::read(dir.path().join("a.prg"))
        .expect("read prg")
        .len();
    let expected = format!(
        "{{\"tool_version\":\"{}\",\"machine\":\"commodore-c64\",\"input\":\"a.bas\",\"output\":\"a.prg\",\"lines\":2,\"program_length\":{},\"autorun\":null}}\n",
        env!("CARGO_PKG_VERSION"),
        prg_len - 2
    );
    assert_eq!(out, expected);
}

#[test]
fn unknown_machine_and_missing_output_are_usage_errors() {
    let dir = TempDir::new("usage");
    std::fs::write(dir.path().join("a.bas"), "10 STOP\n").expect("write listing");
    let (code, _, _) = run_in(
        dir.path(),
        &["basic", "a.bas", "--machine", "bbc-micro", "-o", "a.prg"],
    );
    assert_eq!(code, 2);
    let (code, _, _) = run_in(
        dir.path(),
        &["basic", "a.bas", "--machine", "commodore-c64"],
    );
    assert_eq!(code, 2);
}

#[test]
fn non_ascii_names_become_question_marks_in_the_header() {
    let dir = TempDir::new("nonascii");
    std::fs::write(dir.path().join("a.bas"), "  10 STOP\n").expect("write listing");
    // Ten characters, but eleven bytes of UTF-8: the header must still hold
    // ten single-byte characters.
    let (code, _, err) = run_in(
        dir.path(),
        &[
            "basic",
            "a.bas",
            "--machine",
            "sinclair-zx-spectrum",
            "-o",
            "caf\u{e9}-menu-long.tap",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let tap = std::fs::read(dir.path().join("caf\u{e9}-menu-long.tap")).expect("read tap");
    let blocks = decode(&tap).expect("decode tap");
    assert_eq!(&blocks[0].data[1..11], b"caf?-menu-");
}

#[test]
fn lint_reports_findings_as_path_line_column_rule() {
    let dir = TempDir::new("lint");
    std::fs::write(dir.path().join("a.bas"), "  10 LET n = 1\n").expect("write listing");
    let (code, out, err) = run_in(
        dir.path(),
        &[
            "basic",
            "lint",
            "a.bas",
            "--machine",
            "sinclair-zx-spectrum",
        ],
    );
    assert_eq!(code, 1, "{err}");
    assert_eq!(
        out,
        "a.bas:1:11: stored-space: a space here is stored and listed; the Spectrum's own display spacing needs none\n\
         a.bas:1:13: stored-space: a space here is stored and listed; the Spectrum's own display spacing needs none\n"
    );
}

#[test]
fn lint_fix_rewrites_then_reports_what_remains() {
    let dir = TempDir::new("lintfix");
    std::fs::write(
        dir.path().join("a.bas"),
        "10 LET name$ = \"x\"\n20 PRINT name$\n",
    )
    .expect("write listing");
    let (code, out, err) = run_in(
        dir.path(),
        &[
            "basic",
            "lint",
            "a.bas",
            "--machine",
            "sinclair-zx-spectrum",
            "--fix",
        ],
    );
    assert_eq!(code, 1, "{err}");
    let fixed = std::fs::read_to_string(dir.path().join("a.bas")).expect("read listing");
    assert_eq!(fixed, "  10 LET name$=\"x\"\n  20 PRINT name$\n");
    // Only the rule --fix cannot mend is left.
    assert!(out.contains("a.bas:1:10: string-var-name:"), "{out}");
    assert!(!out.contains("stored-space"), "{out}");
    assert!(!out.contains("listing-form"), "{out}");
}

#[test]
fn lint_fix_leaves_a_canonical_file_untouched() {
    let dir = TempDir::new("lintclean");
    let path = dir.path().join("a.bas");
    let canonical = "  10 PRINT \"HELLO\"\n  20 GO TO 10\n";
    std::fs::write(&path, canonical).expect("write listing");
    let before = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .expect("mtime");
    // Make any rewrite visible in the modified time, whatever the filesystem's
    // timestamp resolution.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let (code, out, err) = run_in(
        dir.path(),
        &[
            "basic",
            "lint",
            "a.bas",
            "--machine",
            "sinclair-zx-spectrum",
            "--fix",
        ],
    );
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(out, "");
    let after = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .expect("mtime");
    assert_eq!(before, after);
    assert_eq!(
        std::fs::read_to_string(&path).expect("read listing"),
        canonical
    );
}

#[test]
fn lint_json_lists_every_finding() {
    let dir = TempDir::new("lintjson");
    std::fs::write(dir.path().join("a.bas"), "10 SCORE=1\n").expect("write listing");
    let (code, out, err) = run_in(
        dir.path(),
        &[
            "basic",
            "lint",
            "a.bas",
            "--machine",
            "commodore-c64",
            "--format",
            "json",
        ],
    );
    assert_eq!(code, 1, "{err}");
    assert!(out.starts_with("{\"tool_version\":"), "{out}");
    assert!(out.contains("\"machine\":\"commodore-c64\""), "{out}");
    assert!(
        out.contains("{\"path\":\"a.bas\",\"line\":1,\"column\":4,\"rule\":\"keyword-in-name\","),
        "{out}"
    );
}

#[test]
fn lint_usage_errors_exit_2() {
    let dir = TempDir::new("lintusage");
    let (code, _, _) = run_in(dir.path(), &["basic", "lint", "--machine", "commodore-c64"]);
    assert_eq!(code, 2);
    let (code, _, _) = run_in(dir.path(), &["basic", "lint", "a.bas"]);
    assert_eq!(code, 2);
}

#[test]
fn build_refuses_a_listing_that_fails_lint() {
    let dir = TempDir::new("buildlint");
    std::fs::write(dir.path().join("a.bas"), "10 PRINT CHR$(147)\n").expect("write listing");
    let (code, _, err) = run_in(
        dir.path(),
        &[
            "basic",
            "a.bas",
            "--machine",
            "sinclair-zx-spectrum",
            "-o",
            "a.tap",
        ],
    );
    assert_eq!(code, 3);
    assert!(
        err.contains("a.bas:1:1: listing-form: LIST shows `  10 PRINT CHR$ (147)`"),
        "{err}"
    );
    assert!(!dir.path().join("a.tap").exists());
}

#[test]
fn build_refuses_a_statement_that_does_not_start_with_a_keyword() {
    let dir = TempDir::new("buildstmt");
    std::fs::write(dir.path().join("a.bas"), "  10 PRINT 1\n  20 GOTO 10\n")
        .expect("write listing");
    let (code, _, err) = run_in(
        dir.path(),
        &[
            "basic",
            "a.bas",
            "--machine",
            "sinclair-zx-spectrum",
            "-o",
            "a.tap",
        ],
    );
    assert_eq!(code, 3);
    assert!(err.contains("a.bas:2:6: statement-keyword:"), "{err}");
    assert!(!err.contains(": listing-form:"), "{err}");
    assert!(!dir.path().join("a.tap").exists());
}

#[test]
fn a_vic_20_listing_goes_where_its_ram_puts_it() {
    let dir = TempDir::new("vic-20");
    std::fs::write(dir.path().join("a.bas"), "10 PRINT\n").expect("write listing");
    let run = |machine: &str, more: &[&str]| {
        let args = ["basic", "a.bas", "--force", "--machine", machine];
        run_in(dir.path(), &[&args[..], more].concat())
    };
    let vic = "commodore-vic-20";
    for (ram, start) in [(&[][..], [1, 0x10]), (&["--ram", "8k"], [1, 0x12])] {
        let (code, _, err) = run(vic, &[ram, &["-o", "a.prg"]].concat());
        assert_eq!(code, 0, "{err}");
        let prg = std::fs::read(dir.path().join("a.prg")).expect("read prg");
        assert_eq!(prg[..2], start);
        let (code, _, err) = run(vic, &[ram, &["-o", "a.tap"]].concat());
        assert_eq!(code, 0, "{err}");
    }
    assert_eq!(run(vic, &["--ram", "9k", "-o", "a.prg"]).0, 2);
    let (code, _, err) = run("commodore-c64", &["--ram", "8k", "-o", "a.prg"]);
    assert_eq!((code, err.contains("for the VIC-20")), (2, true), "{err}");
}
