use format198x_commodore_amiga_adf::{DD, Disk, Error, FileSystem, HD, Volume};
use std::path::PathBuf;
use std::process::{Command, Output};

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "build198x-adf-mutate-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir(&path).expect("create fixture directory");
        Self(path)
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_build198x-adf"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .expect("run standalone ADF CLI")
    }

    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.0.join(name)).expect("read disk")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn checksum_mutations_are_deterministic_and_isolate_the_named_fault() {
    for (tag, geometry, filesystem) in [("dd", DD, FileSystem::Ofs), ("hd", HD, FileSystem::Ffs)] {
        let f = Fixture::new(tag);
        let mut volume = Volume::new("Fixture", filesystem);
        volume.set_geometry(geometry);
        let source = volume.build().expect("source image");
        std::fs::write(f.0.join("source.adf"), &source).expect("write source");
        let valid = f.run(&["verify", "source.adf"]);
        assert!(valid.status.success(), "{valid:?}");

        for (name, fault, block, field) in [
            ("boot-checksum", "boot checksum", 0, 4),
            ("root-checksum", "root checksum", geometry.root_block(), 20),
        ] {
            let output = format!("{name}.adf");
            let mutation = f.run(&[
                "mutate",
                "source.adf",
                name,
                "-o",
                &output,
                "--format",
                "json",
            ]);
            assert!(mutation.status.success(), "{mutation:?}");
            let offset = block as usize * 512 + field;
            let receipt = String::from_utf8(mutation.stdout).expect("JSON receipt");
            for field in [
                format!("\"mutation\":\"{name}\""),
                format!("\"block\":{block}"),
                format!("\"byte_offset\":{offset}"),
                "\"path\":null".to_owned(),
                "\"checksum_repaired\":false".to_owned(),
                "\"source_sha256\":\"".to_owned(),
                "\"destination_sha256\":\"".to_owned(),
            ] {
                assert!(receipt.contains(&field), "missing {field}: {receipt}");
            }

            let mutant = f.read(&output);
            let mut expected = source.clone();
            expected[offset + 3] ^= 1;
            assert_eq!(mutant, expected);
            assert!(matches!(
                Disk::open(&mutant).expect("fixture opens").verify(),
                Err(Error::Corrupt { what }) if what == fault
            ));
            let repeat = format!("{name}-repeat.adf");
            let text = f.run(&["mutate", "source.adf", name, "-o", &repeat]);
            assert!(text.status.success(), "{text:?}");
            assert!(String::from_utf8_lossy(&text.stdout).contains(&format!("offset {offset}")));
            assert_eq!(f.read(&repeat), mutant);
        }
        assert_eq!(f.read("source.adf"), source);
    }
}

#[test]
fn mutation_refuses_existing_destinations_and_invalid_sources() {
    let f = Fixture::new("refuse");
    let source = Volume::new("Fixture", FileSystem::Ofs)
        .build()
        .expect("source image");
    std::fs::write(f.0.join("source.adf"), &source).expect("write source");
    std::fs::write(f.0.join("existing.adf"), b"keep").expect("write existing output");
    for existing in ["source.adf", "existing.adf"] {
        let output = f.run(&["mutate", "source.adf", "root-checksum", "-o", existing]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
    }
    assert_eq!(f.read("source.adf"), source);
    assert_eq!(f.read("existing.adf"), b"keep");

    let mut bad = source;
    bad[DD.root_block() as usize * 512 + 23] ^= 1;
    std::fs::write(f.0.join("bad.adf"), bad).expect("write corrupt source");
    let output = f.run(&["mutate", "bad.adf", "boot-checksum", "-o", "fixture.adf"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("source failed verification") && stderr.contains("root checksum"));
    assert!(!f.0.join("fixture.adf").exists());
    let bad_name = f.run(&["mutate", "source.adf", "unknown", "-o", "fixture.adf"]);
    assert_eq!(bad_name.status.code(), Some(2), "{bad_name:?}");
    assert!(!f.0.join("fixture.adf").exists());
}
