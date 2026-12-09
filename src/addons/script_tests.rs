//! Tests for the data addons shipped in the repo (`addons/`): the real scripts are run
//! with fixtures (selected through environment variables) and their output is checked
//! against the v1 contract (`AddonPayload`) and the alert rules.
//!
//! The python3 scripts are skipped (with a notice) if the test host has no python3.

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

/// Runs `<interpreter> addons/<id>/run` with the given environment (plus the state dir `state`).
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
        "{id} exited with {:?}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let mut p: AddonPayload = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{id}: JSON outside the contract ({e}): {:?}", out.stdout));
    assert_eq!(p.api, Some(1), "{id}: missing api: 1");
    p.sanitize();
    p
}

fn metric<'a>(p: &'a AddonPayload, label: &str) -> &'a crate::models::AddonMetric {
    p.metrics
        .iter()
        .find(|m| m.label.starts_with(label))
        .unwrap_or_else(|| {
            panic!(
                "no metric '{label}': {:?}",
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
        ("SMART_MOUNTS", "/path/that/does/not/exist"),
    ];
    envs.extend_from_slice(extra);
    run("python3", "smart", state, &envs)
}

#[test]
fn smart_healthy_disks_have_no_alerts() {
    if !have("python3") {
        eprintln!("python3 not available: skipping");
        return;
    }
    let state = tmp("smart-ok");
    let p = smart(&state, &addon_dir("smart").join("fixtures/ok"), &[]);
    assert_eq!(p.status, "ok");
    assert_eq!(p.all_alerts().count(), 0, "{:?}", alert_keys(&p));
    assert!(metric(&p, "sda").value.starts_with("OK · 32 °C · 11270 h"));
    // 16 stable reallocated sectors: shown as info, no alarm
    let sect = metric(&p, "sda sectors");
    assert_eq!(sect.value, "realloc 16 · pend 0");
    assert_eq!(sect.status, crate::models::AddonMetricStatus::Info);
    assert_eq!(metric(&p, "sdb SAMSUNG").value, "OK · 30 °C · 29424 h");
}

#[test]
fn smart_failing_disk_is_critical() {
    if !have("python3") {
        return;
    }
    let state = tmp("smart-bad");
    let p = smart(&state, &addon_dir("smart").join("fixtures/bad"), &[]);
    assert_eq!(p.status, "critical");
    let keys = alert_keys(&p);
    assert!(keys.contains(&"falla_sdc".to_string()), "{keys:?}");
    assert!(keys.contains(&"pendientes_sdc".to_string()), "{keys:?}");
    assert!(metric(&p, "sdc sectors").value.contains("pend 3"));
}

#[test]
fn smart_alerts_when_reallocated_sectors_grow() {
    if !have("python3") {
        return;
    }
    let state = tmp("smart-grows");
    let fixtures = tmp("smart-grows-fx");
    let sda = std::fs::read_to_string(addon_dir("smart").join("fixtures/ok/sda.json")).unwrap();
    std::fs::write(fixtures.join("sda.json"), &sda).unwrap();
    // First pass: sets the baseline, no alert
    let p = smart(&state, &fixtures, &[("SMART_NOW", "1000000")]);
    assert_eq!(p.all_alerts().count(), 0);
    // Grows from 16 to 18
    let grown = sda.replace("\"value\": 16", "\"value\": 18");
    assert_ne!(grown, sda);
    std::fs::write(fixtures.join("sda.json"), grown).unwrap();
    let p = smart(&state, &fixtures, &[("SMART_NOW", "1000100")]);
    assert_eq!(alert_keys(&p), vec!["realloc_sda"]);
    assert_eq!(p.status, "warning");
    assert!(p.alerts[0].message.contains("16 -> 18"), "{:?}", p.alerts);
    // Stays alerting for a few days, then calms down (the baseline is now 18)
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
    let state = tmp("smart-no-smartctl");
    let p = run(
        "python3",
        "smart",
        &state,
        &[
            ("SMART_SMARTCTL", "smartctl-que-no-existe"),
            ("SMART_MOUNTS", "/path/that/does/not/exist"),
        ],
    );
    assert_eq!(p.status, "warning");
    assert_eq!(metric(&p, "SMART").value, "smartctl missing");
}

// ----------------------------------------------------------------- restic

const NOW: i64 = 1_794_338_100; // 13 h after the last backup in the fixture

fn restic(fixture: &Path, now: i64, extra: &[(&str, &str)]) -> AddonPayload {
    let nube = addon_dir("restic").join("fixtures/respaldo-nube.json");
    let now = now.to_string();
    let mut envs = vec![
        ("RESTIC_FIXTURE", fixture.to_str().unwrap()),
        ("RESTIC_NUBE_JSON", nube.to_str().unwrap()),
        ("RESTIC_NOW", now.as_str()),
    ];
    envs.extend_from_slice(extra);
    // Each call gets its own state dir: tests run in parallel and `tmp` empties it,
    // so sharing one would make tests fail intermittently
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
    assert_eq!(metric(&p, "respaldo-nube").value, "OK 13 h ago");
    assert_eq!(metric(&p, "restic-backup").value, "OK 11 h ago");
    // The weekly checks left no mark after the reboot: only the timer trigger
    assert!(metric(&p, "restic-check").value.starts_with("Triggered"));
    assert_eq!(metric(&p, "Drive used").progress_percent, Some(2.4));
    assert_eq!(p.all_alerts().count(), 0);
}

#[test]
fn restic_alerts_when_last_success_is_too_old() {
    if !have("python3") {
        return;
    }
    // 40 h later: past 26 h (warning) and the cloud summary becomes stale
    let p = restic(&nodo3_show(), NOW + 40 * 3600, &[]);
    assert_eq!(p.status, "warning");
    let keys = alert_keys(&p);
    for k in [
        "antiguo_respaldo-local",
        "antiguo_respaldo-nube",
        "antiguo_restic-backup",
        "nube_sin_datos",
    ] {
        assert!(keys.contains(&k.to_string()), "{k} in {keys:?}");
    }
    // Past 3 x 26 h it is critical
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
    let fx = tmp("restic-fail").join("fail.show");
    std::fs::write(&fx, broken.join("\n\n")).unwrap();
    let p = restic(&fx, NOW, &[]);
    assert_eq!(p.status, "critical");
    assert_eq!(alert_keys(&p), vec!["fallo_respaldo-nube"]);
    assert!(metric(&p, "respaldo-nube").value.starts_with("FAILED"));
    assert_eq!(metric(&p, "respaldo-local").value, "OK 13 h ago");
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
    assert!(metric(&p, "Backups").value.contains("No backup units"));
}

// ----------------------------------------------------------- respaldo-nube

#[test]
fn respaldo_nube_reads_the_cache_and_flags_stale_data() {
    if !have("sh") || !have("flock") {
        eprintln!("sh/flock no disponibles: se omite");
        return;
    }
    let fx = addon_dir("restic").join("fixtures/respaldo-nube.json");
    // Fresh cache with a recent "generado": returned as is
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
    assert_eq!(p.title, "Encrypted backup · Google Drive");
    assert_eq!(metric(&p, "Last backup").value, "OK 13 h ago");
    // Old "generado": warns that nodo3 is not updating
    let state = tmp("nube-old");
    std::fs::write(
        state.join("respaldo-nube.json"),
        std::fs::read(&fx).unwrap(),
    )
    .unwrap();
    let p = run("sh", "respaldo-nube", &state, &[]);
    assert_eq!(p.status, "warning");
    assert_eq!(alert_keys(&p), vec!["sin_datos"]);
    assert!(metric(&p, "Status")
        .value
        .starts_with("No data from nodo3 for"));
    // No cache and no source: "Waiting for data", without hanging
    let state = tmp("nube-empty");
    let p = run(
        "sh",
        "respaldo-nube",
        &state,
        &[("RESPALDO_NUBE_SRC", "/ruta/que/no/existe.json")],
    );
    assert_eq!(metric(&p, "Status").value, "Waiting for data from nodo3");
}

// ----------------------------------------------------------------- adguard

#[test]
fn adguard_finds_credentials_under_sentinux_config_dir() {
    if !have("python3") {
        return;
    }
    let cfg = tmp("adguard-cfg");
    let state = tmp("adguard-state");
    // No file anywhere: configuration warning (not the legacy /opt/sentinux one)
    let nowhere = [
        ("SENTINUX_CONFIG_DIR", cfg.to_str().unwrap()),
        ("ADGUARD_ENV", ""),
    ];
    if !Path::new("/opt/sentinux/adguard.env").exists() {
        let p = run("sh", "adguard", &state, &nowhere);
        assert_eq!(p.status, "warning");
        assert_eq!(metric(&p, "Config").value, "Missing adguard.env");
    }
    // With $SENTINUX_CONFIG_DIR/adguard.env it is used: AdGuard does not answer (port 1) -> critical
    std::fs::write(
        cfg.join("adguard.env"),
        "ADGUARD_URL=http://127.0.0.1:1\nADGUARD_USER=u\nADGUARD_PASS=p\n",
    )
    .unwrap();
    let p = run("sh", "adguard", &state, &nowhere);
    assert_eq!(p.status, "critical");
    assert_eq!(alert_keys(&p), vec!["caido"]);
}
