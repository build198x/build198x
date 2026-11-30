use format198x_commodore_amiga_adf::{DD, Disk, Error, FileSystem, HD, Problem, Volume};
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

/// A DD/OFS and an HD/FFS source, each holding `docs/note.txt` plus `filean`
/// and `fileba`, which share root hash bucket 33 (`fileba` is last in it).
fn sources() -> Vec<(&'static str, Vec<u8>)> {
    [("dd", DD, FileSystem::Ofs), ("hd", HD, FileSystem::Ffs)]
        .into_iter()
        .map(|(tag, geometry, filesystem)| {
            let mut volume = Volume::new("Fixture", filesystem);
            volume.set_geometry(geometry);
            volume.add_dir("docs").expect("add directory");
            volume
                .add_file("docs/note.txt", b"hello amiga\n")
                .expect("add file");
            for name in ["filean", "fileba"] {
                volume.add_file(name, b"collide\n").expect("add file");
            }
            (tag, volume.build().expect("source image"))
        })
        .collect()
}

/// Byte offsets where two equal-length images differ.
fn differing(a: &[u8], b: &[u8]) -> Vec<usize> {
    a.iter()
        .zip(b)
        .enumerate()
        .filter_map(|(at, (x, y))| (x != y).then_some(at))
        .collect()
}

#[test]
fn bitmap_checksum_breaks_only_the_bitmap_checksum() {
    for (tag, source) in sources() {
        let f = Fixture::new(&format!("bitmap-checksum-{tag}"));
        std::fs::write(f.0.join("source.adf"), &source).expect("write source");
        let bitmap = Disk::open(&source)
            .and_then(|disk| disk.volume_provenance())
            .expect("provenance")
            .bitmap_blocks[0];
        let run = f.run(&["mutate", "source.adf", "bitmap-checksum", "-o", "out.adf"]);
        assert!(run.status.success(), "{run:?}");

        let mutant = f.read("out.adf");
        let offset = bitmap as usize * 512;
        assert_eq!(differing(&source, &mutant), vec![offset + 3]);
        let disk = Disk::open(&mutant).expect("fixture opens");
        assert!(matches!(
            disk.verify(),
            Err(Error::Corrupt {
                what: "bitmap checksum"
            })
        ));
        assert!(matches!(
            disk.check().problems.as_slice(),
            [Problem::Checksum { block, what: "bitmap", .. }] if *block == bitmap
        ));
    }
}

#[test]
fn bitmap_free_frees_exactly_the_selected_header_block() {
    for (tag, source) in sources() {
        let f = Fixture::new(&format!("bitmap-free-{tag}"));
        std::fs::write(f.0.join("source.adf"), &source).expect("write source");
        let disk = Disk::open(&source).expect("source opens");
        let bitmap = disk.volume_provenance().expect("provenance").bitmap_blocks[0];
        for path in ["docs/note.txt", "docs"] {
            let header = disk
                .inspect(path)
                .expect("path exists")
                .components
                .last()
                .expect("a component")
                .header_block;
            let output = format!("{}.adf", path.replace('/', "-"));
            let run = f.run(&[
                "mutate",
                "source.adf",
                "bitmap-free",
                "--path",
                path,
                "-o",
                &output,
                "--format",
                "json",
            ]);
            assert!(run.status.success(), "{run:?}");
            let receipt = String::from_utf8(run.stdout).expect("JSON receipt");
            for field in [
                format!("\"path\":\"{path}\""),
                format!("\"block\":{bitmap}"),
                "\"checksum_repaired\":true".to_owned(),
            ] {
                assert!(receipt.contains(&field), "missing {field}: {receipt}");
            }

            let mutant = f.read(&output);
            // One allocation longword and the bitmap checksum, nothing else.
            let changed = differing(&source, &mutant);
            assert!(!changed.is_empty() && changed.len() <= 8, "{changed:?}");
            let block_start = bitmap as usize * 512;
            assert!(
                changed
                    .iter()
                    .all(|&at| (block_start..block_start + 512).contains(&at))
            );
            let fixture = Disk::open(&mutant).expect("fixture opens");
            assert!(matches!(
                fixture.verify(),
                Err(Error::Corrupt {
                    what: "filesystem structure"
                })
            ));
            assert_eq!(
                fixture.check().problems,
                vec![Problem::AllocatedButFree { block: header }]
            );
        }
    }
}

#[test]
fn path_selectors_are_required_where_needed_and_refused_elsewhere() {
    let f = Fixture::new("selectors");
    let (_, source) = sources().remove(0);
    std::fs::write(f.0.join("source.adf"), &source).expect("write source");
    for (args, code) in [
        (vec!["bitmap-free"], 2),
        (vec!["bitmap-checksum", "--path", "docs"], 2),
        (vec!["bitmap-free", "--path", "missing"], 1),
    ] {
        let mut full = vec!["mutate", "source.adf"];
        full.extend(args);
        full.extend(["-o", "fixture.adf"]);
        let output = f.run(&full);
        assert_eq!(output.status.code(), Some(code), "{full:?}: {output:?}");
        assert!(!f.0.join("fixture.adf").exists());
    }
    assert_eq!(f.read("source.adf"), source);
}

fn header_of(source: &[u8], path: &str) -> u32 {
    Disk::open(source)
        .expect("source opens")
        .inspect(path)
        .expect("path exists")
        .components
        .last()
        .expect("a component")
        .header_block
}

#[test]
fn directory_mutations_damage_only_the_selected_header() {
    for (tag, source) in sources() {
        let f = Fixture::new(&format!("directory-{tag}"));
        std::fs::write(f.0.join("source.adf"), &source).expect("write source");
        let blocks = (source.len() / 512) as u32;
        for path in ["docs/note.txt", "docs", "fileba"] {
            let header = header_of(&source, path);
            for (name, reason, repaired) in [
                ("header-checksum", "header checksum", false),
                ("hash-chain-loop", "directory cycle", true),
                ("hash-chain-range", "block pointer out of range", true),
            ] {
                let output = format!("{name}-{}.adf", path.replace('/', "-"));
                let run = f.run(&[
                    "mutate",
                    "source.adf",
                    name,
                    "--path",
                    path,
                    "-o",
                    &output,
                    "--format",
                    "json",
                ]);
                assert!(run.status.success(), "{name} {path}: {run:?}");
                let receipt = String::from_utf8(run.stdout).expect("JSON receipt");
                for field in [
                    format!("\"block\":{header}"),
                    format!("\"checksum_repaired\":{repaired}"),
                ] {
                    assert!(receipt.contains(&field), "missing {field}: {receipt}");
                }

                let mutant = f.read(&output);
                let start = header as usize * 512;
                let changed = differing(&source, &mutant);
                assert!(!changed.is_empty(), "{name} {path}");
                assert!(
                    changed.iter().all(|&at| (start..start + 512).contains(&at)),
                    "{name} {path} changed {changed:?}"
                );
                let fixture = Disk::open(&mutant).expect("fixture opens");
                assert!(
                    matches!(fixture.verify(), Err(Error::Corrupt { what }) if what == reason),
                    "{name} {path}"
                );
                let problems = fixture.check().problems;
                let expected = match name {
                    "header-checksum" => matches!(
                        problems.as_slice(),
                        [Problem::Checksum { block, what: "header", .. }] if *block == header
                    ),
                    "hash-chain-loop" => {
                        problems
                            == vec![Problem::Cycle {
                                block: header,
                                what: "directory",
                            }]
                    }
                    _ => matches!(
                        problems.as_slice(),
                        [Problem::BlockOutOfRange { block, what: "hash chain", .. }]
                            if *block == blocks
                    ),
                };
                assert!(expected, "{name} {path}: {problems:?}");
            }
        }
    }
}

#[test]
fn hash_chain_mutations_refuse_the_root_and_inner_chain_entries() {
    let f = Fixture::new("chain-refusals");
    let (_, source) = sources().remove(0);
    std::fs::write(f.0.join("source.adf"), &source).expect("write source");
    for (name, path, reason) in [
        ("hash-chain-loop", "/", "not the root"),
        (
            "hash-chain-range",
            "filean",
            "select the last entry in that chain",
        ),
        (
            "hash-chain-loop",
            "filean",
            "select the last entry in that chain",
        ),
    ] {
        let output = f.run(&[
            "mutate",
            "source.adf",
            name,
            "--path",
            path,
            "-o",
            "out.adf",
        ]);
        assert_eq!(output.status.code(), Some(1), "{name} {path}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(reason),
            "{output:?}"
        );
        assert!(!f.0.join("out.adf").exists());
    }
}
