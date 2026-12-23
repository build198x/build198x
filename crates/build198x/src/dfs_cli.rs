//! `build198x dfs`: a BBC Micro disc that starts with SHIFT and BREAK.

use std::path::Path;
use std::process::ExitCode;

use build198x::dfs::{Program, Tracks, build, disc_name};
use build198x::tape::acorn_bbc_micro::Screen;

use crate::{
    AdfFormat, adf_take_format, basic_error_code, bbc_screen_options, check_master_output, exit,
    json_escape, write_atomic,
};

const USAGE: &str =
    "build198x dfs — master a BBC Micro disc that starts its program with SHIFT and BREAK

usage:
  build198x dfs --code <code.bin> --load-address <decimal> -o <out.ssd> [options]
  build198x dfs --basic <listing.bas> -o <out.ssd> [options]

The disc is one side in Acorn's DFS format. Hold SHIFT, press BREAK, then let go
of SHIFT. A program that starts at PAGE &1900, as on a Model B or B+ with Acorn's
DFS, must lie within 6400-31743 (&1900-&7BFF), or below the loading screen.

options:
  --name <name>            the program's name on the disc, up to 7 characters
                           (default: the output file's stem)
  --title <title>          the disc's title, up to 12 characters (default: --name)
  --tracks 40|80           disc size (default: 80, which holds 200 KB)
  --format text|json       report format (default: text)
  --force                  replace an existing output file

options with --code:
  --entry <decimal>        address the program starts at (default: the load address)
  --screen <screen.bin>    loading screen: the mode's screen memory
  --screen-mode <0-7>      the mode it is for; needed with --screen
  --palette <c,c,...>      a colour 0-15 for each of the mode's colours
                           (default: the mode's own)";

pub(super) fn command(args: &[String]) -> ExitCode {
    match run(args) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err((message, code)) => {
            eprintln!("build198x dfs: {message}");
            ExitCode::from(code)
        }
    }
}

fn run(args: &[String]) -> Result<String, (String, u8)> {
    let usage = |message: String| (message, exit::USAGE);
    let (format, args) = adf_take_format(args).map_err(usage)?;
    let (mut code, mut basic, mut load, mut entry) = (None, None, None, None);
    let (mut output, mut name, mut title, mut tracks) = (None, None, None, None);
    let (mut screen, mut screen_mode, mut palette) = (None, None, None);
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
            "--basic" => &mut basic,
            "--load-address" => &mut load,
            "--entry" => &mut entry,
            "-o" | "--output" => &mut output,
            "--name" => &mut name,
            "--title" => &mut title,
            "--tracks" => &mut tracks,
            "--screen" => &mut screen,
            "--screen-mode" => &mut screen_mode,
            "--palette" => &mut palette,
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
    let tracks = match tracks {
        None | Some("80") => Tracks::Eighty,
        Some("40") => Tracks::Forty,
        Some(_) => return Err(usage("--tracks must be 40 or 80".to_owned())),
    };
    let address = |flag: &str, value: &str| -> Result<u16, (String, u8)> {
        (value.parse()).map_err(|_| usage(format!("{flag} must be decimal 0..65535")))
    };
    let source = match (code, basic) {
        (Some(path), None) => path,
        (None, Some(path)) => {
            let code_only = [
                ("--load-address", load),
                ("--entry", entry),
                ("--screen", screen),
                ("--screen-mode", screen_mode),
                ("--palette", palette),
            ];
            if let Some((flag, _)) = code_only.iter().find(|(_, given)| given.is_some()) {
                return Err(usage(format!("{flag} goes with --code, not --basic")));
            }
            path
        }
        _ => return Err(usage(format!("give --code or --basic\n\n{USAGE}"))),
    };
    let screen = bbc_screen_options(screen, screen_mode, palette)
        .map_err(|message| usage(message.to_owned()))?;
    let load = match (code, load) {
        (Some(_), None) => return Err(usage("--code needs --load-address".to_owned())),
        (_, load) => load.map(|v| address("--load-address", v)).transpose()?,
    };
    let entry = entry.map(|v| address("--entry", v)).transpose()?;

    let out = Path::new(output);
    let inputs: Vec<&str> = std::iter::once(source)
        .chain(screen.as_ref().map(|(path, _, _)| *path))
        .collect();
    check_master_output(out, "ssd", &inputs, force)
        .map_err(|(message, code)| (message.to_owned(), code))?;
    let read = |path: &str| {
        std::fs::read(path).map_err(|e| (format!("cannot read {path}: {e}"), exit::INPUT))
    };
    let payload = read(source)?;
    let picture = match &screen {
        Some((path, _, _)) => read(path)?,
        None => Vec::new(),
    };
    let listing;
    let program = match load {
        Some(load_address) => Program::Code {
            code: &payload,
            load_address,
            entry,
            screen: screen.as_ref().map(|(_, mode, palette)| Screen {
                data: &picture,
                mode: *mode,
                palette,
            }),
        },
        None => {
            listing = String::from_utf8(payload)
                .map_err(|_| (format!("{source} is not UTF-8 text"), exit::INPUT))?;
            Program::Basic(&listing)
        }
    };
    // A name taken from the file is made to fit; one asked for is not.
    let name = name.map_or_else(
        || disc_name(&out.file_stem().unwrap_or_default().to_string_lossy()),
        str::to_owned,
    );
    let title = title.unwrap_or(&name);
    let built = build(&program, &name, title, tracks).map_err(|e| {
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
            "{{\"converter_version\":\"{}\",\"status\":\"ok\",\"output\":\"{}\",\"machine\":\"acorn-bbc-micro\",\"format\":\"acorn-dfs-ssd\",\"bytes\":{},\"title\":\"{}\",\"boot\":\"{}\",\"files\":[{}]}}",
            env!("CARGO_PKG_VERSION"),
            json_escape(output),
            built.bytes.len(),
            json_escape(title),
            json_escape(&built.boot),
            files.join(",")
        )
    } else {
        let files: Vec<_> = (built.files.iter())
            .map(|(name, length)| format!("{name} {length} bytes"))
            .collect();
        format!(
            "{output}: {} bytes; \"{title}\", SHIFT and BREAK do {}; {}",
            built.bytes.len(),
            built.boot,
            files.join(", ")
        )
    })
}
