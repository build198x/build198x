//! `build198x amsdos`: an Amstrad CPC disc that `RUN"DISC` starts.

use std::path::Path;
use std::process::ExitCode;

use build198x::amsdos::{DEFAULT_NAME, Program, build};
use build198x::basic::CpcBasic;
use build198x::tape::amstrad_cpc::Screen;

use crate::{
    AdfFormat, adf_take_format, basic_error_code, check_master_output, cpc_screen_options, exit,
    json_escape, write_atomic,
};

const USAGE: &str = "build198x amsdos — master an Amstrad CPC disc that RUN\"DISC starts

usage:
  build198x amsdos --code <code.bin> --load-address <decimal> -o <out.dsk> [options]
  build198x amsdos --basic <listing.bas> -o <out.dsk> [options]

The disc is one side of 40 tracks in the CPC's data format, for a 664, a 6128,
or a 464 with a disc drive. The player types RUN\"DISC. A machine-code program
must lie within 64-42751 (&0040-&A6FF), below the disc system's own memory.

options:
  --name <name>            what the player types after RUN\", up to 8 capital
                           letters and digits (default: DISC)
  --format text|json       report format (default: text)
  --force                  replace an existing output file

options with --code:
  --entry <decimal>        address the program starts at (default: the load address)
  --screen <screen.bin>    loading screen: 16384 bytes of screen memory
  --screen-mode <0-2>      the mode it is for; needed with --screen
  --palette <c,c,...>      a colour 0-26 for each of the mode's inks
                           (default: the machine's own)
  --border <0-26>          the border's colour while it loads
                           (default: the machine's own)

options with --basic:
  --dialect 1.0|1.1        the BASIC it is for (default: 1.0, which every
                           model runs; 1.1 is the 664's and 6128's)
  --ascii                  store the listing as plain text, as SAVE\"name\",A does";

pub(super) fn command(args: &[String]) -> ExitCode {
    match run(args) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err((message, code)) => {
            eprintln!("build198x amsdos: {message}");
            ExitCode::from(code)
        }
    }
}

fn run(args: &[String]) -> Result<String, (String, u8)> {
    let usage = |message: String| (message, exit::USAGE);
    let (format, args) = adf_take_format(args).map_err(usage)?;
    let (mut code, mut basic, mut load, mut entry) = (None, None, None, None);
    let (mut output, mut name, mut dialect) = (None, None, None);
    let (mut screen, mut screen_mode, mut palette, mut border) = (None, None, None, None);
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
            "--name" => &mut name,
            "--dialect" => &mut dialect,
            "--screen" => &mut screen,
            "--screen-mode" => &mut screen_mode,
            "--palette" => &mut palette,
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
            if ascii || dialect.is_some() {
                let message = "--dialect and --ascii go with --basic, not --code";
                return Err(usage(message.to_owned()));
            }
            path
        }
        (None, Some(path)) => {
            let code_only = [
                ("--load-address", load),
                ("--entry", entry),
                ("--screen", screen),
                ("--screen-mode", screen_mode),
                ("--palette", palette),
                ("--border", border),
            ];
            if let Some((flag, _)) = code_only.iter().find(|(_, given)| given.is_some()) {
                return Err(usage(format!("{flag} goes with --code, not --basic")));
            }
            path
        }
        _ => return Err(usage(format!("give --code or --basic\n\n{USAGE}"))),
    };
    let screen = cpc_screen_options(screen, screen_mode, palette, border)
        .map_err(|message| usage(message.to_owned()))?;
    let load = match (code, load) {
        (Some(_), None) => return Err(usage("--code needs --load-address".to_owned())),
        (_, load) => load.map(|v| address("--load-address", v)).transpose()?,
    };
    let dialect = match dialect {
        None | Some("1.0") => CpcBasic::V1_0,
        Some("1.1") => CpcBasic::V1_1,
        Some(_) => return Err(usage("--dialect must be 1.0 or 1.1".to_owned())),
    };
    let entry = entry.map(|v| address("--entry", v)).transpose()?;

    let out = Path::new(output);
    let inputs: Vec<&str> = std::iter::once(source)
        .chain(screen.as_ref().map(|s| s.path))
        .collect();
    check_master_output(out, "dsk", &inputs, force)
        .map_err(|(message, code)| (message.to_owned(), code))?;
    let read = |path: &str| {
        std::fs::read(path).map_err(|e| (format!("cannot read {path}: {e}"), exit::INPUT))
    };
    let payload = read(source)?;
    let picture = match &screen {
        Some(screen) => read(screen.path)?,
        None => Vec::new(),
    };
    let listing;
    let program = match load {
        Some(load_address) => Program::Code {
            code: &payload,
            load_address,
            entry,
            screen: screen.as_ref().map(|s| Screen {
                data: &picture,
                mode: s.mode,
                palette: &s.palette,
                border: s.border,
            }),
        },
        None => {
            listing = String::from_utf8(payload)
                .map_err(|_| (format!("{source} is not UTF-8 text"), exit::INPUT))?;
            Program::Basic {
                source: &listing,
                dialect,
                ascii,
            }
        }
    };
    let built = build(&program, name.unwrap_or(DEFAULT_NAME)).map_err(|e| {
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
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"amstrad-cpc\",\"format\":\"amstrad-cpc-dsk\",\"bytes\":{},\"run\":\"{}\",\"files\":[{}]}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            built.bytes.len(),
            json_escape(&built.run),
            files.join(",")
        )
    } else {
        let files: Vec<_> = (built.files.iter())
            .map(|(name, length)| format!("{name} {length} bytes"))
            .collect();
        format!(
            "{output}: {} bytes; start it with {}; {}",
            built.bytes.len(),
            built.run,
            files.join(", ")
        )
    })
}
