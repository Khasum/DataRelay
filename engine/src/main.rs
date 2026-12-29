use datarelay_engine::{load_config, run_with_paused_for};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Version,
    Run {
        config: PathBuf,
        paused_routes: HashSet<String>,
        check_only: bool,
        status_only: bool,
        run_for_ms: Option<u64>,
    },
}

fn usage() -> &'static str {
    "datarelay-engine --config <path> [--pause <route-id> ...]\ndatarelay-engine --check-config <path>\ndatarelay-engine --status <path>\ndatarelay-engine --config <path> --run-for-ms <milliseconds>\ndatarelay-engine --version"
}

fn parse_args<I, S>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = S>,
    S: Into<std::ffi::OsString>,
{
    let mut args = args.into_iter().map(Into::into).peekable();
    let mut config: Option<PathBuf> = None;
    let mut paused_routes = HashSet::new();
    let mut check_only = false;
    let mut status_only = false;
    let mut run_for_ms: Option<u64> = None;
    while let Some(arg) = args.next() {
        match arg.to_string_lossy().as_ref() {
            "--config" => {
                let value = args
                    .next()
                    .ok_or_else(|| "error: --config requires a path".to_string())?;
                config = Some(PathBuf::from(value));
            }
            "--pause" => {
                let route = args
                    .next()
                    .ok_or_else(|| "error: --pause requires a route id".to_string())?;
                paused_routes.insert(route.to_string_lossy().into_owned());
            }
            "--check-config" => {
                check_only = true;
                let value = args
                    .next()
                    .ok_or_else(|| "error: --check-config requires a path".to_string())?;
                config = Some(PathBuf::from(value));
            }
            "--status" => {
                status_only = true;
                let value = args
                    .next()
                    .ok_or_else(|| "error: --status requires a path".to_string())?;
                config = Some(PathBuf::from(value));
            }
            "--run-for-ms" => {
                let value = args
                    .next()
                    .ok_or_else(|| "error: --run-for-ms requires milliseconds".to_string())?;
                let value = value
                    .to_string_lossy()
                    .parse::<u64>()
                    .map_err(|_| "error: --run-for-ms must be a positive integer".to_string())?;
                if value == 0 {
                    return Err("error: --run-for-ms must be a positive integer".into());
                }
                run_for_ms = Some(value);
            }
            "--version" => return Ok(Command::Version),
            "--help" | "-h" => return Ok(Command::Help),
            other => {
                return Err(format!(
                    "error: unknown argument '{other}', expected --config <path> [--pause <route-id>]"
                ));
            }
        }
    }
    let Some(config) = config else {
        return Err("error: --config is required".into());
    };
    Ok(Command::Run {
        config,
        paused_routes,
        check_only,
        status_only,
        run_for_ms,
    })
}

#[tokio::main]
async fn main() {
    let command = match parse_args(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };
    if command == Command::Help {
        println!("{}", usage());
        return;
    }
    if command == Command::Version {
        println!("datarelay-engine {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let Command::Run {
        config: path,
        paused_routes,
        check_only,
        status_only,
        run_for_ms,
    } = command
    else {
        unreachable!();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_version_command() {
        assert_eq!(parse_args(["--version"]), Ok(Command::Version));
    }

    #[test]
    fn parses_check_config_command() {
        assert_eq!(
            parse_args(["--check-config", "config/thermal-demo.json"]),
            Ok(Command::Run {
                config: PathBuf::from("config/thermal-demo.json"),
                paused_routes: HashSet::new(),
                check_only: true,
                status_only: false,
                run_for_ms: None,
            })
        );
    }

    #[test]
    fn parses_m7_pause_status_and_bounded_run() {
        let command = parse_args([
            "--config",
            "config/m4-three-link-sanitized.json",
            "--pause",
            "r1",
            "--status",
            "config/m4-three-link-sanitized.json",
            "--run-for-ms",
            "25",
        ])
        .unwrap();
        assert_eq!(
            command,
            Command::Run {
                config: PathBuf::from("config/m4-three-link-sanitized.json"),
                paused_routes: HashSet::from(["r1".to_string()]),
                check_only: false,
                status_only: true,
                run_for_ms: Some(25),
            }
        );
    }

    #[test]
    fn rejects_invalid_bounded_run_and_unknown_argument() {
        assert!(parse_args(["--run-for-ms", "0"]).is_err());
        assert!(parse_args(["--run-for-ms", "bad"]).is_err());
        assert!(parse_args(["--unknown"]).is_err());
    }

    #[test]
    fn requires_config_for_run() {
        assert_eq!(
            parse_args(std::iter::empty::<&str>()),
            Err("error: --config is required".into())
        );
    }
}
