//! Pruebas de los addons de datos que lleva el repo (`addons/`): se ejecutan los
//! scripts de verdad con fixtures (por variable de entorno) y se comprueba que la
//! salida cumple el contrato v1 (`AddonPayload`) y las reglas de alerta.
//!
//! Los scripts python3 se omiten (con aviso) si el host de pruebas no tiene python3.

use crate::models::AddonPayload;
use std::path::{Path, PathBuf};
use std::process::Command;

fn addon_dir(id: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("addons")
        .join(id)
}

fn have(bin: &str) -> bool {
    Command::new(bin)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sentinux-script-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Ejecuta `<interprete> addons/<id>/run` con el entorno dado (más el estado en `state`).
fn run(interp: &str, id: &str, state: &Path, envs: &[(&str, &str)]) -> AddonPayload {
    let dir = addon_dir(id);
    let mut cmd = Command::new(interp);
    cmd.arg("run")
        .current_dir(&dir)
        .env("SENTINUX_STATE_DIR", state)
        .env("SENTINUX_ADDON_ID", id);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{id} salió con {:?}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let mut p: AddonPayload = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{id}: JSON fuera de contrato ({e}): {:?}", out.stdout));
    assert_eq!(p.api, Some(1), "{id}: falta api: 1");
    p.sanitize();
    p
}

fn metric<'a>(p: &'a AddonPayload, label: &str) -> &'a crate::models::AddonMetric {
    p.metrics
        .iter()
        .find(|m| m.label.starts_with(label))
        .unwrap_or_else(|| {
            panic!(
                "sin métrica '{label}': {:?}",
                p.metrics.iter().map(|m| &m.label).collect::<Vec<_>>()
            )
        })
}

fn alert_keys(p: &AddonPayload) -> Vec<String> {
    p.all_alerts()
        .map(|a| a.key.clone().unwrap_or_default())
        .collect()
}

// ------------------------------------------------------------------ smart

fn smart(state: &Path, fixture: &Path, extra: &[(&str, &str)]) -> AddonPayload {
    let mut envs = vec![
        ("SMART_FIXTURE", fixture.to_str().unwrap()),
        ("SMART_MOUNTS", "/ruta/que/no/existe"),
    ];
    envs.extend_from_slice(extra);
    run("python3", "smart", state, &envs)
}

#[test]
fn smart_healthy_disks_have_no_alerts() {
    if !have("python3") {
        eprintln!("python3 no disponible: se omite");
        return;
    }
    let state = tmp("smart-ok");
    let p = smart(&state, &addon_dir("smart").join("fixtures/ok"), &[]);
    assert_eq!(p.status, "ok");
    assert_eq!(p.all_alerts().count(), 0, "{:?}", alert_keys(&p));
    assert!(metric(&p, "sda").value.starts_with("OK · 32 °C · 11270 h"));
    // 16 reasignados estables: se muestran como info, sin alarmar
    let sect = metric(&p, "sda sectores");
    assert_eq!(sect.value, "realoc 16 · pend 0");
    assert_eq!(sect.status, crate::models::AddonMetricStatus::Info);
    assert_eq!(metric(&p, "sdb SAMSUNG").value, "OK · 30 °C · 29424 h");
}

#[test]
fn smart_failing_disk_is_critical() {
    if !have("python3") {
        return;
    }
    let state = tmp("smart-malo");
    let p = smart(&state, &addon_dir("smart").join("fixtures/malo"), &[]);
    assert_eq!(p.status, "critical");
    let keys = alert_keys(&p);
    assert!(keys.contains(&"falla_sdc".to_string()), "{keys:?}");
    assert!(keys.contains(&"pendientes_sdc".to_string()), "{keys:?}");
    assert!(metric(&p, "sdc sectores").value.contains("pend 3"));
}

#[test]
fn smart_alerts_when_reallocated_sectors_grow() {
    if !have("python3") {
        return;
    }
    let state = tmp("smart-crece");
    let fixtures = tmp("smart-crece-fx");
    let sda = std::fs::read_to_string(addon_dir("smart").join("fixtures/ok/sda.json")).unwrap();
    std::fs::write(fixtures.join("sda.json"), &sda).unwrap();
    // Primera pasada: fija la base, sin alerta
    let p = smart(&state, &fixtures, &[("SMART_NOW", "1000000")]);
    assert_eq!(p.all_alerts().count(), 0);
    // Crecen de 16 a 18
    let grown = sda.replace("\"value\": 16", "\"value\": 18");
    assert_ne!(grown, sda);
    std::fs::write(fixtures.join("sda.json"), grown).unwrap();
    let p = smart(&state, &fixtures, &[("SMART_NOW", "1000100")]);
    assert_eq!(alert_keys(&p), vec!["realloc_sda"]);
    assert_eq!(p.status, "warning");
    assert!(p.alerts[0].message.contains("16 -> 18"), "{:?}", p.alerts);
    // Sigue en alerta unos días y luego se calma (la base ya es 18)
    let p = smart(&state, &fixtures, &[("SMART_NOW", "1100000")]);
    assert_eq!(alert_keys(&p), vec!["realloc_sda"]);
    let p = smart(&state, &fixtures, &[("SMART_NOW", "2000000")]);
    assert_eq!(p.all_alerts().count(), 0);
}

#[test]
fn smart_degrades_cleanly_without_smartctl() {
    if !have("python3") {
        return;
    }
    let state = tmp("smart-sin");
    let p = run(
        "python3",
        "smart",
        &state,
        &[
            ("SMART_SMARTCTL", "smartctl-que-no-existe"),
            ("SMART_MOUNTS", "/ruta/que/no/existe"),
        ],
    );
    assert_eq!(p.status, "warning");
    assert_eq!(metric(&p, "SMART").value, "Falta smartctl");
}

// ----------------------------------------------------------------- restic

const NOW: i64 = 1_794_338_100; // 13 h después del último respaldo de la fixture

fn restic(fixture: &Path, now: i64, extra: &[(&str, &str)]) -> AddonPayload {
    let nube = addon_dir("restic").join("fixtures/respaldo-nube.json");
    let now = now.to_string();
    let mut envs = vec![
        ("RESTIC_FIXTURE", fixture.to_str().unwrap()),
        ("RESTIC_NUBE_JSON", nube.to_str().unwrap()),
        ("RESTIC_NOW", now.as_str()),
    ];
    envs.extend_from_slice(extra);
    // Carpeta de estado propia de cada llamada: los tests corren en paralelo y `tmp` la vacía,
    // así que compartirla hacía fallar algún test de vez en cuando
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    run(
        "python3",
        "restic",
        &tmp(&format!("restic-state-{n}")),
        &envs,
    )
}

fn nodo3_show() -> PathBuf {
    addon_dir("restic").join("fixtures/nodo3.show")
}

#[test]
fn restic_recent_backups_are_ok() {
    if !have("python3") {
        return;
    }
    let p = restic(&nodo3_show(), NOW, &[]);
    assert_eq!(p.status, "ok", "{:?}", alert_keys(&p));
    assert_eq!(metric(&p, "respaldo-nube").value, "OK hace 13 h");
    assert_eq!(metric(&p, "restic-backup").value, "OK hace 11 h");
    // Los checks semanales no han dejado marca tras el reinicio: solo el disparo del timer
    assert!(metric(&p, "restic-check").value.starts_with("Lanzado hace"));
    assert_eq!(metric(&p, "Drive usado").progress_percent, Some(2.4));
    assert_eq!(p.all_alerts().count(), 0);
}

#[test]
fn restic_alerts_when_last_success_is_too_old() {
    if !have("python3") {
        return;
    }
    // 40 h más tarde: pasan las 26 h (aviso) y el resumen de la nube queda obsoleto
    let p = restic(&nodo3_show(), NOW + 40 * 3600, &[]);
    assert_eq!(p.status, "warning");
    let keys = alert_keys(&p);
    for k in [
        "antiguo_respaldo-local",
        "antiguo_respaldo-nube",
        "antiguo_restic-backup",
        "nube_sin_datos",
    ] {
        assert!(keys.contains(&k.to_string()), "{k} en {keys:?}");
    }
    // Pasadas 3 x 26 h es crítico
    let p = restic(&nodo3_show(), NOW + 100 * 3600, &[]);
    assert_eq!(p.status, "critical");
}

#[test]
fn restic_failed_service_is_critical() {
    if !have("python3") {
        return;
    }
    let text = std::fs::read_to_string(nodo3_show()).unwrap();
    let broken: Vec<String> = text
        .split("\n\n")
        .map(|b| {
            if b.contains("Id=respaldo-nube.service") {
                b.replace("Result=success", "Result=exit-code")
                    .replace("ActiveState=inactive", "ActiveState=failed")
                    .replace("ExecMainStatus=0", "ExecMainStatus=1")
            } else {
                b.to_string()
            }
        })
        .collect();
    let fx = tmp("restic-fallo").join("fallo.show");
    std::fs::write(&fx, broken.join("\n\n")).unwrap();
    let p = restic(&fx, NOW, &[]);
    assert_eq!(p.status, "critical");
    assert_eq!(alert_keys(&p), vec!["fallo_respaldo-nube"]);
    assert!(metric(&p, "respaldo-nube").value.starts_with("FALLÓ"));
    assert_eq!(metric(&p, "respaldo-local").value, "OK hace 13 h");
}

#[test]
fn restic_without_matching_units_says_so() {
    if !have("python3") {
        return;
    }
    let p = restic(
        &nodo3_show(),
        NOW,
        &[
            ("RESTIC_UNITS", "no-existe"),
            ("RESTIC_CHECK_UNITS", ""),
            ("RESTIC_NUBE_JSON", "/ruta/que/no/existe.json"),
        ],
    );
    assert_eq!(p.status, "info");
    assert!(metric(&p, "Respaldos").value.contains("Sin unidades"));
}

// ----------------------------------------------------------- respaldo-nube

#[test]
fn respaldo_nube_reads_the_cache_and_flags_stale_data() {
    if !have("sh") || !have("flock") {
        eprintln!("sh/flock no disponibles: se omite");
        return;
    }
    let fx = addon_dir("restic").join("fixtures/respaldo-nube.json");
    // Caché fresca con un "generado" reciente: se devuelve tal cual
    let state = tmp("nube-ok");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let text = std::fs::read_to_string(&fx)
        .unwrap()
        .replace("1794338016", &now.to_string());
    std::fs::write(state.join("respaldo-nube.json"), &text).unwrap();
    let p = run("sh", "respaldo-nube", &state, &[]);
    assert_eq!(p.status, "ok");
    assert_eq!(p.title, "Respaldo cifrado · Google Drive");
    assert_eq!(metric(&p, "Último respaldo").value, "OK hace 13 h");
    // "generado" viejo: aviso de que nodo3 no actualiza
    let state = tmp("nube-viejo");
    std::fs::write(
        state.join("respaldo-nube.json"),
        std::fs::read(&fx).unwrap(),
    )
    .unwrap();
    let p = run("sh", "respaldo-nube", &state, &[]);
    assert_eq!(p.status, "warning");
    assert_eq!(alert_keys(&p), vec!["sin_datos"]);
    assert!(metric(&p, "Estado")
        .value
        .starts_with("Sin datos de nodo3 hace"));
    // Sin caché ni origen: "Esperando datos", sin colgarse
    let state = tmp("nube-vacio");
    let p = run(
        "sh",
        "respaldo-nube",
        &state,
        &[("RESPALDO_NUBE_SRC", "/ruta/que/no/existe.json")],
    );
    assert_eq!(metric(&p, "Estado").value, "Esperando datos de nodo3");
}

// ----------------------------------------------------------------- adguard

#[test]
fn adguard_finds_credentials_under_sentinux_config_dir() {
    if !have("python3") {
        return;
    }
    let cfg = tmp("adguard-cfg");
    let state = tmp("adguard-state");
    // Sin archivo en ningún sitio: aviso de configuración (no el legado /opt/sentinux)
    let nowhere = [
        ("SENTINUX_CONFIG_DIR", cfg.to_str().unwrap()),
        ("ADGUARD_ENV", ""),
    ];
    if !Path::new("/opt/sentinux/adguard.env").exists() {
        let p = run("sh", "adguard", &state, &nowhere);
        assert_eq!(p.status, "warning");
        assert_eq!(metric(&p, "Config").value, "Falta adguard.env");
    }
    // Con $SENTINUX_CONFIG_DIR/adguard.env se usa: AdGuard no responde (puerto 1) -> crítico
    std::fs::write(
        cfg.join("adguard.env"),
        "ADGUARD_URL=http://127.0.0.1:1\nADGUARD_USER=u\nADGUARD_PASS=p\n",
    )
    .unwrap();
    let p = run("sh", "adguard", &state, &nowhere);
    assert_eq!(p.status, "critical");
    assert_eq!(alert_keys(&p), vec!["caido"]);
}
