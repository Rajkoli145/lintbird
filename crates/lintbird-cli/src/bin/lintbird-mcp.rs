#![forbid(unsafe_code)]

use std::path::PathBuf;

fn main() -> std::process::ExitCode {
    let mut root = PathBuf::from(".");
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--root" {
            match args.next() {
                Some(r) => root = PathBuf::from(r),
                None => {
                    eprintln!("lintbird-mcp: --root requires a directory");
                    return std::process::ExitCode::from(2);
                }
            }
        } else if a == "--version" || a == "-V" {
            println!("lintbird-mcp {}", env!("CARGO_PKG_VERSION"));
            return std::process::ExitCode::SUCCESS;
        } else {
            eprintln!("lintbird-mcp: unknown argument: {a}");
            return std::process::ExitCode::from(2);
        }
    }
    lintbird_cli::mcp::serve_stdio(&root)
}
