//! `build198x adf --screen`: a picture made by `build198x image` runs first, and every
//! refusal leaves an existing disk untouched.

use format198x_commodore_amiga_adf::Disk;
use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("build198x-adf-screen-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("unique fixture directory");
        std::fs::write(path.join("game"), b"hunk").expect("program");
        image::RgbImage::from_fn(320, 256, |x, y| image::Rgb([x as u8, y as u8, 0x80]))
            .save(path.join("art.png"))
            .expect("art");
        let f = Self(path);
        let out = f.run("image art.png --machine commodore-amiga-ocs --format ilbm -o art.iff");
        assert!(out.status.success(), "{}", text(&out.stderr));
        f
    }
    fn run(&self, args: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_build198x"))
            .current_dir(&self.0)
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
fn the_picture_runs_before_the_program() {
    let f = Fixture::new("order");
    let out = f.run("adf game --screen art.iff -o out.adf");
    assert!(out.status.success(), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    assert!(report.contains("after title (51604 bytes)"), "{report}");
    let bytes = f.read("out.adf");
    let disk = Disk::open(&bytes).expect("an Amiga disk");
    assert_eq!(disk.read("s/startup-sequence").unwrap(), b"title\ngame\n");
    assert_eq!(disk.read("title").unwrap().len(), 51_604);
    assert_eq!(disk.read("game").unwrap(), b"hunk");

    let out = f.run("adf game --name Title --screen art.iff --format json -o two.adf");
    let report = text(&out.stdout);
    assert!(
        report.contains("\"exe_bytes\":4,\"screen_file\":\"picture\",\"screen_bytes\":51604}"),
        "{report}"
    );
    let bytes = f.read("two.adf");
    let disk = Disk::open(&bytes).expect("an Amiga disk");
    assert_eq!(
        disk.read("s/startup-sequence").unwrap(),
        b"picture\nTitle\n"
    );
}

#[test]
fn refusals_leave_an_existing_disk_alone() {
    let f = Fixture::new("refusals");
    std::fs::write(f.0.join("out.adf"), "keep").expect("sentinel");
    for (args, code) in [
        ("adf game --screen art.iff -o out.adf", 5),
        ("adf game --screen art.png -o out.adf --force", 3),
        ("adf game --screen none.iff -o out.adf --force", 3),
        ("adf game -o out.adf --force --screen", 2),
        ("adf game --screen art.iff -o art.iff --force", 5),
    ] {
        let out = f.run(args);
        assert_eq!(
            out.status.code(),
            Some(code),
            "{args}: {}",
            text(&out.stderr)
        );
    }
    assert_eq!(f.read("out.adf"), b"keep");
}
