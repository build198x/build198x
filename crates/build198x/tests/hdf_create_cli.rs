//! Exercise the installed CLI with the original Format198x qualification data.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use format198x_commodore_amiga_hdf::{IMAGE_SIZE, Volume};

const BIN: &str = env!("CARGO_BIN_EXE_build198x");
const TEXT: &[u8] = b"A deterministic Amiga HDF fixture.\n";
const CREATE: &[&str] = &[
    "qualify.hdf",
    "--label",
    "QUALIFY",
    "--add",
    "assets/nested=docs/nested",
    "--add",
    "assets/payload.bin=docs/payload.bin",
    "--mkdir",
    "empty",
];

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("build198x-hdf-{}-{tag}", std::process::id()));
        fs::create_dir(&path).expect("create scratch directory");
        Self(path)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(BIN);
        command.current_dir(&self.0).args(["hdf", "create"]);
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().expect("run hdf create")
    }

    fn put(&self, name: &str, bytes: &[u8]) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixtures");
        fs::write(path, bytes).expect("write fixture");
    }

    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).expect("read CLI output")
    }

    fn assert_no_temporary_files(&self) {
        assert!(
            fs::read_dir(&self.0)
                .expect("read scratch directory")
                .all(|entry| !entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .contains(".tmp.")),
            "an output temporary file was left behind"
        );
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn masters_the_reference_fixture_and_reproduces_its_bytes() {
    let scratch = Scratch::new("fixture");
    let payload: Vec<u8> = (0..40_001)
        .map(|i| ((i * 73 + (i >> 8)) & 255) as u8)
        .collect();
    scratch.put("assets/payload.bin", &payload);
    scratch.put("assets/nested/hello.txt", TEXT);
    let result = scratch.run(CREATE);
    assert!(result.status.success(), "{result:?}");

    let mut expected = Volume::new("QUALIFY");
    expected
        .add_file("docs/nested/hello.txt", TEXT)
        .expect("add text fixture");
    expected
        .add_file("docs/payload.bin", &payload)
        .expect("add multi-block fixture");
    expected
        .add_dir("empty")
        .expect("add empty fixture directory");
    let first = scratch.read("qualify.hdf");
    assert_eq!(
        first,
        expected.build().expect("master the same fixture directly")
    );
    assert_eq!(first.len(), IMAGE_SIZE);

    // Recreate the host files in reverse order with a different host tree and
    // write to a different destination. The explicit guest paths set the order.
    scratch.put("second/nested/hello.txt", TEXT);
    scratch.put("second/payload.bin", &payload);
    fs::OpenOptions::new()
        .write(true)
        .open(scratch.0.join("second/payload.bin"))
        .expect("open the second payload")
        .set_modified(std::time::UNIX_EPOCH)
        .expect("give the second copy a different timestamp");
    let result = scratch.run(&[
        "again.hdf",
        "--format",
        "json",
        "--label",
        "QUALIFY",
        "--add",
        "second/nested=docs/nested",
        "--add",
        "second/payload.bin=docs/",
        "--mkdir",
        "empty",
    ]);
    assert!(result.status.success(), "{result:?}");
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("\"filesystem\":\"ffs\""), "{stdout}");
    assert_eq!(scratch.read("again.hdf"), first);
}

#[test]
fn host_directory_enumeration_uses_name_order() {
    let scratch = Scratch::new("sorted");
    for file in ["first/z", "first/a", "second/a", "second/z"] {
        scratch.put(file, b"sorted");
    }
    for (input, output) in [("first=docs", "left.hdf"), ("second=docs", "right.hdf")] {
        let result = scratch.run(&[output, "--label", "Sorted", "--add", input]);
        assert!(result.status.success(), "{result:?}");
    }
    let mut expected = Volume::new("Sorted");
    expected.add_file("docs/a", b"sorted").expect("add a");
    expected.add_file("docs/z", b"sorted").expect("add z");
    let left = scratch.read("left.hdf");
    assert_eq!(left, expected.build().expect("master sorted entries"));
    assert_eq!(scratch.read("right.hdf"), left);
}

#[test]
fn protects_existing_images_and_leaves_no_partial_output() {
    let scratch = Scratch::new("output");
    scratch.put("existing.hdf", b"keep me");
    scratch.put("source.bin", b"source bytes");
    scratch.put("huge.bin", &vec![0x6a; IMAGE_SIZE - 1]);

    let result = scratch.run(&["existing.hdf", "--add", "source.bin"]);
    assert_eq!(result.status.code(), Some(5), "{result:?}");
    for path in ["existing.hdf", "absent.hdf"] {
        let result = scratch.run(&[path, "--force", "--add", "huge.bin"]);
        assert_eq!(result.status.code(), Some(4), "{result:?}");
    }
    assert_eq!(scratch.read("existing.hdf"), b"keep me");
    assert!(!scratch.0.join("absent.hdf").exists());

    let result = scratch.run(&["source.bin", "--force", "--add", "source.bin"]);
    assert_eq!(result.status.code(), Some(5), "{result:?}");
    assert_eq!(scratch.read("source.bin"), b"source bytes");
    scratch.put("assets/input.txt", b"input");
    let result = scratch.run(&["assets/out.hdf", "--force", "--add", "assets"]);
    assert_eq!(result.status.code(), Some(5), "{result:?}");
    assert!(!scratch.0.join("assets/out.hdf").exists());

    let result = scratch.run(&["existing.hdf", "--force", "--add", "source.bin"]);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(scratch.read("existing.hdf").len(), IMAGE_SIZE);

    let result = scratch.run(&["assets", "--force", "--add", "source.bin"]);
    assert_eq!(result.status.code(), Some(5), "{result:?}");
    assert_eq!(scratch.read("assets/input.txt"), b"input");
    scratch.assert_no_temporary_files();
}

#[test]
fn rejects_paths_labels_conflicts_and_unreadable_inputs() {
    let scratch = Scratch::new("validation");
    scratch.put("source.bin", b"original");
    for (flags, code) in [
        (vec!["--label", "bad:label"], 2),
        (vec!["--add", "source.bin=dir/../file"], 2),
        (
            vec![
                "--add",
                "source.bin=Docs/File",
                "--add",
                "source.bin=docs/file",
            ],
            2,
        ),
        (vec!["--mkdir", "file", "--add", "source.bin=File"], 2),
        (vec!["--add", "missing.bin"], 3),
    ] {
        let result = scratch
            .command()
            .arg("absent.hdf")
            .args(flags)
            .output()
            .expect("run invalid create");
        assert_eq!(result.status.code(), Some(code), "{result:?}");
        assert!(!scratch.0.join("absent.hdf").exists());
    }
    scratch.assert_no_temporary_files();
}

#[test]
fn competing_creates_publish_one_complete_image() {
    let scratch = Scratch::new("race");
    scratch.put("source.bin", &vec![7; 300_000]);
    let spawn = |label| {
        scratch
            .command()
            .args(["race.hdf", "--label", label, "--add", "source.bin"])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("spawn competing create")
    };
    let first = spawn("First");
    let second = spawn("Second");
    let first = first.wait_with_output().expect("first exit status");
    let second = second.wait_with_output().expect("second exit status");
    assert!(
        matches!(
            (first.status.code(), second.status.code()),
            (Some(0), Some(5)) | (Some(5), Some(0))
        ),
        "{first:?}, {second:?}"
    );
    let winner = if first.status.success() {
        "First"
    } else {
        "Second"
    };
    let mut expected = Volume::new(winner);
    expected
        .add_file("source.bin", &scratch.read("source.bin"))
        .expect("add file");
    assert_eq!(
        scratch.read("race.hdf"),
        expected.build().expect("complete image")
    );
    scratch.assert_no_temporary_files();
}
