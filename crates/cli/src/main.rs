//! `regatta-cli`: converts plan files and tells about them, for scripts and the command line.

use std::process::ExitCode;

fn main() -> ExitCode {
    // A name that is not Unicode cannot be passed on as it is; the file is then simply not found.
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let code = regatta_cli::run(&args, &mut std::io::stdout().lock(), &mut std::io::stderr().lock());
    ExitCode::from(code)
}
