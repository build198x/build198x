//! `build198x crt`: a C64 cartridge that starts at power-on.

use std::path::Path;
use std::process::ExitCode;

use build198x::crt::{NAME_LENGTH, build};

use crate::d64_cli::{check_load_address, split_load_address};
use crate::{
    AdfFormat, adf_take_format, basic_error_code, check_master_output, exit, json_escape,
    write_atomic,
};

const USAGE: &str = "build198x crt — master a C64 cartridge that starts at power-on

usage:
  build198x crt --code <game.prg> -o <out.crt> [options]
  build198x crt --code <game.bin> --load-address <decimal> -o <out.crt> [options]

The cartridge is a plain 8K or 16K one, whichever the program needs. The
program runs from the cartridge's ROM, so it must be assembled to lie within
32800-49151 ($8020-$BFFF), and up to 40959 ($9FFF) for 8K. In a 16K cartridge
the ROM replaces BASIC.

The tool adds a header and a start-up that sets the machine up as the C64 does
at power-on. A program that loads at 32768 ($8000) and has its own CBM80 header
is used as it is.

options:
  --load-address <decimal> where a raw file loads; a .prg says so itself
  --entry <decimal>        address the program starts at (default: the load
                           address)
  --name <name>            the name stored in the file, up to 32 characters
                           (default: the output file's stem)
  --format text|json       report format (default: text)
  --force                  replace an existing output file";

pub(super) fn command(args: &[String]) -> ExitCode {
    match run(args) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err((message, code)) => {
            eprintln!("build198x crt: {message}");
            ExitCode::from(code)
        }
    }
}

fn run(args: &[String]) -> Result<String, (String, u8)> {
    let usage = |message: String| (message, exit::USAGE);
    let (format, args) = adf_take_format(args).map_err(usage)?;
    let (mut code, mut load, mut entry, mut output, mut name) = (None, None, None, None, None);
    let mut force = false;
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        let target = match flag {
            "--help" | "-h" => return Ok(format!("{USAGE}\n\n{}", exit::POINTER)),
            "--force" => {
                force = true;
                continue;
            }
            "--code" => &mut code,
            "--load-address" => &mut load,
            "--entry" => &mut entry,
            "-o" | "--output" => &mut output,
            "--name" => &mut name,
            other => return Err(usage(format!("unknown argument `{other}`\n\n{USAGE}"))),
        };
        let Some(value) = args.next() else {
            return Err(usage(format!("{flag} needs a value")));
        };
        if target.replace(value).is_some() {
            return Err(usage(format!("{flag} given twice")));
        }
    }
    let (Some(code), Some(output)) = (code, output) else {
        return Err(usage(format!("--code and -o are required\n\n{USAGE}")));
    };
    let address = |flag: &str, value: Option<&str>| {
        (value.map(str::parse::<u16>).transpose())
            .map_err(|_| usage(format!("{flag} must be decimal 0..65535")))
    };
    let load = address("--load-address", load)?;
    let entry = address("--entry", entry)?;
    check_load_address(code, load).map_err(|m| usage(m.to_owned()))?;
    let out = Path::new(output);
    check_master_output(out, "crt", &[code], force)
        .map_err(|(message, code)| (message.to_owned(), code))?;
    let payload =
        std::fs::read(code).map_err(|e| (format!("cannot read {code}: {e}"), exit::INPUT))?;
    let (load_address, program) = split_load_address(code, &payload, load)?;
    // A name taken from the file is made to fit; one asked for is not.
    let stem: String = (out.file_stem())
        .map(|s| {
            s.to_string_lossy()
                .chars()
                .take(NAME_LENGTH)
                .collect::<String>()
        })
        .unwrap_or_default()
        .replace(|c: char| !(' '..='~').contains(&c), "?");
    let built = build(program, load_address, entry, name.unwrap_or(stem.trim()))
        .map_err(|e| (e.message, basic_error_code(e.kind)))?;
    write_atomic(out, &built.bytes).map_err(|e| (e, exit::OUTPUT))?;

    let kilobytes = built.rom_size / 1024;
    Ok(if format == AdfFormat::Json {
        let entry = (built.entry).map_or_else(|| "null".to_owned(), |entry| entry.to_string());
        format!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"commodore-c64\",\"format\":\"commodore-c64-crt\",\"bytes\":{},\"rom_size\":{},\"code_length\":{},\"load_address\":{load_address},\"entry\":{entry}}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            built.bytes.len(),
            built.rom_size,
            program.len(),
        )
    } else {
        let start = (built.entry).map_or_else(
            || "started by its own header".to_owned(),
            |entry| format!("started at {entry}"),
        );
        format!(
            "{output}: {} bytes; {kilobytes}K cartridge; CODE {} bytes at {load_address}, {start}",
            built.bytes.len(),
            program.len(),
        )
    })
}
