//! GNU windres passes its include folder to the preprocessor without quoting
//! it, so building from a folder such as `C:\My Projects\bolo` fails.
//!
//! This stand-in runs the real windres inside the folder of the `.rc` file and
//! rewrites paths below that folder to relative ones, which have no spaces.
//! `scripts/env.ps1` compiles it and puts it first on PATH only when needed.

use std::env;
use std::path::Path;
use std::process::{exit, Command};

fn main() {
    let real = env::var_os("BOLO_REAL_WINDRES").expect("BOLO_REAL_WINDRES is not set");
    let arguments: Vec<String> = env::args().skip(1).collect();
    let mut command = Command::new(real);

    let folder = arguments
        .iter()
        .position(|argument| argument == "--input")
        .and_then(|index| arguments.get(index + 1))
        .and_then(|input| Path::new(input).parent())
        .filter(|folder| folder.is_dir());
    match folder {
        Some(folder) => {
            command.current_dir(folder);
            for argument in &arguments {
                match Path::new(argument).strip_prefix(folder) {
                    Ok(rest) if rest.as_os_str().is_empty() => command.arg("."),
                    Ok(rest) => command.arg(rest),
                    Err(_) => command.arg(argument),
                };
            }
        }
        None => {
            command.args(&arguments);
        }
    }
    match command.status() {
        Ok(status) => exit(status.code().unwrap_or(1)),
        Err(error) => {
            eprintln!("windres shim: {error}");
            exit(1);
        }
    }
}
