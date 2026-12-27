//! Checks a plan file with the code that the Worker uses, before it is deployed (PLAN-1).
//!
//! Usage: `mise run plan -- FILE`

use bellrope_cloudflare::plan_file::read;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(file) = std::env::args().nth(1) else {
        eprintln!("Usage: mise run plan -- FILE");
        return ExitCode::FAILURE;
    };
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("{file} can't be read: {error}");
            return ExitCode::FAILURE;
        }
    };
    match read(&text) {
        Ok(_) => {
            println!("{file} can be used");
            ExitCode::SUCCESS
        }
        Err(problems) => {
            for problem in problems {
                eprintln!("{file}, {problem}");
            }
            ExitCode::FAILURE
        }
    }
}
