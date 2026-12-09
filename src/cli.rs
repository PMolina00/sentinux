//! Argumentos de línea de comandos: parseo estricto, a mano y sin efectos
//! (función pura, probada abajo). `main` ejecuta el resultado.

pub const DEFAULT_CONFIG: &str = "config.yaml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOpts {
    pub agent: bool,
    pub port: Option<u16>,
    pub config: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cli {
    Run(RunOpts),
    Help,
    Version {
        json: bool,
    },
    /// Valida la configuración (ruta dada o la de `--config`/por defecto)
    CheckConfig(String),
}

/// `args` sin el nombre del programa. Error = mensaje para mostrar con la ayuda (código 2).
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
            // "agent" sin guiones se aceptaba antes; se mantiene como alias
            "--agent" | "agent" => agent = true,
            "-p" | "--port" => {
                let v = it.next().ok_or("--port requiere un número de puerto")?;
                if port.is_some() {
                    return Err("--port repetido".into());
                }
                port = Some(
                    v.parse::<u16>()
                        .map_err(|_| format!("puerto inválido: '{v}' (se esperaba 0-65535)"))?,
                );
            }
            "-c" | "--config" => {
                let v = it.next().ok_or("--config requiere una ruta")?;
                if config.is_some() {
                    return Err("--config repetido".into());
                }
                config = Some(v.clone());
            }
            "--check-config" => {
                if check.is_some() {
                    return Err("--check-config repetido".into());
                }
                // Ruta opcional: solo si el siguiente argumento no es una opción
                let path = it.next_if(|n| !n.starts_with('-')).cloned();
                check = Some(path);
            }
            other => return Err(format!("argumento desconocido: '{other}'")),
        }
    }

    if json && !version {
        return Err("--json solo se usa con --version".into());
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
        config: config.unwrap_or_else(|| DEFAULT_CONFIG.to_string()),
    }))
}

/// Salida de `--version --json`.
pub fn version_json() -> String {
    serde_json::json!({
        "version": crate::version::VERSION,
        "commit": crate::version::GIT_COMMIT,
        "date": crate::version::BUILD_DATE,
        "protocol": crate::models::remote_node::PROTOCOL_VERSION,
    })
    .to_string()
}

pub const HELP: &str = "Sentinux - Monitor Gráfico y Salvapantalla Ambiental de Servidores Linux

MODO DE USO:
  sentinux [OPCIONES]

OPCIONES:
  -h, --help              Muestra este mensaje de ayuda
  -v, --version           Muestra la versión (con --json: version, commit, fecha, protocolo)
      --agent             Ejecuta en modo Agente Daemon ultra-ligero (para nodos remotos)
  -p, --port <PUERTO>     Puerto del agente (por defecto 9095)
  -c, --config <RUTA>     Archivo de configuración (por defecto config.yaml)
      --check-config [RUTA]  Valida el YAML y sale (0 = válido, 2 = inválido); no toca la terminal

CONTROLES INTERACTIVOS (MODO TUI):
  q, Esc      Salir inmediatamente del programa y volver a la consola
  c           Abrir editor interactivo de configuración y preferencias
  Tab, 1-9    Cambiar entre pestañas (Servidor Local y Nodos Remotos)
  s, Espacio  Modo salvapantalla ambiental (reloj gigante y alertas)
  +, -        Ajustar brillo de pantalla (si está soportado por hardware)
  R (Config)  Releer config.yaml y aplicarlo sin reiniciar
  Ctrl+R      (en Config) Reiniciar el proceso (solo Linux)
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
        })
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
        assert!(p(&["--port", "abc"]).unwrap_err().contains("puerto"));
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
