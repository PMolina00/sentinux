//! Addon scheduler (kiosk and agent).
//!
//! `tick()` is called every second from a background task:
//! 1. every `addons.update_interval_sec` it rediscovers (manifests,
//!    activations, `custom_addons`, `addons.d/`), so adding or removing an addon
//!    needs no restart;
//! 2. it collects finished results;
//! 3. it launches the data addons that are due (each has its own interval),
//!    each in its own task, so a slow addon does not hold back the others. The
//!    same addon never runs twice at once.
//!
//! It only returns a snapshot when something changed (or there are new notices).
//! If the collector is dropped (config reload, agent shutdown) the tasks are
//! aborted and `kill_on_drop` plus the process-group guard kill the children.

use crate::addons::discover::{discover, Mode, Rejected};
use crate::addons::exec::{run_data, ExecEnv};
use crate::addons::{AddonSpec, AddonsSnapshot};
use crate::config::AddonsConfig;
use crate::models::{AddonData, AddonKind, AddonPayload};
use chrono::Local;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tokio::task::JoinSet;

/// How often the runtime calls `tick()`.
pub const ADDON_TICK: Duration = Duration::from_secs(1);

type RunResult = (String, Result<AddonPayload, String>);

#[derive(Default)]
struct State {
    discovered_at: Option<Instant>,
    specs: Vec<AddonSpec>,
    rejected: Vec<Rejected>,
    entries: HashMap<String, AddonData>,
    last_run: HashMap<String, Instant>,
    inflight: JoinSet<RunResult>,
    task_ids: HashMap<tokio::task::Id, String>,
    /// Notices already reported (re-reported if the problem goes away and comes back).
    reported: HashSet<String>,
    started: bool,
}

pub struct AddonCollector {
    config: AddonsConfig,
    mode: Mode,
    env: ExecEnv,
    state: Mutex<State>,
}

impl AddonCollector {
    pub fn new(config: AddonsConfig) -> Self {
        Self::with_mode(config, Mode::Kiosk)
    }

    pub fn with_mode(config: AddonsConfig, mode: Mode) -> Self {
        let env = ExecEnv::new(&config);
        Self {
            config,
            mode,
            env,
            state: Mutex::new(State::default()),
        }
    }

    /// Keeps the last known state (after a config reload the old data is still
    /// shown until the next run).
    pub fn with_seed(self, prev: &[AddonData]) -> Self {
        if let Ok(mut st) = self.state.try_lock() {
            st.entries = prev
                .iter()
                .filter(|a| !a.rejected)
                .map(|a| (a.id.clone(), a.clone()))
                .collect();
        }
        self
    }

    fn discovery_period(&self) -> Duration {
        Duration::from_secs(self.config.update_interval_sec.max(2))
    }

    pub async fn tick(&self) -> Option<AddonsSnapshot> {
        if !self.config.enabled {
            return None;
        }
        let mut st = self.state.lock().await;
        let now = Instant::now();
        let mut changed = false;
        let mut notices = Vec::new();

        let due = st
            .discovered_at
            .is_none_or(|t| now.duration_since(t) >= self.discovery_period());
        if due {
            let (cfg, mode) = (self.config.clone(), self.mode);
            let mut d = tokio::task::spawn_blocking(move || discover(&cfg, mode))
                .await
                .unwrap_or_default();
            if let Some(e) = self.env.config_error() {
                d.notices.push(e.to_string());
            }
            st.discovered_at = Some(now);
            let current: HashSet<String> = d.notices.iter().cloned().collect();
            for n in d.notices {
                if !st.reported.contains(&n) {
                    notices.push(n);
                }
            }
            st.reported = current;
            if d.specs != st.specs || d.rejected != st.rejected {
                changed = true;
            }
            let ids: HashSet<&str> = d.specs.iter().map(|s| s.id.as_str()).collect();
            st.entries.retain(|id, _| ids.contains(id.as_str()));
            st.last_run.retain(|id, _| ids.contains(id.as_str()));
            st.specs = d.specs;
            st.rejected = d.rejected;
        }

        while let Some(res) = st.inflight.try_join_next_with_id() {
            changed |= Self::absorb(&mut st, res);
        }

        // Launch the ones that are due (and not already running).
        let running: HashSet<String> = st.task_ids.values().cloned().collect();
        let to_launch: Vec<AddonSpec> = st
            .specs
            .iter()
            .filter(|s| s.kind == AddonKind::Data && !running.contains(&s.id))
            .filter(|s| {
                st.last_run
                    .get(&s.id)
                    .is_none_or(|t| now.duration_since(*t) >= s.interval)
            })
            .cloned()
            .collect();
        for spec in to_launch {
            st.last_run.insert(spec.id.clone(), now);
            let env = self.env.clone();
            let id = spec.id.clone();
            let handle = st.inflight.spawn(async move {
                let r = run_data(&env, &spec).await;
                (spec.id, r)
            });
            st.task_ids.insert(handle.id(), id);
        }

        // First pass: wait for the first round so the card is not shown empty
        // for a second.
        if !st.started {
            st.started = true;
            while let Some(res) = st.inflight.join_next_with_id().await {
                Self::absorb(&mut st, res);
            }
            changed = true;
        }

        if !changed && notices.is_empty() {
            return None;
        }
        Some(Self::snapshot(&st, notices))
    }

    /// Applies a finished result. Returns true if something changed.
    fn absorb(
        st: &mut State,
        res: Result<(tokio::task::Id, RunResult), tokio::task::JoinError>,
    ) -> bool {
        let (id, result) = match res {
            Ok((task, (id, r))) => {
                st.task_ids.remove(&task);
                (id, r)
            }
            Err(e) => {
                // The task panicked: free the addon and report it.
                let Some(id) = st.task_ids.remove(&e.id()) else {
                    return false;
                };
                (id, Err("the addon terminated unexpectedly".to_string()))
            }
        };
        let Some(spec) = st.specs.iter().find(|s| s.id == id).cloned() else {
            return false;
        };
        let entry = st
            .entries
            .entry(id.clone())
            .or_insert_with(|| base_entry(&spec));
        let now = Local::now();
        entry.name = spec.name.clone();
        entry.last_execution = Some(now);
        match result {
            Ok(payload) => {
                entry.payload = Some(payload);
                entry.is_active = true;
                entry.error_message = None;
                entry.last_success = Some(now);
                entry.stale_since = None;
                entry.consecutive_failures = 0;
            }
            Err(e) => {
                entry.is_active = false;
                entry.error_message = Some(e);
                entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
                if entry.payload.is_some() && entry.stale_since.is_none() {
                    entry.stale_since = Some(now);
                }
            }
        }
        true
    }

    fn snapshot(st: &State, notices: Vec<String>) -> AddonsSnapshot {
        let mut data: Vec<AddonData> = st
            .specs
            .iter()
            .filter(|s| s.kind == AddonKind::Data)
            .map(|s| {
                let mut d = st
                    .entries
                    .get(&s.id)
                    .cloned()
                    .unwrap_or_else(|| base_entry(s));
                // Current interval (may change when manifests are reloaded).
                d.interval_sec = Some(s.interval.as_secs());
                d
            })
            .collect();
        data.extend(st.rejected.iter().map(|r| AddonData {
            id: r.id.clone(),
            name: r.name.clone(),
            source: r.source.clone(),
            error_message: Some(format!("rejected: {}", r.reason)),
            rejected: true,
            ..Default::default()
        }));
        data.sort_by(|a, b| a.id.cmp(&b.id).then(a.rejected.cmp(&b.rejected)));
        for d in &mut data {
            d.sanitize();
        }
        let views = st
            .specs
            .iter()
            .filter(|s| s.kind == AddonKind::View)
            .cloned()
            .collect();
        AddonsSnapshot {
            data,
            views,
            notices,
        }
    }
}

fn base_entry(spec: &AddonSpec) -> AddonData {
    AddonData {
        id: spec.id.clone(),
        name: spec.name.clone(),
        source: spec.origin.label(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::addons::discover::tests::write_exec;
    use crate::addons::discover::tests::{cfg_in, tmp};

    #[tokio::test]
    async fn no_addons_gives_one_empty_snapshot_then_nothing() {
        let root = tmp("col-empty");
        let c = AddonCollector::new(cfg_in(&root));
        let first = c.tick().await.expect("first snapshot");
        assert!(first.data.is_empty() && first.views.is_empty() && first.notices.is_empty());
        assert!(
            c.tick().await.is_none(),
            "nothing is emitted without changes"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn runs_marks_stale_and_recovers() {
        let root = tmp("col-stale");
        let dir = root.join("addons.d");
        std::fs::create_dir_all(&dir).unwrap();
        let flag = root.join("fail");
        write_exec(
            &dir.join("ups.sh"),
            &format!(
                "#!/bin/sh\n[ -e {} ] && exit 4\necho '{{\"title\":\"UPS\",\"alerts\":[{{\"title\":\"x\",\"key\":\"k\"}}]}}'\n",
                flag.display()
            ),
        );
        let mut cfg = cfg_in(&root);
        cfg.update_interval_sec = 2;
        let c = AddonCollector::new(cfg);
        let s = c.tick().await.unwrap();
        assert_eq!(s.data.len(), 1);
        let a = &s.data[0];
        assert!(a.is_active && !a.is_stale() && a.last_success.is_some());
        assert_eq!(a.display_title(), "UPS");
        assert_eq!(a.interval_sec, Some(2), "interval used for freshness");
        // Failure: keeps the data, marked stale.
        std::fs::write(&flag, "").unwrap();
        c.state.lock().await.last_run.clear();
        let a = wait_for(&c, |a| a.is_stale() && a.consecutive_failures >= 1).await;
        assert!(a.error_message.as_deref().unwrap().contains("code 4"));
        // Recovers.
        std::fs::remove_file(&flag).unwrap();
        c.state.lock().await.last_run.clear();
        wait_for(&c, |a| !a.is_stale() && a.consecutive_failures == 0).await;
    }

    /// Waits (up to 10 s) for the first addon to meet the condition. The addon runs in the
    /// background: a fixed sleep fails now and then on a loaded machine.
    #[cfg(unix)]
    async fn wait_for(c: &AddonCollector, ok: impl Fn(&AddonData) -> bool) -> AddonData {
        let mut last: Option<AddonData> = None;
        for _ in 0..200 {
            if let Some(s) = c.tick().await {
                last = s.data.first().cloned();
            }
            if let Some(a) = last.as_ref().filter(|a| ok(a)) {
                return a.clone();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("expected state not reached: {last:?}");
    }

    #[tokio::test]
    async fn rejected_addons_are_visible_rows_and_notices_once() {
        let root = tmp("col-rejected");
        let mut cfg = cfg_in(&root);
        cfg.custom_addons.push(crate::config::CustomAddonConfig {
            id: "accion".into(),
            name: "Action".into(),
            command: crate::addons::CommandSpec::Line("x".into()),
            enabled: true,
            kind: AddonKind::Action,
            key: None,
            interval_sec: None,
            timeout_ms: None,
            max_output_bytes: None,
            max_session_sec: None,
            env: Default::default(),
        });
        cfg.update_interval_sec = 0;
        let c = AddonCollector::new(cfg);
        let s = c.tick().await.unwrap();
        assert_eq!(s.data.len(), 1);
        assert!(s.data[0].rejected);
        assert!(s.data[0]
            .error_message
            .as_deref()
            .unwrap()
            .contains("not supported"));
        assert_eq!(s.notices.len(), 1);
        // Rediscovery does not repeat the notice.
        c.state.lock().await.discovered_at = None;
        assert!(c.tick().await.is_none());
    }
}
