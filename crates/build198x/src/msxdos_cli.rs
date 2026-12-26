//! `build198x msxdos`: an MSX disk that starts by itself.

use std::path::Path;
use std::process::ExitCode;

use build198x::msxdos::{Program, Sides, build};
use build198x::tape::microsoft_msx1::Screen;

use crate::{
    AdfFormat, adf_take_format, basic_error_code, check_master_output, exit, json_escape,
    write_atomic,
};

const USAGE: &str = "build198x msxdos — master an MSX disk that starts by itself

usage:
  build198x msxdos --code <code.bin> --load-address <decimal> -o <out.dsk> [options]
  build198x msxdos --basic <listing.bas> -o <out.dsk> [options]

Put the disk in and turn the MSX on, and it starts. The disk is one side of 80
tracks, which every 3.5-inch MSX drive reads. A machine-code program must lie
within 32768-56063 ($8000-$DAFF), below the disk system's own memory.

options:
  --sides 1|2              360 KB, or 720 KB for a double-sided drive (default: 1)
  --format text|json       report format (default: text)
  --force                  replace an existing output file

options with --code:
  --entry <decimal>        address the program starts at (default: the load address)
  --screen <picture>       loading screen: a .sc2 file, the same video memory
                           without its header, or 6144 bytes of shapes then 6144
                           of colours
  --border <0-15>          the border's colour while it loads
                           (default: the machine's own)

options with --basic:
  --ascii                  store the listing as plain text, as SAVE\"name\",A does";

pub(super) fn command(args: &[String]) -> ExitCode {
    match run(args) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err((message, code)) => {
            eprintln!("build198x msxdos: {message}");
            ExitCode::from(code)
        }
    }
}

fn run(args: &[String]) -> Result<String, (String, u8)> {
    let usage = |message: String| (message, exit::USAGE);
    let (format, args) = adf_take_format(args).map_err(usage)?;
    let (mut code, mut basic, mut load, mut entry) = (None, None, None, None);
    let (mut output, mut sides, mut screen, mut border) = (None, None, None, None);
    let (mut force, mut ascii) = (false, false);
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        let target = match flag {
            "--help" | "-h" => return Ok(format!("{USAGE}\n\n{}", exit::POINTER)),
            "--force" => {
                force = true;
                continue;
            }
            "--ascii" => {
                ascii = true;
                continue;
            }
            "--code" => &mut code,
            "--basic" => &mut basic,
            "--load-address" => &mut load,
            "--entry" => &mut entry,
            "-o" | "--output" => &mut output,
            "--sides" => &mut sides,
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
    let address = |flag: &str, value: &str| -> Result<u16, (String, u8)> {
        (value.parse()).map_err(|_| usage(format!("{flag} must be decimal 0..65535")))
    };
    let source = match (code, basic) {
        (Some(path), None) => {
            if ascii {
                return Err(usage("--ascii goes with --basic, not --code".to_owned()));
            }
            path
        }
        (None, Some(path)) => {
            let code_only = [
                ("--load-address", load),
                ("--entry", entry),
                ("--screen", screen),
                ("--border", border),
            ];
            if let Some((flag, _)) = code_only.iter().find(|(_, given)| given.is_some()) {
                return Err(usage(format!("{flag} goes with --code, not --basic")));
            }
            path
        }
        _ => return Err(usage(format!("give --code or --basic\n\n{USAGE}"))),
    };
    if border.is_some() && screen.is_none() {
        return Err(usage("--border needs --screen".to_owned()));
    }
    let border = (border.map(str::parse::<u8>).transpose())
        .map_err(|_| usage("--border must be 0 to 15".to_owned()))?;
    let load = match (code, load) {
        (Some(_), None) => return Err(usage("--code needs --load-address".to_owned())),
        (_, load) => load.map(|v| address("--load-address", v)).transpose()?,
    };
    let sides = match sides {
        None | Some("1") => Sides::One,
        Some("2") => Sides::Two,
        Some(_) => return Err(usage("--sides must be 1 or 2".to_owned())),
    };
    let entry = entry.map(|v| address("--entry", v)).transpose()?;

    let out = Path::new(output);
    let inputs: Vec<&str> = std::iter::once(source).chain(screen).collect();
    check_master_output(out, "dsk", &inputs, force)
        .map_err(|(message, code)| (message.to_owned(), code))?;
    let read = |path: &str| {
        std::fs::read(path).map_err(|e| (format!("cannot read {path}: {e}"), exit::INPUT))
    };
    let payload = read(source)?;
    let picture = match screen {
        Some(path) => read(path)?,
        None => Vec::new(),
    };
    let listing;
    let program = match load {
        Some(load_address) => Program::Code {
            code: &payload,
            load_address,
            entry,
            screen: screen.map(|_| Screen {
                data: &picture,
                border,
            }),
        },
        None => {
            listing = String::from_utf8(payload)
                .map_err(|_| (format!("{source} is not UTF-8 text"), exit::INPUT))?;
            Program::Basic {
                source: &listing,
                ascii,
            }
        }
    };
    let built = build(&program, sides).map_err(|e| {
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
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"microsoft-msx1\",\"format\":\"microsoft-msx-dsk\",\"bytes\":{},\"files\":[{}]}}",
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
