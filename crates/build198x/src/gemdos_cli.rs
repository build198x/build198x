//! `build198x gemdos`: an Atari ST disk that starts by itself.

use std::path::Path;
use std::process::ExitCode;

use build198x::gemdos::{Sides, build};

use crate::{
    AdfFormat, adf_take_format, basic_error_code, check_master_output, exit, json_escape,
    write_atomic,
};

const USAGE: &str = "build198x gemdos — master an Atari ST disk that starts by itself

usage:
  build198x gemdos --program <game.prg> -o <out.st> [options]

Put the disk in and turn the ST on, and TOS runs the program from the disk's
AUTO folder. It is a standard ST program, as `asm198x --tos` makes. Programs in
AUTO run before the desktop starts, so one that uses GEM's windows and menus
can't start this way.

options:
  --screen <picture>       loading screen: a DEGAS or NEOchrome picture in low or
                           medium resolution. A monochrome monitor skips it
  --sides 1|2              360 KB, or 720 KB for a double-sided drive (default: 1)
  --format text|json       report format (default: text)
  --force                  replace an existing output file";

pub(super) fn command(args: &[String]) -> ExitCode {
    match run(args) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err((message, code)) => {
            eprintln!("build198x gemdos: {message}");
            ExitCode::from(code)
        }
    }
}

fn run(args: &[String]) -> Result<String, (String, u8)> {
    let usage = |message: String| (message, exit::USAGE);
    let (format, args) = adf_take_format(args).map_err(usage)?;
    let (mut program, mut screen, mut sides, mut output) = (None, None, None, None);
    let mut force = false;
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        let target = match flag {
            "--help" | "-h" => return Ok(format!("{USAGE}\n\n{}", exit::POINTER)),
            "--force" => {
                force = true;
                continue;
            }
            "--program" => &mut program,
            "--screen" => &mut screen,
            "--sides" => &mut sides,
            "-o" | "--output" => &mut output,
            other => return Err(usage(format!("unknown argument `{other}`\n\n{USAGE}"))),
        };
        let Some(value) = args.next() else {
            return Err(usage(format!("{flag} needs a value")));
        };
        if target.replace(value).is_some() {
            return Err(usage(format!("{flag} given twice")));
        }
    }
    let (Some(program), Some(output)) = (program, output) else {
        return Err(usage(format!("--program and -o are required\n\n{USAGE}")));
    };
    let sides = match sides {
        None | Some("1") => Sides::One,
        Some("2") => Sides::Two,
        Some(_) => return Err(usage("--sides must be 1 or 2".to_owned())),
    };

    let out = Path::new(output);
    let inputs: Vec<&str> = std::iter::once(program).chain(screen).collect();
    check_master_output(out, "st", &inputs, force)
        .map_err(|(message, code)| (message.to_owned(), code))?;
    let read = |path: &str| {
        std::fs::read(path).map_err(|e| (format!("cannot read {path}: {e}"), exit::INPUT))
    };
    let picture = screen.map(read).transpose()?;
    let built = build(&read(program)?, picture.as_deref(), sides)
        .map_err(|e| (e.message, basic_error_code(e.kind)))?;
    write_atomic(out, &built.bytes).map_err(|e| (e, exit::OUTPUT))?;

    Ok(if format == AdfFormat::Json {
        let files: Vec<_> = (built.files.iter())
            .map(|(name, length)| {
                format!("{{\"name\":\"{}\",\"length\":{length}}}", json_escape(name))
            })
            .collect();
        format!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"atari-st\",\"format\":\"atari-st-st\",\"bytes\":{},\"files\":[{}]}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            built.bytes.len(),
            files.join(",")
        )
    } else {
        let files: Vec<_> = (built.files.iter())
            .map(|(name, length)| format!("{name} {length} bytes"))
            .collect();
        format!(
            "{output}: {} bytes; starts by itself; {}",
            built.bytes.len(),
            files.join(", ")
        )
    })
}
