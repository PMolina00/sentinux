//! Command-line arguments: strict, hand-written parsing with no side effects
//! (a pure function, tested below). `main` acts on the result.

pub const DEFAULT_CONFIG: &str = "config.yaml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOpts {
    pub agent: bool,
    pub port: Option<u16>,
    pub config: String,
    /// `--config` was given on the command line (a missing file is then an error)
    pub config_explicit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cli {
    Run(RunOpts),
    Help,
    Version {
        json: bool,
    },
    /// Validate the configuration (given path, else `--config`, else the default)
    CheckConfig(String),
}

/// `args` excludes the program name. Error = message to print with the help (exit code 2).
pub fn parse_args(args: &[String]) -> Result<Cli, String> {
    let mut agent = false;
    let mut port: Option<u16> = None;
    let mut config: Option<String> = None;
    let mut version = false;
    let mut json = false;
    let mut check: Option<Option<String>> = None;
    let mut it = args.iter().peekable();

    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Cli::Help),
            "-v" | "--version" => version = true,
            "--json" => json = true,
            // "agent" without dashes is kept as an alias
            "--agent" | "agent" => agent = true,
            "-p" | "--port" => {
                let v = it.next().ok_or("--port requires a port number")?;
                if port.is_some() {
                    return Err("--port given more than once".into());
                }
                port = Some(
                    v.parse::<u16>()
                        .map_err(|_| format!("invalid port: '{v}' (expected 0-65535)"))?,
                );
            }
            "-c" | "--config" => {
                let v = it.next().ok_or("--config requires a path")?;
                if config.is_some() {
                    return Err("--config given more than once".into());
                }
                config = Some(v.clone());
            }
            "--check-config" => {
                if check.is_some() {
                    return Err("--check-config given more than once".into());
                }
                // Optional path: only if the next argument is not an option
                let path = it.next_if(|n| !n.starts_with('-')).cloned();
                check = Some(path);
            }
            other => return Err(format!("unknown argument: '{other}'")),
        }
    }

    if json && !version {
        return Err("--json is only valid with --version".into());
    }
    if version {
        return Ok(Cli::Version { json });
    }
    if let Some(path) = check {
        let path = path
            .or(config)
            .unwrap_or_else(|| DEFAULT_CONFIG.to_string());
        return Ok(Cli::CheckConfig(path));
    }
    Ok(Cli::Run(RunOpts {
        agent,
        port,
        config_explicit: config.is_some(),
        config: config.unwrap_or_else(|| DEFAULT_CONFIG.to_string()),
    }))
}

/// Output of `--version --json`.
pub fn version_json() -> String {
    serde_json::json!({
        "version": crate::version::VERSION,
        "commit": crate::version::GIT_COMMIT,
        "date": crate::version::BUILD_DATE,
        "protocol": crate::models::remote_node::PROTOCOL_VERSION,
    })
    .to_string()
}

pub const HELP: &str = "Sentinux - terminal monitor and ambient screensaver for Linux servers

USAGE:
  sentinux [OPTIONS]

OPTIONS:
  -h, --help              Show this help message
  -v, --version           Show the version (with --json: version, commit, date, protocol)
      --agent             Run as a lightweight agent daemon (for remote nodes)
  -p, --port <PORT>       Agent port (default 9095)
  -c, --config <PATH>     Configuration file (default config.yaml)
      --check-config [PATH]  Validate the YAML and exit (0 = valid, 2 = invalid); no terminal use

INTERACTIVE CONTROLS (TUI MODE):
  q, Esc      Quit (asks for confirmation unless ui.confirm_quit is false)
  c           Open the interactive configuration editor
  Tab, 1-9    Switch tabs (local server and remote nodes)
  s, Space    Ambient screensaver mode (big clock and alerts)
  +, -        Adjust screen brightness (if the hardware supports it)
  R (Config)  Reload config.yaml and apply it without restarting
  Ctrl+R      (in Config) Restart the process (Linux only)
";

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Result<Cli, String> {
        parse_args(
            &a.iter()
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>(),
        )
    }

    fn run(agent: bool, port: Option<u16>, config: &str) -> Cli {
        Cli::Run(RunOpts {
            agent,
            port,
            config: config.into(),
            config_explicit: config != DEFAULT_CONFIG,
        })
    }

    #[test]
    fn explicit_config_is_flagged() {
        assert_eq!(
            p(&["--config", "config.yaml"]),
            Ok(Cli::Run(RunOpts {
                agent: false,
                port: None,
                config: "config.yaml".into(),
                config_explicit: true,
            }))
        );
    }

    #[test]
    fn defaults_and_basic_flags() {
        assert_eq!(p(&[]), Ok(run(false, None, "config.yaml")));
        assert_eq!(
            p(&["--agent", "--port", "9100", "--config", "a.yaml"]),
            Ok(run(true, Some(9100), "a.yaml"))
        );
        assert_eq!(
            p(&["agent", "-p", "1", "-c", "x"]),
            Ok(run(true, Some(1), "x"))
        );
    }

    #[test]
    fn port_must_be_numeric_and_present() {
        assert!(p(&["--port", "abc"]).unwrap_err().contains("port"));
        assert!(p(&["--port", "70000"]).is_err());
        assert!(p(&["--port"]).is_err());
        assert!(p(&["--port", "1", "--port", "2"]).is_err());
        assert!(p(&["--config"]).is_err());
    }

    #[test]
    fn version_help_and_json() {
        assert_eq!(p(&["--version"]), Ok(Cli::Version { json: false }));
        assert_eq!(p(&["--version", "--json"]), Ok(Cli::Version { json: true }));
        assert_eq!(p(&["-h"]), Ok(Cli::Help));
        assert!(p(&["--json"]).is_err());
        let v: serde_json::Value = serde_json::from_str(&version_json()).unwrap();
        for k in ["version", "commit", "date", "protocol"] {
            assert!(v.get(k).is_some(), "{k}");
        }
    }

    #[test]
    fn check_config_takes_optional_path() {
        assert_eq!(
            p(&["--check-config"]),
            Ok(Cli::CheckConfig("config.yaml".into()))
        );
        assert_eq!(
            p(&["--check-config", "t.yaml"]),
            Ok(Cli::CheckConfig("t.yaml".into()))
        );
        assert_eq!(
            p(&["--config", "c.yaml", "--check-config"]),
            Ok(Cli::CheckConfig("c.yaml".into()))
        );
        assert_eq!(
            p(&["--check-config", "--config", "c.yaml"]),
            Ok(Cli::CheckConfig("c.yaml".into()))
        );
    }

    #[test]
    fn unknown_arguments_are_errors() {
        assert!(p(&["--nope"]).unwrap_err().contains("--nope"));
        assert!(p(&["foo"]).is_err());
        assert!(p(&["--agent", "-x"]).is_err());
    }
}
