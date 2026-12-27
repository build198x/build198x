//! The inverse CLI reads the same native images as the conversion preview.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use build198x::tiles::{NativeTiles, Output};

use super::{image_size, image_stem, install, png};
use crate::exit;

pub(super) const USAGE: &str = "build198x tiles decode --machine nintendo-nes|sega-master-system --chr <file> --palettes <file.pal>\n\
     \x20      [--screen <file.nam>]... [--blocks <file.blk>]...\n\
     \x20      [--block-size WxH] [--block-columns N] -o <dir> [--force]";

pub(super) fn usage() -> String {
    format!(
        "usage: {USAGE}\n\n\
         Read the .chr and .pal files that tiles writes. Write palettes.txt and PNGs.\n\
         Screens use their native nametables. Blocks take a logical size and column count.\n\
         Blocks default to 16x16 and one column. All block inputs share these settings.\n\
         Without maps, write the tiles as sheets: background.png and sprites.png for the NES,\n\
         or tiles.png for the Master System, where they share one set.\n\
         Use --force to replace existing files.\n\n{}",
        exit::POINTER
    )
}

struct Options<'a> {
    machine: &'a str,
    chr: &'a str,
    pal: &'a str,
    screens: Vec<&'a str>,
    blocks: Vec<&'a str>,
    size: (u32, u32),
    columns: u32,
    directory: &'a Path,
    force: bool,
}

fn parse(args: &[String]) -> Result<Options<'_>, String> {
    let (mut machine, mut chr, mut pal, mut size, mut columns, mut directory) =
        (None, None, None, None, None, None);
    let (mut screens, mut blocks) = (Vec::new(), Vec::new());
    let mut force = false;
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        if flag == "--force" {
            force = true;
            continue;
        }
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let slot = match flag {
            "--machine" => &mut machine,
            "--chr" => &mut chr,
            "--palettes" => &mut pal,
            "--block-size" => &mut size,
            "--block-columns" => &mut columns,
            "-o" => &mut directory,
            "--screen" => {
                screens.push(value);
                continue;
            }
            "--blocks" => {
                blocks.push(value);
                continue;
            }
            _ => return Err(format!("unknown decode argument {flag:?}")),
        };
        if slot.replace(value).is_some() {
            return Err(format!("{flag} may only be set once"));
        }
    }
    let machine = machine.ok_or("--machine is required")?;
    if !build198x::tiles::supports(machine) {
        return Err(format!("unsupported tile machine {machine:?}"));
    }
    if blocks.is_empty() && (size.is_some() || columns.is_some()) {
        return Err("block geometry requires --blocks".into());
    }
    let size = size.map_or(Ok((16, 16)), |value| image_size("--block-size", value))?;
    let columns = columns
        .map_or(Some(1), |value| {
            value.parse::<u32>().ok().filter(|&n| n > 0)
        })
        .ok_or("--block-columns needs a positive integer")?;
    Ok(Options {
        machine,
        chr: chr.ok_or("--chr is required")?,
        pal: pal.ok_or("--palettes is required")?,
        screens,
        blocks,
        size,
        columns,
        directory: Path::new(directory.ok_or("-o is required")?),
        force,
    })
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse(args).map_err(|error| (exit::USAGE, error))?;
    let inputs = [options.chr, options.pal]
        .into_iter()
        .chain(options.screens.iter().copied())
        .chain(options.blocks.iter().copied())
        .collect::<Vec<_>>();
    let read =
        |path: &str| fs::read(path).map_err(|error| (exit::INPUT, format!("{path}: {error}")));
    let chr = read(options.chr)?;
    let pal = read(options.pal)?;
    let decoded = NativeTiles::read(options.machine, &chr, &pal).map_err(|error| {
        let path = if error.source == ".chr" {
            options.chr
        } else {
            options.pal
        };
        (exit::INPUT, format!("{path}: {}", error.reason))
    })?;
    let mut files = vec![Output {
        name: "palettes.txt".into(),
        bytes: decoded.declarations().into_bytes(),
    }];
    let mut names = BTreeSet::new();
    for (paths, block) in [(&options.screens, false), (&options.blocks, true)] {
        for path in paths {
            let stem = image_stem(path).map_err(|error| (exit::USAGE, error))?;
            let name = format!("{stem}.png");
            if !names.insert(name.to_lowercase()) {
                return Err((exit::USAGE, format!("duplicate decoded output {name}")));
            }
            let bytes = read(path)?;
            let image = if block {
                decoded.blocks(path, &bytes, options.size, options.columns)
            } else {
                decoded.screen(path, &bytes)
            }
            .map_err(|error| (exit::INPUT, error.to_string()))?;
            files.push(Output {
                name,
                bytes: png(&image).map_err(|error| (exit::OUTPUT, error))?,
            });
        }
    }
    if names.is_empty() {
        let sheets: &[_] = if decoded.banks() == 1 {
            &[("tiles.png", 0)]
        } else {
            &[("background.png", 0), ("sprites.png", 1)]
        };
        for &(name, bank) in sheets {
            let image = decoded
                .patterns(bank)
                .map_err(|error| (exit::BUILD, error.to_string()))?;
            files.push(Output {
                name: name.into(),
                bytes: png(&image).map_err(|error| (exit::OUTPUT, error))?,
            });
        }
    }
    install(options.directory, &files, &inputs, options.force, None)
        .map_err(|error| (exit::OUTPUT, error))?;
    println!(
        "wrote {} decoded files to {}",
        files.len(),
        options.directory.display()
    );
    Ok(())
}
