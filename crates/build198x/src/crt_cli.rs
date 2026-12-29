//! `build198x crt`: a C64, VIC-20, MSX, Master System or Mega Drive cartridge
//! that starts at power-on.

use std::path::Path;
use std::process::ExitCode;

use build198x::crt::{
    NAME_LENGTH, VicFormat, build, build_msx, build_msx_basic, build_sega_master_system,
    build_sega_mega_drive, build_vic_20,
};

use crate::d64_cli::{check_load_address, split_load_address};
use crate::{
    AdfFormat, adf_take_format, basic_error_code, check_master_output, exit, json_escape,
    write_atomic,
};

const USAGE: &str = "build198x crt — master a cartridge that starts at power-on, for a C64, VIC-20,
MSX, Master System or Mega Drive

usage:
  build198x crt --code <game.prg> -o <out.crt> [options]
  build198x crt --code <game.bin> --load-address <decimal> -o <out.crt> [options]
  build198x crt --machine microsoft-msx1 --basic <listing.bas> -o <out.rom> [options]
  build198x crt --machine sega-master-system --code <game.bin> -o <out.sms> [options]
  build198x crt --machine sega-mega-drive --code <game.bin> -o <out.md> [options]

The cartridge is a plain 8K or 16K one, whichever the program needs. The
program runs from the cartridge's ROM, so it must be assembled to lie within
32800-49151 ($8020-$BFFF), and up to 40959 ($9FFF) for 8K. In a 16K cartridge
the ROM replaces BASIC.

The tool adds a header and a start-up that sets the machine up as the C64 does
at power-on. A program that loads at 32768 ($8000) and has its own CBM80 header
is used as it is.

For a VIC-20, give --machine commodore-vic-20. The cartridge is 8K, and the
program must lie within 40992-49151 ($A020-$BFFF), or start at 40960 ($A000)
with its own A0CBM header. An output named .a0 or .rom is the ROM alone, for
MAME or an EPROM.

For an MSX, give --machine microsoft-msx1 and an output named .rom. The
cartridge is 16K or 32K, whichever the program needs, and the program must lie
within 16448-49151 ($4040-$BFFF), or start at 16384 ($4000) with its own AB
header. With --basic instead, the MSX runs a BASIC listing from the cartridge.

For a Master System, give --machine sega-master-system and an output named
.sms. The console starts the program at address 0, so the file is the ROM from
there, up to 512K. The tool pads it to 32K, 64K, 128K, 256K or 512K and writes
the header that the console's start-up ROM checks at 32752 ($7FF0). Leave those
16 bytes blank, or put a TMR SEGA header there with your product code.

For a Mega Drive, give --machine sega-mega-drive and an output named .md or
.bin. The file is the ROM from address 0, up to 4 MB, and starts with the
68000's vectors. Put Sega's header at 256-511 ($100-$1FF) with your title and
other details. The tool pads the ROM and fills in its addresses and checksum.

options:
  --machine <id>           commodore-c64 (default), commodore-vic-20,
                           microsoft-msx1, sega-master-system or
                           sega-mega-drive
  --load-address <decimal> where a raw file loads; a .prg says so itself
  --entry <decimal>        address the program starts at (default: the load
                           address)
  --name <name>            the name stored in the file, up to 32 characters
                           (default: the output file's stem); a .rom has none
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
    let (mut machine, mut basic, mut force) = (None, None, false);
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        let target = match flag {
            "--help" | "-h" => return Ok(format!("{USAGE}\n\n{}", exit::POINTER)),
            "--force" => {
                force = true;
                continue;
            }
            "--machine" => &mut machine,
            "--code" => &mut code,
            "--basic" => &mut basic,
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
    let Some(output) = output else {
        return Err(usage(format!("-o is required\n\n{USAGE}")));
    };
    let machine = machine.unwrap_or("commodore-c64");
    let vic_20 = match machine {
        "commodore-c64" => false,
        "commodore-vic-20" => true,
        "microsoft-msx1" => {
            if name.is_some() {
                return Err(usage(
                    "--name goes in a .crt; an MSX .rom has none".to_owned(),
                ));
            }
            return msx(code, basic, (load, entry), output, force, format);
        }
        "sega-master-system" | "sega-mega-drive" => {
            if name.is_some() || basic.is_some() || load.is_some() || entry.is_some() {
                return Err(usage(
                    "a Sega cartridge takes only --code: the program starts at address 0"
                        .to_owned(),
                ));
            }
            return sega(machine, code, output, force, format);
        }
        other => {
            return Err(usage(format!(
                "unknown machine `{other}` (use commodore-c64, commodore-vic-20, microsoft-msx1, sega-master-system or sega-mega-drive)"
            )));
        }
    };
    if basic.is_some() {
        return Err(usage(
            "--basic is for the MSX, which runs BASIC from a cartridge".to_owned(),
        ));
    }
    let Some(code) = code else {
        return Err(usage(format!("--code is required\n\n{USAGE}")));
    };
    let load = address("--load-address", load)?;
    let entry = address("--entry", entry)?;
    check_load_address(code, load).map_err(|m| usage(m.to_owned()))?;
    let out = Path::new(output);
    let extension = (out.extension().and_then(|e| e.to_str()))
        .map(str::to_ascii_lowercase)
        .filter(|e| vic_20 && (e == "a0" || e == "rom"));
    let vic_format = if extension.is_some() {
        VicFormat::Rom
    } else {
        VicFormat::Crt
    };
    if vic_format == VicFormat::Rom && name.is_some() {
        return Err(usage(
            "--name goes in a .crt; a ROM alone has none".to_owned(),
        ));
    }
    check_master_output(out, extension.as_deref().unwrap_or("crt"), &[code], force)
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
    let name = name.unwrap_or(stem.trim());
    let built = if vic_20 {
        build_vic_20(program, load_address, entry, name, vic_format)
    } else {
        build(program, load_address, entry, name)
    };
    let built = built.map_err(|e| (e.message, basic_error_code(e.kind)))?;
    write_atomic(out, &built.bytes).map_err(|e| (e, exit::OUTPUT))?;

    let kilobytes = built.rom_size / 1024;
    let stored = match (vic_20, vic_format) {
        (false, _) => "commodore-c64-crt",
        (true, VicFormat::Crt) => "commodore-vic-20-crt",
        (true, VicFormat::Rom) => "rom",
    };
    Ok(if format == AdfFormat::Json {
        let entry = (built.entry).map_or_else(|| "null".to_owned(), |entry| entry.to_string());
        format!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"{machine}\",\"format\":\"{stored}\",\"bytes\":{},\"rom_size\":{},\"code_length\":{},\"load_address\":{load_address},\"entry\":{entry}}}",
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

fn address(flag: &str, value: Option<&str>) -> Result<Option<u16>, (String, u8)> {
    (value.map(str::parse::<u16>).transpose())
        .map_err(|_| (format!("{flag} must be decimal 0..65535"), exit::USAGE))
}

/// A Master System or Mega Drive one: a ROM from address 0, with its header
/// filled in.
fn sega(
    machine: &str,
    code: Option<&str>,
    output: &str,
    force: bool,
    format: AdfFormat,
) -> Result<String, (String, u8)> {
    let Some(source) = code else {
        return Err((format!("--code is required\n\n{USAGE}"), exit::USAGE));
    };
    let out = Path::new(output);
    let mega_drive = machine == "sega-mega-drive";
    let extension = match out.extension().and_then(|e| e.to_str()) {
        _ if !mega_drive => "sms",
        Some(e) if e.eq_ignore_ascii_case("bin") => "bin",
        _ => "md",
    };
    check_master_output(out, extension, &[source], force)
        .map_err(|(message, code)| (message.to_owned(), code))?;
    let program =
        std::fs::read(source).map_err(|e| (format!("cannot read {source}: {e}"), exit::INPUT))?;
    let built = if mega_drive {
        build_sega_mega_drive(&program)
    } else {
        build_sega_master_system(&program)
    };
    let built = built.map_err(|e| (e.message, basic_error_code(e.kind)))?;
    // The Mega Drive starts at the address in its second vector.
    let entry = (built.entry).map_or_else(|| "null".to_owned(), |entry| entry.to_string());
    write_atomic(out, &built.bytes).map_err(|e| (e, exit::OUTPUT))?;
    Ok(if format == AdfFormat::Json {
        format!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"{machine}\",\"format\":\"rom\",\"bytes\":{},\"rom_size\":{},\"code_length\":{},\"entry\":{entry}}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            built.bytes.len(),
            built.rom_size,
            program.len(),
        )
    } else {
        format!(
            "{output}: {}K cartridge; CODE {} bytes",
            built.rom_size / 1024,
            program.len()
        )
    })
}

/// The MSX half: the ROM of a cartridge, from a program or a BASIC listing.
fn msx(
    code: Option<&str>,
    basic: Option<&str>,
    (load, entry): (Option<&str>, Option<&str>),
    output: &str,
    force: bool,
    format: AdfFormat,
) -> Result<String, (String, u8)> {
    let usage = |message: &str| (message.to_owned(), exit::USAGE);
    let source = match (code, basic) {
        (Some(path), None) => path,
        (None, Some(_)) if load.is_some() || entry.is_some() => {
            return Err(usage(
                "--load-address and --entry go with --code, not --basic",
            ));
        }
        (None, Some(path)) => path,
        _ => return Err(usage("give --code or --basic")),
    };
    let load = address("--load-address", load)?;
    let entry = address("--entry", entry)?;
    if code.is_some() {
        check_load_address(source, load).map_err(usage)?;
    }
    let out = Path::new(output);
    check_master_output(out, "rom", &[source], force)
        .map_err(|(message, code)| (message.to_owned(), code))?;
    let payload =
        std::fs::read(source).map_err(|e| (format!("cannot read {source}: {e}"), exit::INPUT))?;
    let (built, what) = if basic.is_some() {
        let listing = String::from_utf8(payload)
            .map_err(|_| (format!("{source} is not UTF-8 text"), exit::INPUT))?;
        (build_msx_basic(&listing), "BASIC".to_owned())
    } else {
        let (load_address, program) = split_load_address(source, &payload, load)?;
        let what = format!("CODE {} bytes at {load_address}", program.len());
        (build_msx(program, load_address, entry), what)
    };
    let built = built.map_err(|e| {
        let line = if e.line > 0 {
            format!("{source}:{}: ", e.line)
        } else {
            String::new()
        };
        (format!("{line}{}", e.message), basic_error_code(e.kind))
    })?;
    write_atomic(out, &built.bytes).map_err(|e| (e, exit::OUTPUT))?;
    Ok(if format == AdfFormat::Json {
        let entry = (built.entry).map_or_else(|| "null".to_owned(), |entry| entry.to_string());
        format!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"microsoft-msx1\",\"format\":\"rom\",\"bytes\":{},\"rom_size\":{},\"entry\":{entry}}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            built.bytes.len(),
            built.rom_size,
        )
    } else {
        format!("{output}: {}K cartridge; {what}", built.rom_size / 1024)
    })
}
