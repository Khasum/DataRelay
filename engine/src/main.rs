use datarelay_engine::{load_config, run_with_paused_for};
use std::collections::HashSet;
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    let mut args = std::env::args_os().skip(1);
    let mut config: Option<PathBuf> = None;
    let mut paused_routes = HashSet::new();
    let mut check_only = false;
    let mut status_only = false;
    let mut run_for_ms: Option<u64> = None;
    while let Some(arg) = args.next() {
        if arg == "--config" {
            config = args.next().map(PathBuf::from);
        } else if arg == "--pause" {
            let Some(route) = args.next() else {
                eprintln!("error: --pause requires a route id");
                std::process::exit(2);
            };
            paused_routes.insert(route.to_string_lossy().into_owned());
        } else if arg == "--check-config" {
            check_only = true;
            config = args.next().map(PathBuf::from);
        } else if arg == "--status" {
            status_only = true;
            config = args.next().map(PathBuf::from);
        } else if arg == "--run-for-ms" {
            let Some(value) = args.next() else {
                eprintln!("error: --run-for-ms requires milliseconds");
                std::process::exit(2);
            };
            run_for_ms = match value.to_string_lossy().parse::<u64>() {
                Ok(value) if value > 0 => Some(value),
                _ => {
                    eprintln!("error: --run-for-ms must be a positive integer");
                    std::process::exit(2);
                }
            };
        } else if arg == "--version" {
            println!("datarelay-engine {}", env!("CARGO_PKG_VERSION"));
            return;
        } else if arg == "--help" || arg == "-h" {
            println!("datarelay-engine --config <thermal-demo.json> [--pause <route-id> ...]");
            println!("datarelay-engine --check-config <path>");
            println!("datarelay-engine --status <path>");
            println!("datarelay-engine --config <path> --run-for-ms <milliseconds>");
            println!("datarelay-engine --version");
            return;
        } else {
            eprintln!(
                "error: unknown argument '{}', expected --config <path> [--pause <route-id>]",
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
    if check_only {
        println!("CONFIG_OK path={}", path.display());
        return;
    }
    if status_only {
        println!(
            "CONFIG_STATUS project={} revision={} protocols={} inputs={} outputs={} routes={} platform={} localhost_scope={}",
            cfg.project_id,
            cfg.revision,
            cfg.protocols.len(),
            cfg.inputs.len(),
            cfg.outputs.len(),
            cfg.routes.len(),
            cfg.deployment.platform.as_deref().unwrap_or("unspecified"),
            cfg.deployment.localhost_scope.as_deref().unwrap_or("endpoint-defined")
        );
        return;
    }
    if let Err(e) = run_with_paused_for(cfg, &paused_routes, run_for_ms).await {
        eprintln!("engine stopped: {e}");
        std::process::exit(1);
    }
}
