use datarelay_engine::{load_config, run};
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    let mut args = std::env::args_os().skip(1);
    let mut config: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        if arg == "--config" {
            config = args.next().map(PathBuf::from);
        } else if arg == "--help" || arg == "-h" {
            println!("datarelay-engine --config <thermal-demo.json>");
            return;
        } else {
            eprintln!(
                "error: unknown argument '{}', expected --config <path>",
                arg.to_string_lossy()
            );
            std::process::exit(2);
        }
    }
    let Some(path) = config else {
        eprintln!("error: --config is required");
        std::process::exit(2);
    };
    let cfg = match load_config(&path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(cfg).await {
        eprintln!("engine stopped: {e}");
        std::process::exit(1);
    }
}
