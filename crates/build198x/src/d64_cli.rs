//! `build198x d64`: a C64 or VIC-20 disk that `LOAD"*",8` and `RUN` start.

use std::path::Path;
use std::process::ExitCode;

use build198x::c64::{Program, Screen};
use build198x::d64::{DEFAULT_NAME, build, build_vic_20};

use crate::{
    AdfFormat, adf_take_format, basic_error_code, check_master_output, exit, json_escape,
    vic_20_memory, write_atomic,
};

const USAGE: &str = "build198x d64 — master a C64 or VIC-20 disk that LOAD\"*\",8 and RUN start

usage:
  build198x d64 --code <game.prg> -o <out.d64> [options]
  build198x d64 --code <game.bin> --load-address <decimal> -o <out.d64> [options]
  build198x d64 --basic <listing.bas> -o <out.d64> [options]

The disk is a 35-track 1541 image. The player types LOAD\"*\",8 and then RUN.
A machine-code program must lie within 2049-53247 ($0801-$CFFF), or up to
52223 ($CBFF) with a loading screen. One that loads at 2049 and starts with its
own BASIC line runs as it is; any other gets a small loader.

For a VIC-20, give --machine commodore-vic-20, and --ram if the program needs
RAM added. The program must lie within 4097-7679 ($1001-$1DFF), 1025-7679
($0401-$1DFF) with 3k, or from 4609 ($1201) to 16383, 24575 or 32767 with 8k,
16k or 24k. The disk works only with the RAM it was made for. There is no
loading screen.

options:
  --machine <id>           commodore-c64 (default) or commodore-vic-20
  --ram <size>             RAM added to the VIC-20: none (default), 3k, 8k, 16k
                           or 24k
  --name <name>            the program's and the disk's name, up to 16 capital
                           letters, digits, spaces, full stops and hyphens
                           (default: GAME)
  --screen <picture>       C64 loading screen: a Koala Painter or Art Studio file,
                           as `build198x image` makes
  --border <0-15>          the border's colour while it loads (default: 0)
  --format text|json       report format (default: text)
  --force                  replace an existing output file

options with --code:
  --load-address <decimal> where a raw file loads; a .prg says so itself
  --entry <decimal>        address the program starts at (default: its own BASIC
                           line, or the load address)";

pub(super) fn command(args: &[String]) -> ExitCode {
    match run(args) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err((message, code)) => {
            eprintln!("build198x d64: {message}");
            ExitCode::from(code)
        }
    }
}

/// Whether `--load-address` was given exactly when the file needs it.
pub(super) fn check_load_address(path: &str, load: Option<u16>) -> Result<(), &'static str> {
    let is_prg = (Path::new(path).extension()).is_some_and(|e| e.eq_ignore_ascii_case("prg"));
    match (is_prg, load) {
        (true, Some(_)) => Err("a .prg holds its own load address; leave out --load-address"),
        (false, None) => Err("--code needs --load-address unless the file is a .prg"),
        _ => Ok(()),
    }
}

/// Where a program loads, and its bytes without that address.
pub(super) fn split_load_address<'a>(
    path: &str,
    payload: &'a [u8],
    load: Option<u16>,
) -> Result<(u16, &'a [u8]), (String, u8)> {
    match (load, payload) {
        (Some(load), code) => Ok((load, code)),
        (None, [low, high, code @ ..]) => Ok((u16::from_le_bytes([*low, *high]), code)),
        _ => Err((format!("{path} is too short to be a .prg"), exit::INPUT)),
    }
}

fn run(args: &[String]) -> Result<String, (String, u8)> {
    let usage = |message: String| (message, exit::USAGE);
    let (format, args) = adf_take_format(args).map_err(usage)?;
    let (mut code, mut basic, mut load, mut entry) = (None, None, None, None);
    let (mut output, mut name, mut screen, mut border) = (None, None, None, None);
    let (mut machine, mut ram) = (None, None);
    let mut force = false;
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        let target = match flag {
            "--help" | "-h" => return Ok(format!("{USAGE}\n\n{}", exit::POINTER)),
            "--force" => {
                force = true;
                continue;
            }
            "--machine" => &mut machine,
            "--ram" => &mut ram,
            "--code" => &mut code,
            "--basic" => &mut basic,
            "--load-address" => &mut load,
            "--entry" => &mut entry,
            "-o" | "--output" => &mut output,
            "--name" => &mut name,
            "--screen" => &mut screen,
            "--border" => &mut border,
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
    let memory = match machine {
        "commodore-vic-20" => Some(vic_20_memory(ram)?),
        "commodore-c64" if ram.is_some() => {
            return Err(usage("--ram is for the VIC-20".to_owned()));
        }
        "commodore-c64" => None,
        other => {
            return Err(usage(format!(
                "unknown machine `{other}` (use commodore-c64 or commodore-vic-20)"
            )));
        }
    };
    if memory.is_some() && screen.is_some() {
        return Err(usage(
            "there is no loading screen for the VIC-20".to_owned(),
        ));
    }
    let address = |flag: &str, value: Option<&str>| -> Result<Option<u16>, (String, u8)> {
        (value.map(str::parse).transpose())
            .map_err(|_| usage(format!("{flag} must be decimal 0..65535")))
    };
    let load = address("--load-address", load)?;
    let entry = address("--entry", entry)?;
    let source = match (code, basic) {
        (Some(path), None) => {
            check_load_address(path, load).map_err(|m| usage(m.to_owned()))?;
            path
        }
        (None, Some(path)) => {
            if load.is_some() || entry.is_some() {
                let message = "--load-address and --entry go with --code, not --basic";
                return Err(usage(message.to_owned()));
            }
            path
        }
        _ => return Err(usage(format!("give --code or --basic\n\n{USAGE}"))),
    };
    if border.is_some() && screen.is_none() {
        return Err(usage("--border needs --screen".to_owned()));
    }
    let border = (border.map(str::parse).transpose())
        .map_err(|_| usage("--border is a colour 0 to 15".to_owned()))?
        .unwrap_or(0);

    let out = Path::new(output);
    let inputs: Vec<&str> = std::iter::once(source).chain(screen).collect();
    check_master_output(out, "d64", &inputs, force)
        .map_err(|(message, code)| (message.to_owned(), code))?;
    let read = |path: &str| {
        std::fs::read(path).map_err(|e| (format!("cannot read {path}: {e}"), exit::INPUT))
    };
    let payload = read(source)?;
    let picture = screen.map(read).transpose()?;
    let screen = picture.as_deref().map(|data| Screen { data, border });
    let listing;
    let program = if code.is_some() {
        let (load_address, code) = split_load_address(source, &payload, load)?;
        Program::Code {
            code,
            load_address,
            entry,
        }
    } else {
        listing = String::from_utf8(payload)
            .map_err(|_| (format!("{source} is not UTF-8 text"), exit::INPUT))?;
        Program::Basic(&listing)
    };
    let name = name.unwrap_or(DEFAULT_NAME);
    let built = match memory {
        Some(memory) => build_vic_20(&program, memory, name),
        None => build(&program, screen.as_ref(), name),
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
        let files: Vec<_> = (built.files.iter())
            .map(|(name, length)| {
                format!("{{\"name\":\"{}\",\"length\":{length}}}", json_escape(name))
            })
            .collect();
        format!(
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"{machine}\",\"format\":\"commodore-c64-d64\",\"bytes\":{},\"run\":[\"LOAD\\\"*\\\",8\",\"RUN\"],\"files\":[{}]}}",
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
            "{output}: {} bytes; start it with LOAD\"*\",8 and RUN; {}",
            built.bytes.len(),
            files.join(", ")
        )
    })
}
