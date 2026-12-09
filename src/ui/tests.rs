//! Layout tests with ratatui's test backend: each view is drawn at the
//! reference sizes (80x24, 120x40 and a 227x54 panel) without panicking and
//! showing its key texts.

use crate::app::{App, AskPhase, Tab, ViewMode};
use crate::config::{AppConfig, RemoteServerConfig};
use crate::models::{
    AssistantFeed, DiskMetrics, FeedAgendaItem, FeedHealth, FeedHealthItem, FeedNotification,
    FeedTask, ItemKind, ProcessInfo, RemoteNodeMetrics, SystemMetrics,
};
use chrono::Local;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::time::{Duration, Instant};

const SIZES: [(u16, u16); 3] = [(80, 24), (120, 40), (227, 54)];

fn sample_system(host: &str) -> SystemMetrics {
    SystemMetrics {
        hostname: host.to_string(),
        cpu_global_usage: 42.0,
        ram_used_percent: 61.0,
        ram_total_bytes: 3 << 30,
        ram_used_bytes: 2 << 30,
        uptime_seconds: 90_000,
        docker_active: true,
        docker_running_count: 6,
        ..Default::default()
    }
}

fn sample_disk() -> DiskMetrics {
    DiskMetrics {
        label: "OS".into(),
        mount_point: "/".into(),
        total_bytes: 100 << 30,
        used_bytes: 43 << 30,
        free_bytes: 57 << 30,
        used_percent: 43.0,
        is_network: false,
        is_accessible: true,
        temperature_celsius: None,
        status_text: "OK".into(),
    }
}

fn sample_app() -> App {
    let mut config = AppConfig {
        language: "es".into(),
        ..Default::default()
    };
    config.ui.icon_style = "unicode".into();
    config.remote_nodes.enabled = true;
    config.remote_nodes.servers = vec![
        RemoteServerConfig {
            id: "nodo3-server".into(),
            name: "Nodo3 Server".into(),
            address: "http://10.0.0.3:9095".into(),
            alert_on_disconnect: true,
            token: None,
        },
        RemoteServerConfig {
            id: "nodo4-server".into(),
            name: "Nodo4 Cloud".into(),
            address: "http://10.0.0.4:9095".into(),
            alert_on_disconnect: true,
            token: Some("t".into()),
        },
    ];
    config.assistant.enabled = true;
    config.assistant.node_id = "nodo4-server".into();
    config.assistant.write_token = Some("write".into());

    let mut app = App::new(config);
    app.system = sample_system("nodo1-server");
    app.disks = vec![sample_disk()];

    let mut nodo3 = RemoteNodeMetrics::new_offline(
        "nodo3-server".into(),
        "Nodo3 Server".into(),
        "http://10.0.0.3:9095".into(),
        true,
    );
    nodo3.is_online = true;
    nodo3.latency_ms = Some(3.2);
    nodo3.last_seen = Some(Local::now());
    nodo3.error_message = None;
    nodo3.system = Some(sample_system("nodo3-server"));
    nodo3.disks = vec![sample_disk()];
    let mut nodo4 = RemoteNodeMetrics::new_offline(
        "nodo4-server".into(),
        "Nodo4 Cloud".into(),
        "http://10.0.0.4:9095".into(),
        true,
    );
    nodo4.error_message = Some("Token inválido o ausente (HTTP 401)".into());
    app.remote_nodes = vec![nodo3, nodo4];
    for _ in 0..30 {
        app.record_system_sample();
        app.record_remote_samples();
    }

    let now = Local::now();
    app.assistant.feed = Some(AssistantFeed {
        version: 1,
        generated_at: now.to_rfc3339(),
        briefing: Some("Día despejado; backup pendiente.".into()),
        weather: None,
        agenda: vec![FeedAgendaItem {
            time: (now + chrono::Duration::minutes(5)).to_rfc3339(),
            title: "Reunión de prueba".into(),
            all_day: false,
            source: "vault".into(),
            ..Default::default()
        }],
        tasks: vec![FeedTask {
            title: "Cambiar disco de nodo3".into(),
            due: Some("2026-01-02".into()),
            done: false,
            source: "Tareas del día".into(),
            ..Default::default()
        }],
        notifications: vec![FeedNotification {
            time: now.to_rfc3339(),
            title: "Disco nodo3".into(),
            body: "16 sectores reasignados".into(),
            severity: "warning".into(),
            source: "server".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    app
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn press(app: &mut App, c: char) {
    app.handle_key_event(key(KeyCode::Char(c)));
}

/// Feed v2: ids, health, briefing source, one critical item and an event with `start`.
fn sample_v2(app: &mut App) {
    let now = Local::now();
    app.assistant.feed = Some(AssistantFeed {
        version: 2,
        generated_at: now.to_rfc3339(),
        briefing: Some("Todo bien salvo el disco de nodo3.".into()),
        briefing_source: Some("llm".into()),
        briefing_generated_at: Some(now.to_rfc3339()),
        health: Some(FeedHealth {
            items: vec![
                FeedHealthItem {
                    name: "OpenClaw gateway".into(),
                    status: "ok".into(),
                    detail: String::new(),
                },
                FeedHealthItem {
                    name: "Disco nodo3".into(),
                    status: "warn".into(),
                    detail: "85%".into(),
                },
                FeedHealthItem {
                    name: "Backup".into(),
                    status: "error".into(),
                    detail: "falló anoche".into(),
                },
            ],
        }),
        agenda: vec![FeedAgendaItem {
            time: "HH:MM".into(),
            start: Some((now + chrono::Duration::minutes(80)).to_rfc3339()),
            title: "Dentista".into(),
            ..Default::default()
        }],
        notifications: vec![
            FeedNotification {
                id: Some("n-aaaaaaaaaaaa".into()),
                title: "Aviso de disco".into(),
                body: "nodo3 85%".into(),
                severity: "warning".into(),
                ..Default::default()
            },
            FeedNotification {
                id: Some("n-bbbbbbbbbbbb".into()),
                title: "Servicio caído".into(),
                body: "jellyfin no responde desde hace 10 minutos".into(),
                severity: "critical".into(),
                ..Default::default()
            },
        ],
        tasks: vec![
            FeedTask {
                id: Some("t-111111111111".into()),
                title: "Renovar dominio".into(),
                due: Some("2026-12-31".into()),
                ..Default::default()
            },
            FeedTask {
                id: Some("t-222222222222".into()),
                title: "Revisar backups".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    });
}

/// Draws the app and returns the screen contents as text.
fn draw(app: &App, (w, h): (u16, u16)) -> String {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
    terminal.draw(|f| super::render(f, app)).unwrap();
    let buffer = terminal.backend().buffer().clone();
    let mut out = String::new();
    for y in 0..h {
        for x in 0..w {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

fn select(app: &mut App, tab: Tab) {
    app.active_tab = app.tabs().iter().position(|t| *t == tab).unwrap();
}

#[test]
fn tabs_include_nodes_and_assistant_in_order() {
    let app = sample_app();
    assert_eq!(
        app.tabs(),
        vec![
            Tab::Local,
            Tab::Remote(0),
            Tab::Remote(1),
            Tab::Nodes,
            Tab::Assistant
        ]
    );
}

#[test]
fn dashboard_renders_at_all_sizes() {
    let app = sample_app();
    for size in SIZES {
        let screen = draw(&app, size);
        assert!(screen.contains("SALIR"), "key bar at {size:?}");
        assert!(
            screen.contains("Nodo3 Server"),
            "remote node at {size:?}:
{screen}"
        );
    }
    let wide = draw(&app, (227, 54));
    assert!(wide.contains("TENDENCIAS"), "trends on the wide panel");
    assert!(wide.contains("Nodo4 Cloud"));
}

#[test]
fn nodes_view_renders_grid() {
    let mut app = sample_app();
    select(&mut app, Tab::Nodes);
    for size in SIZES {
        let screen = draw(&app, size);
        assert!(screen.contains("NODO1-SERVER"), "local node at {size:?}");
        assert!(screen.contains("NODO3 SERVER"), "nodo3 at {size:?}");
    }
    let wide = draw(&app, (227, 54));
    assert!(wide.contains("NODO4 CLOUD"));
    assert!(wide.contains("FALLO"));
    assert!(wide.contains("HTTP 401"));
}

#[test]
fn assistant_view_renders_feed() {
    let mut app = sample_app();
    select(&mut app, Tab::Assistant);
    for size in SIZES {
        let screen = draw(&app, size);
        assert!(
            screen.contains("NOTIFICACIONES"),
            "notifications at {size:?}"
        );
        assert!(screen.contains("AGENDA"), "agenda at {size:?}");
    }
    let wide = draw(&app, (227, 54));
    assert!(wide.contains("Día despejado"));
    assert!(wide.contains("Disco nodo3"));
    assert!(wide.contains("ATRASADA"), "overdue task marked");
    assert!(wide.contains("Reunión de prueba"));
    assert!(wide.contains("generado hace"));
}

#[test]
fn assistant_view_without_feed_shows_message() {
    let mut app = sample_app();
    app.assistant.feed = None;
    app.assistant.error = Some("No connection to the assistant agent".into());
    select(&mut app, Tab::Assistant);
    let screen = draw(&app, (120, 40));
    assert!(screen.contains("Todavía no hay feed"));
    assert!(screen.contains("No connection"));
}

#[test]
fn remote_node_view_renders() {
    let mut app = sample_app();
    select(&mut app, Tab::Remote(0));
    for size in SIZES {
        draw(&app, size);
    }
    select(&mut app, Tab::Remote(1));
    let screen = draw(&app, (120, 40));
    assert!(screen.contains("FALLO"));
}

#[test]
fn standby_rotates_through_pages() {
    let mut app = sample_app();
    app.view_mode = ViewMode::Standby;
    app.config.ui.standby_rotate_seconds = 10;
    // Page 0: clock; 1: nodes; 2: assistant
    let pages = [(0, "STANDBY"), (10, "Nodo3 Server"), (20, "NOTIFICACIONES")];
    for (offset, expected) in pages {
        app.standby_since = Instant::now()
            .checked_sub(Duration::from_secs(offset))
            .unwrap();
        for size in SIZES {
            draw(&app, size);
        }
        let screen = draw(&app, (227, 54)).to_uppercase();
        assert!(
            screen.contains(&expected.to_uppercase()),
            "page +{offset}s should show {expected}"
        );
    }
}

#[test]
fn standby_without_rotation_stays_on_clock() {
    let mut app = sample_app();
    app.config.ui.standby_rotate_seconds = 0;
    app.standby_since = Instant::now().checked_sub(Duration::from_secs(25)).unwrap();
    assert_eq!(app.standby_page(), crate::app::StandbyPage::Clock);
}

#[test]
fn assistant_v2_renders_health_cursor_and_source() {
    let mut app = sample_app();
    sample_v2(&mut app);
    select(&mut app, Tab::Assistant);
    for size in SIZES {
        let screen = draw(&app, size);
        assert!(screen.contains("Salud"), "health line at {size:?}");
        assert!(screen.contains("Backup"), "failing item at {size:?}");
        assert!(screen.contains("PREGUNTAR"), "assistant bar at {size:?}");
        assert!(screen.contains("IA"), "briefing source at {size:?}");
        assert!(screen.contains("generado hace"), "age at {size:?}");
    }
    let wide = draw(&app, (120, 40));
    assert!(wide.contains("en 1 h 19 min") || wide.contains("en 1 h 20 min"));
    // With an item selected the selection mark shows at every size
    press(&mut app, 'j');
    for size in SIZES {
        assert!(
            draw(&app, size).contains("▸ "),
            "selection cursor at {size:?}"
        );
    }
}

#[test]
fn selection_moves_and_hides_optimistically_then_restores_on_failure() {
    let mut app = sample_app();
    sample_v2(&mut app);
    select(&mut app, Tab::Assistant);

    // Order: critical, warning, tasks by due date (dated before undated)
    let items = app.visible_items();
    assert_eq!(items.len(), 4);
    assert_eq!(items[0].id.as_deref(), Some("n-bbbbbbbbbbbb"));
    // With no current selection nothing acts until the user moves
    assert!(app.selected_item().is_none());
    press(&mut app, 'a');
    assert_eq!(
        app.visible_items().len(),
        4,
        "Enter/a/x do not act without moving"
    );
    app.handle_key_event(key(KeyCode::Down));
    assert_eq!(
        app.selected_item().unwrap().id.as_deref(),
        Some("n-bbbbbbbbbbbb")
    );

    app.handle_key_event(key(KeyCode::Down));
    press(&mut app, 'j');
    assert_eq!(app.selected_item().unwrap().kind, ItemKind::Task);
    press(&mut app, 'k');
    assert_eq!(
        app.selected_item().unwrap().id.as_deref(),
        Some("n-aaaaaaaaaaaa")
    );
    // does not go past the ends
    for _ in 0..10 {
        app.handle_key_event(key(KeyCode::Up));
    }
    assert_eq!(
        app.selected_item().unwrap().id.as_deref(),
        Some("n-bbbbbbbbbbbb")
    );

    // `x` does not act on a notification
    press(&mut app, 'x');
    assert_eq!(app.visible_items().len(), 4);

    // Optimistic ack: disappears at once...
    press(&mut app, 'a');
    assert_eq!(app.visible_items().len(), 3);
    assert!(!app.has_critical());
    // ...and since no agent is configured the request fails: it comes back with a toast
    app.poll_assist();
    assert_eq!(app.visible_items().len(), 4);
    assert!(app.has_critical());
    let toast = app.assist.toast.as_ref().expect("error toast");
    assert!(toast.is_error);
    let screen = draw(&app, (120, 40));
    assert!(screen.contains("vuelve a aparecer"), "{screen}");
}

#[test]
fn selection_survives_a_refresh_that_reorders_items() {
    let mut app = sample_app();
    sample_v2(&mut app);
    select(&mut app, Tab::Assistant);
    press(&mut app, 'j');
    press(&mut app, 'j');
    let before = app.selected_item().unwrap().id;
    // a new feed arrives with an extra critical item at the top
    let feed = app.assistant.feed.as_mut().unwrap();
    feed.notifications.insert(
        0,
        FeedNotification {
            id: Some("n-cccccccccccc".into()),
            title: "Otra crítica".into(),
            severity: "critical".into(),
            ..Default::default()
        },
    );
    assert_eq!(app.selected_item().unwrap().id, before);
}

#[test]
fn items_without_id_cannot_be_acted_on() {
    let mut app = sample_app(); // feed v1: no ids
    select(&mut app, Tab::Assistant);
    assert_eq!(app.visible_items().len(), 2);
    press(&mut app, 'j');
    press(&mut app, 'a');
    assert_eq!(app.visible_items().len(), 2, "nothing is hidden");
    assert!(app.assist.toast.as_ref().is_some_and(|t| t.is_error));
    for size in SIZES {
        draw(&app, size);
    }
}

#[test]
fn ask_modal_captures_keys_and_esc_does_not_quit() {
    let mut app = sample_app();
    sample_v2(&mut app);
    select(&mut app, Tab::Assistant);
    press(&mut app, 'p');
    assert!(app.assist.ask.open);
    for size in SIZES {
        let screen = draw(&app, size);
        assert!(screen.contains("PREGUNTAR"), "title at {size:?}");
        assert!(
            screen.contains("Resumime el día"),
            "suggestions at {size:?}"
        );
    }

    // Letters type: q, s, c, 1 are not global shortcuts here
    for c in "qsc1 ?".chars() {
        press(&mut app, c);
    }
    assert_eq!(app.assist.ask.input, "qsc1 ?");
    assert!(app.running);
    assert_eq!(app.view_mode, ViewMode::Dashboard);
    assert_eq!(app.current_tab(), Tab::Assistant);
    assert!(!app.show_help);

    app.handle_key_event(key(KeyCode::Backspace));
    assert_eq!(app.assist.ask.input, "qsc1 ");
    assert!(draw(&app, (80, 24)).contains("qsc1"));

    // Esc closes the modal without quitting
    app.handle_key_event(key(KeyCode::Esc));
    assert!(!app.assist.ask.open);
    assert!(app.running);
    // now Esc asks for confirmation (does not quit directly); q confirms
    app.handle_key_event(key(KeyCode::Esc));
    assert!(app.running && app.quit_pending.is_some());
    app.handle_key_event(key(KeyCode::Char('q')));
    assert!(!app.running);
}

#[test]
fn ask_modal_limits_length_and_presets_fill_the_prompt() {
    let mut app = sample_app();
    select(&mut app, Tab::Assistant);
    press(&mut app, '/');
    assert!(app.assist.ask.open);
    for _ in 0..600 {
        press(&mut app, 'x');
    }
    assert_eq!(app.assist.ask.input.chars().count(), 500);
    assert!(draw(&app, (80, 24)).contains("500/500"));

    // Down picks the first suggestion, Up wraps to the last
    app.handle_key_event(key(KeyCode::Down));
    assert_eq!(app.assist.ask.input, "¿Cómo está el homelab?");
    app.handle_key_event(key(KeyCode::Up));
    assert_eq!(app.assist.ask.input, "¿Qué tengo pendiente?");
}

#[test]
fn ask_without_agent_reports_error_and_retry_returns_to_input() {
    let mut app = sample_app();
    select(&mut app, Tab::Assistant);
    press(&mut app, 'p');
    // Alt+2 sends the second preset directly; with no client configured it fails at once
    app.handle_key_event(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::ALT));
    assert_eq!(app.assist.ask.question, "Resumime el día");
    assert_eq!(app.assist.ask.phase, AskPhase::Failed);
    for size in SIZES {
        assert!(draw(&app, size).contains("NO SE PUDO RESPONDER"));
    }
    app.handle_key_event(key(KeyCode::Enter));
    assert_eq!(app.assist.ask.phase, AskPhase::Input);
    assert_eq!(app.assist.ask.input, "Resumime el día");
}

#[test]
fn ask_waiting_and_answer_phases_render_and_scroll() {
    let mut app = sample_app();
    select(&mut app, Tab::Assistant);
    press(&mut app, 'p');
    app.assist.ask.question = "¿Cómo está el homelab?".into();
    app.assist.ask.phase = AskPhase::Waiting;
    app.assist.ask.started = Some(Instant::now());
    for size in SIZES {
        let screen = draw(&app, size);
        assert!(screen.contains("PROCESANDO"), "waiting at {size:?}");
    }
    // A second question is not sent while one is in flight
    press(&mut app, 'a');
    assert_eq!(app.assist.ask.phase, AskPhase::Waiting);

    app.assist.ask.phase = AskPhase::Answer;
    app.assist.ask.answer = (1..=60)
        .map(|i| format!("línea {i} de la respuesta"))
        .collect::<Vec<_>>()
        .join("\n");
    for size in SIZES {
        let screen = draw(&app, size);
        assert!(screen.contains("línea 1 de"), "answer at {size:?}");
    }
    app.handle_key_event(key(KeyCode::PageDown));
    let screen = draw(&app, (120, 40));
    assert!(!screen.contains("línea 1 de la"), "scrolled");
    assert!(screen.contains("línea 12 de"));
    app.handle_key_event(key(KeyCode::End));
    assert!(draw(&app, (120, 40)).contains("línea 60 de"));
    app.handle_key_event(key(KeyCode::Esc));
    assert!(!app.assist.ask.open && app.running);
}

#[test]
fn critical_banner_shows_on_every_view_including_standby() {
    let mut app = sample_app();
    sample_v2(&mut app);
    for tab in [Tab::Local, Tab::Nodes, Tab::Assistant] {
        select(&mut app, tab);
        for size in SIZES {
            let screen = draw(&app, size);
            assert!(screen.contains("CRÍTICO"), "banner on {tab:?} {size:?}");
            assert!(
                screen.contains("Servicio caído"),
                "detail on {tab:?} {size:?}"
            );
        }
    }
    app.view_mode = ViewMode::Standby;
    app.config.ui.standby_rotate_seconds = 10;
    for offset in [0, 10, 20] {
        app.standby_since = Instant::now()
            .checked_sub(Duration::from_secs(offset))
            .unwrap();
        for size in SIZES {
            assert!(
                draw(&app, size).contains("CRÍTICO"),
                "standby +{offset}s {size:?}"
            );
        }
    }
    // A critical item overrides rotation: the assistant detail stays
    assert_eq!(app.standby_page(), crate::app::StandbyPage::Assistant);

    // Waking with a pending critical item goes straight to the Assistant
    select(&mut app, Tab::Local);
    press(&mut app, ' ');
    assert_eq!(app.view_mode, ViewMode::Dashboard);
    assert_eq!(app.current_tab(), Tab::Assistant);

    // Once acknowledged, the banner disappears
    app.assist.hidden.insert("n-bbbbbbbbbbbb".into());
    assert!(!draw(&app, (120, 40)).contains("CRÍTICO ("));
}

#[test]
fn no_banner_without_critical() {
    let mut app = sample_app();
    select(&mut app, Tab::Assistant);
    assert!(!draw(&app, (120, 40)).contains("CRÍTICO"));
}

#[test]
fn wake_key_processes_results_without_waking_standby() {
    let mut app = sample_app();
    app.view_mode = ViewMode::Standby;
    app.handle_key_event(crate::events::wake_key());
    assert_eq!(app.view_mode, ViewMode::Standby);
}

#[test]
fn standby_shows_next_event_countdown_page() {
    let mut app = sample_app();
    sample_v2(&mut app);
    // no critical item, so rotation works
    app.assist.hidden.insert("n-bbbbbbbbbbbb".into());
    app.view_mode = ViewMode::Standby;
    app.config.ui.standby_rotate_seconds = 10;
    // clock, nodes, assistant, next event
    app.standby_since = Instant::now().checked_sub(Duration::from_secs(30)).unwrap();
    assert_eq!(app.standby_page(), crate::app::StandbyPage::NextEvent);
    for size in SIZES {
        let screen = draw(&app, size);
        assert!(screen.contains("PRÓXIMO EVENTO"), "title at {size:?}");
        assert!(screen.contains("Dentista"), "event at {size:?}");
        assert!(screen.contains("en 1 h"), "countdown at {size:?}");
    }
}

#[test]
fn help_overlay_lists_assistant_keys() {
    let mut app = sample_app();
    app.show_help = true;
    for size in SIZES {
        let screen = draw(&app, size);
        assert!(screen.contains("AYUDA"), "help at {size:?}");
        assert!(screen.contains("ASISTENTE"), "section at {size:?}");
        assert!(
            screen.contains("Preguntar al asistente"),
            "p key at {size:?}"
        );
    }
}

#[test]
fn footer_is_contextual_to_the_assistant_tab() {
    let mut app = sample_app();
    sample_v2(&mut app);
    select(&mut app, Tab::Local);
    assert!(!draw(&app, (120, 40)).contains("Preguntar"));
    select(&mut app, Tab::Assistant);
    press(&mut app, 'j');
    let screen = draw(&app, (80, 24));
    assert!(screen.contains("CONFIRMAR"), "notification highlighted");
    assert!(screen.contains("SALIR"), "quit always visible");
    press(&mut app, 'j');
    press(&mut app, 'j');
    assert!(draw(&app, (80, 24)).contains("HECHA"), "task highlighted");
}

/// Prints the ask modal for visual review:
/// `cargo test dump_modal -- --ignored --nocapture`
#[test]
#[ignore = "manual visual check: prints the ask modal"]
fn dump_modal() {
    let mut app = sample_app();
    sample_v2(&mut app);
    select(&mut app, Tab::Assistant);
    press(&mut app, 'j');
    press(&mut app, 'p');
    app.handle_key_event(key(KeyCode::Down));
    println!("{}", draw(&app, (120, 40)));
}

/// Prints the views for visual review:
/// `cargo test dump_screens -- --ignored --nocapture`
#[test]
#[ignore = "manual visual check: prints every view at every size"]
fn dump_screens() {
    let mut app = sample_app();
    for tab in [Tab::Local, Tab::Nodes, Tab::Assistant] {
        select(&mut app, tab);
        for size in SIZES {
            println!("===== {tab:?} {size:?} =====\n{}", draw(&app, size));
        }
    }
}

/// Selects the first item and moves `index` more (tests start with no selection).
fn move_to(app: &mut App, index: usize) {
    for _ in 0..=index {
        press(app, 'j');
    }
}

#[test]
fn actions_do_nothing_after_an_action_until_the_user_moves() {
    let mut app = sample_app();
    sample_v2(&mut app);
    select(&mut app, Tab::Assistant);
    move_to(&mut app, 0);
    press(&mut app, 'a');
    assert_eq!(app.visible_items().len(), 3);
    assert!(app.assist.selected_key.is_none());
    // After the cooldown, without moving, Enter/a/x still do nothing
    app.assist.last_action = Some(Instant::now().checked_sub(Duration::from_secs(5)).unwrap());
    app.handle_key_event(key(KeyCode::Enter));
    press(&mut app, 'a');
    press(&mut app, 'x');
    assert_eq!(app.visible_items().len(), 3);
    assert!(app.selected_item().is_none());
    // Moving selects an item again
    press(&mut app, 'j');
    assert!(app.selected_item().is_some());
}

#[test]
fn action_keys_are_ignored_for_400ms_after_an_action() {
    let mut app = sample_app();
    sample_v2(&mut app);
    select(&mut app, Tab::Assistant);
    move_to(&mut app, 0);
    press(&mut app, 'a');
    assert_eq!(app.visible_items().len(), 3);
    // Moving and acting right away: nothing happens within 400 ms
    press(&mut app, 'j');
    press(&mut app, 'a');
    assert_eq!(app.visible_items().len(), 3, "cooldown");
    app.assist.last_action = Some(
        Instant::now()
            .checked_sub(Duration::from_millis(500))
            .unwrap(),
    );
    press(&mut app, 'a');
    assert_eq!(app.visible_items().len(), 2);
}

#[test]
fn done_task_needs_a_second_x_within_the_window() {
    let mut app = sample_app();
    sample_v2(&mut app);
    select(&mut app, Tab::Assistant);
    move_to(&mut app, 2); // first task
    assert_eq!(app.selected_item().unwrap().kind, ItemKind::Task);
    let before = app.visible_items().len();

    // First press only warns
    press(&mut app, 'x');
    assert_eq!(app.visible_items().len(), before);
    let toast = app.assist.toast.as_ref().expect("confirmation toast");
    assert!(!toast.is_error);
    assert!(toast.text.contains("x de nuevo para confirmar"));
    assert!(toast.until > Instant::now() + Duration::from_secs(2));
    assert!(draw(&app, (120, 40)).contains("x de nuevo"));

    // Second press does it (optimistically)
    press(&mut app, 'x');
    assert_eq!(app.visible_items().len(), before - 1);
}

#[test]
fn done_confirmation_expires_and_is_cancelled_by_moving() {
    let mut app = sample_app();
    sample_v2(&mut app);
    select(&mut app, Tab::Assistant);
    move_to(&mut app, 2);
    let before = app.visible_items().len();
    press(&mut app, 'x');
    // Window expired: the second press asks for confirmation again
    let key_id = app.assist.confirm.as_ref().unwrap().0.clone();
    app.assist.confirm = Some((
        key_id,
        Instant::now().checked_sub(Duration::from_secs(1)).unwrap(),
    ));
    press(&mut app, 'x');
    assert_eq!(app.visible_items().len(), before);
    // Moving cancels it
    press(&mut app, 'j');
    assert!(app.assist.confirm.is_none());
    press(&mut app, 'k');
    press(&mut app, 'x');
    assert_eq!(app.visible_items().len(), before);
}

#[test]
fn without_write_token_actions_are_disabled_with_a_toast() {
    let mut app = sample_app();
    app.config.assistant.write_token = None;
    // Rebuild the app so the client picks up the config without a token
    let mut app2 = App::new(app.config.clone());
    app2.assistant.feed = app.assistant.feed.take();
    sample_v2(&mut app2);
    select(&mut app2, Tab::Assistant);
    move_to(&mut app2, 0);
    press(&mut app2, 'a');
    assert_eq!(app2.visible_items().len(), 4, "nothing is hidden or sent");
    let toast = app2.assist.toast.as_ref().expect("toast");
    assert!(toast.is_error);
    assert!(toast
        .text
        .contains(crate::collectors::feed_collector::WRITE_DISABLED_MSG));
    // Asking does not send either
    press(&mut app2, 'p');
    for c in "hola".chars() {
        press(&mut app2, c);
    }
    app2.handle_key_event(key(KeyCode::Enter));
    assert_eq!(app2.assist.ask.phase, AskPhase::Failed);
    assert!(app2.assist.ask.error.contains("write_token"));
}

fn sample_critical_without_id(app: &mut App) {
    let now = Local::now();
    app.assistant.feed = Some(AssistantFeed {
        version: 1,
        generated_at: now.to_rfc3339(),
        notifications: vec![FeedNotification {
            time: now.to_rfc3339(),
            title: "Disco lleno".into(),
            severity: "critical".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
}

#[test]
fn idless_critical_can_be_dismissed_locally() {
    let mut app = sample_app();
    sample_critical_without_id(&mut app);
    select(&mut app, Tab::Assistant);
    assert!(app.has_critical());
    assert!(draw(&app, (120, 40)).contains("CRÍTICO"));

    press(&mut app, 'j');
    app.handle_key_event(key(KeyCode::Enter));
    assert!(!app.has_critical(), "dismissed for this session");
    assert!(!draw(&app, (120, 40)).contains("CRÍTICO ("));
    assert!(app.visible_items().is_empty());
    assert!(app.assist.toast.as_ref().is_some_and(|t| !t.is_error));

    // Stays dismissed while the feed keeps sending it; the mark clears once it is gone
    app.poll_assist();
    assert!(!app.has_critical());
    app.assistant.feed.as_mut().unwrap().notifications.clear();
    app.poll_assist();
    assert!(app.assist.hidden.is_empty());
}

#[test]
fn standby_stops_pinning_a_critical_after_30_minutes_but_keeps_an_indicator() {
    let mut app = sample_app();
    sample_v2(&mut app);
    app.config.ui.standby_rotate_seconds = 10;
    app.view_mode = ViewMode::Standby;
    app.standby_since = Instant::now().checked_sub(Duration::from_secs(10)).unwrap();
    // Just seen: pins the assistant detail
    app.check_idle_timeout();
    assert!(app.critical_locks_standby());
    assert_eq!(app.standby_page(), crate::app::StandbyPage::Assistant);
    assert!(!app.critical_compact());

    // After 30 min rotation resumes (the detail no longer covers it)
    for t in app.assist.critical_seen.values_mut() {
        *t = Instant::now()
            .checked_sub(crate::app::CRITICAL_STANDBY_MAX + Duration::from_secs(1))
            .unwrap();
    }
    assert!(!app.critical_locks_standby());
    assert!(app.has_critical());
    assert!(app.critical_compact());
    let pages: Vec<_> = (0..8)
        .map(|i| {
            app.standby_since = Instant::now()
                .checked_sub(Duration::from_secs(10 * i))
                .unwrap();
            app.standby_page()
        })
        .collect();
    assert!(pages.iter().any(|p| *p != pages[0]), "rotates: {pages:?}");
    // The small indicator stays visible at every size
    for size in SIZES {
        assert!(
            draw(&app, size).contains("CRÍTICO"),
            "indicator at {size:?}"
        );
    }

    // A new critical item pins the screensaver again
    app.assistant
        .feed
        .as_mut()
        .unwrap()
        .notifications
        .push(FeedNotification {
            id: Some("n-dddddddddddd".into()),
            title: "Otra".into(),
            severity: "critical".into(),
            ..Default::default()
        });
    assert!(app.critical_locks_standby());
}

// ---- Follow-up questions with context in the assistant window ----

/// Fake /api/ask agent: replies with `answers` in order and sends each received
/// prompt through the channel. A prompt containing "FALLA" gets HTTP 500 the first time.
fn fake_ask_agent(answers: Vec<String>) -> (String, std::sync::mpsc::Receiver<String>) {
    use std::io::{Read, Write};
    use std::sync::{mpsc, Arc, Mutex};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(Mutex::new((answers.into_iter(), false)));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let (tx, state) = (tx.clone(), state.clone());
            std::thread::spawn(move || {
                let mut buf: Vec<u8> = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    // One full request: headers + Content-Length bytes
                    let (head_end, len) = loop {
                        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&buf[..p]).to_lowercase();
                            let len = head
                                .lines()
                                .find_map(|l| l.strip_prefix("content-length:"))
                                .and_then(|v| v.trim().parse::<usize>().ok())
                                .unwrap_or(0);
                            break (p + 4, len);
                        }
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    };
                    while buf.len() < head_end + len {
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let body: serde_json::Value =
                        serde_json::from_slice(&buf[head_end..head_end + len]).unwrap();
                    buf.drain(..head_end + len);
                    let prompt = body["prompt"].as_str().unwrap_or_default().to_string();
                    let _ = tx.send(prompt.clone());
                    let (status, payload) = {
                        let mut st = state.lock().unwrap();
                        if prompt.contains("FALLA") && !st.1 {
                            st.1 = true;
                            (
                                "500 Internal Server Error",
                                serde_json::json!({"error": "boom"}),
                            )
                        } else {
                            let a = st.0.next().unwrap_or_else(|| "no answer".into());
                            ("200 OK", serde_json::json!({ "answer": a }))
                        }
                    };
                    let payload = payload.to_string();
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
                        payload.len()
                    );
                    if stream.write_all(resp.as_bytes()).is_err() {
                        return;
                    }
                }
            });
        }
    });
    (addr, rx)
}

/// App whose nodo4 agent is the fake one; the runtime must live as long as the test.
fn ask_app(
    answers: &[&str],
) -> (
    App,
    tokio::runtime::Runtime,
    std::sync::mpsc::Receiver<String>,
) {
    let (addr, rx) = fake_ask_agent(
        answers
            .iter()
            .map(std::string::ToString::to_string)
            .collect(),
    );
    let mut config = sample_app().config.clone();
    config
        .remote_nodes
        .servers
        .iter_mut()
        .find(|s| s.id == "nodo4-server")
        .unwrap()
        .address = addr;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let guard = rt.enter();
    let mut app = App::new(config);
    drop(guard);
    select(&mut app, Tab::Assistant);
    (app, rt, rx)
}

/// Waits for the in-flight question to finish (answer or failure).
fn wait_ask(app: &mut App) {
    let t0 = Instant::now();
    while app.assist.ask.phase == AskPhase::Waiting {
        assert!(t0.elapsed() < Duration::from_secs(5), "no answer");
        std::thread::sleep(Duration::from_millis(10));
        app.poll_assist();
    }
}

/// Presses 'p', types the question and sends it; returns the prompt the agent received.
fn ask_turn(
    app: &mut App,
    rt: &tokio::runtime::Runtime,
    rx: &std::sync::mpsc::Receiver<String>,
    question: &str,
) -> String {
    let _guard = rt.enter();
    press(app, 'p');
    for c in question.chars() {
        press(app, c);
    }
    app.handle_key_event(key(KeyCode::Enter));
    wait_ask(app);
    rx.recv_timeout(Duration::from_secs(2)).expect("prompt")
}

/// Bounds (top row, bottom row, left col, right col) of the answer window.
fn answer_popup(screen: &str) -> (usize, usize, usize, usize) {
    const TITLE: &str = "RESPUESTA DEL ASISTENTE";
    let rows: Vec<Vec<char>> = screen.lines().map(|l| l.chars().collect()).collect();
    let top = screen
        .lines()
        .position(|l| l.contains(TITLE))
        .expect("answer window");
    let title = screen.lines().nth(top).unwrap();
    let title_col = title[..title.find(TITLE).unwrap()].chars().count();
    let left = (0..title_col)
        .rev()
        .find(|&c| "╭┌┏╔╱".contains(rows[top][c]))
        .expect("left corner");
    let right = (title_col..rows[top].len())
        .rev()
        .find(|&c| "╮┐┓╗".contains(rows[top][c]))
        .expect("right corner");
    let bottom = (top + 1..rows.len())
        .find(|&r| "╰└┗╚".contains(rows[r][left]))
        .expect("bottom border");
    (top, bottom, left, right)
}

/// Answer window text without borders, one string per row.
fn popup_rows(screen: &str) -> Vec<String> {
    let (top, bottom, left, right) = answer_popup(screen);
    screen
        .lines()
        .enumerate()
        .filter(|(r, _)| *r > top && *r < bottom)
        .map(|(_, l)| {
            let cells: Vec<char> = l.chars().collect();
            cells[left + 1..right].iter().collect::<String>()
        })
        .collect()
}

#[test]
fn followup_prompt_carries_previous_question_and_answer() {
    let (mut app, rt, rx) = ask_app(&["resp-uno es esto", "resp-dos"]);
    let p1 = ask_turn(&mut app, &rt, &rx, "preg-uno");
    assert_eq!(
        p1, "preg-uno",
        "without history the prompt is just the question"
    );
    assert_eq!(app.assist.ask.phase, AskPhase::Answer);

    // 'p' from the answer and a second question
    let p2 = ask_turn(&mut app, &rt, &rx, "preg-dos");
    assert!(p2.contains("preg-uno"), "previous question: {p2}");
    assert!(p2.contains("resp-uno es esto"), "previous answer: {p2}");
    assert!(p2.contains("preg-dos"), "new question: {p2}");
    assert!(p2.chars().count() <= 500);
    assert!(p2.rfind("preg-dos") > p2.find("resp-uno es esto"));
}

#[test]
fn followup_prompt_is_trimmed_to_ask_max_chars_dropping_the_oldest() {
    let long = format!("{} {}", "x".repeat(900), "FINAL");
    let (mut app, rt, rx) = ask_app(&[&long, "ok"]);
    ask_turn(&mut app, &rt, &rx, "antiguo-pregunta");
    let p2 = ask_turn(&mut app, &rt, &rx, "preg-nueva");
    assert!(p2.chars().count() <= 500, "{} chars", p2.chars().count());
    assert!(p2.contains("preg-nueva"), "the new question is not trimmed");
    assert!(
        !p2.contains("antiguo-pregunta"),
        "the oldest part is trimmed"
    );
}

#[test]
fn two_turns_render_in_the_window_at_wide_sizes() {
    let (mut app, rt, rx) = ask_app(&["resp-uno", "resp-dos"]);
    ask_turn(&mut app, &rt, &rx, "preg-uno");
    ask_turn(&mut app, &rt, &rx, "preg-dos");
    for size in [(120, 40), (227, 54)] {
        let screen = draw(&app, size);
        let rows = popup_rows(&screen);
        let at = |needle: &str| {
            rows.iter()
                .position(|r| r.contains(needle))
                .unwrap_or_else(|| panic!("{needle} in the window {size:?}"))
        };
        assert!(at("resp-uno") < at("resp-dos"), "history above, {size:?}");
        assert!(at("preg-uno") < at("resp-uno"));
        assert!(at("preg-dos") < at("resp-dos"));
        for q in ["› preg-uno", "› preg-dos"] {
            assert!(
                rows.iter().any(|r| r.trim_start().starts_with(q)),
                "question marked with '›': {q} at {size:?}"
            );
        }
        for c in rows.iter().flat_map(|r| r.chars()) {
            let cp = c as u32;
            assert!(
                !(0x2800..=0x28FF).contains(&cp)
                    && !(0x2600..=0x27BF).contains(&cp)
                    && cp < 0x1F000,
                "disallowed glyph {c:?} at {size:?}"
            );
        }
    }
}

#[test]
fn many_turns_stay_scrollable_and_inside_the_popup_at_80x24() {
    let answers: Vec<String> = (1..=4)
        .map(|t| {
            (1..=30)
                .map(|i| format!("zqx t{t} line {i}"))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect();
    let refs: Vec<&str> = answers.iter().map(std::string::String::as_str).collect();
    let (mut app, rt, rx) = ask_app(&refs);
    for t in 1..=4 {
        ask_turn(&mut app, &rt, &rx, &format!("preg-t{t}"));
    }
    let inside_popup = |screen: &str| {
        let (top, bottom, left, right) = answer_popup(screen);
        for (r, l) in screen.lines().enumerate() {
            for c in 0..l.chars().count() {
                if r < top || r > bottom || c < left || c > right {
                    let rest: String = l.chars().skip(c).collect();
                    assert!(
                        !rest.starts_with("zqx") && !rest.starts_with("preg-t"),
                        "text outside the popup at row {r}, col {c}"
                    );
                }
            }
        }
    };
    inside_popup(&draw(&app, (80, 24)));

    app.handle_key_event(key(KeyCode::Home));
    let home = draw(&app, (80, 24));
    inside_popup(&home);
    assert!(home.contains("preg-t1"), "the oldest turn is at the top");
    assert!(!home.contains("zqx t4 line 30"));

    app.handle_key_event(key(KeyCode::PageDown));
    let paged = draw(&app, (80, 24));
    inside_popup(&paged);
    assert_ne!(home, paged, "PageDown scrolls");

    app.handle_key_event(key(KeyCode::End));
    let end = draw(&app, (80, 24));
    inside_popup(&end);
    assert!(
        end.contains("zqx t4 line 30"),
        "the last line is at the end"
    );
}

#[test]
fn history_survives_closing_and_failed_turns_stay_out_of_it() {
    let (mut app, rt, rx) = ask_app(&["resp-uno", "resp-dos", "resp-tres"]);
    ask_turn(&mut app, &rt, &rx, "preg-uno");

    // Esc closes and the window reopens in the same session
    app.handle_key_event(key(KeyCode::Esc));
    assert!(!app.assist.ask.open);
    let failed = ask_turn(&mut app, &rt, &rx, "FALLA preg-dos");
    assert!(failed.contains("preg-uno") && failed.contains("resp-uno"));
    assert_eq!(app.assist.ask.phase, AskPhase::Failed);

    // Enter retries with the same context (if it goes through Input, another Enter sends)
    let _guard = rt.enter();
    app.handle_key_event(key(KeyCode::Enter));
    if app.assist.ask.phase == AskPhase::Input {
        app.handle_key_event(key(KeyCode::Enter));
    }
    wait_ask(&mut app);
    let retry = rx.recv_timeout(Duration::from_secs(2)).expect("retry");
    assert_eq!(retry, failed, "same context and same question");
    assert_eq!(
        retry.matches("FALLA").count(),
        1,
        "the failure did not enter the history"
    );
    assert_eq!(app.assist.ask.phase, AskPhase::Answer);

    // The answered turn does enter it: the next question carries it
    let p3 = ask_turn(&mut app, &rt, &rx, "preg-tres");
    assert!(p3.contains("preg-uno") && p3.contains("resp-dos"), "{p3}");
}

#[test]
fn history_keeps_only_the_last_six_turns() {
    let answers: Vec<String> = (1..=8).map(|n| format!("resp-{n:02}")).collect();
    let refs: Vec<&str> = answers.iter().map(std::string::String::as_str).collect();
    let (mut app, rt, rx) = ask_app(&refs);
    let mut prompts = Vec::new();
    for n in 1..=8 {
        prompts.push(ask_turn(&mut app, &rt, &rx, &format!("preg-{n:02}")));
    }
    // With 6 turns in the history the first one still fits
    assert!(prompts[6].contains("preg-01") && prompts[6].contains("resp-06"));
    // When the seventh answer arrives the oldest turn is dropped
    assert!(!prompts[7].contains("preg-01") && !prompts[7].contains("resp-01"));
    for n in 2..=7 {
        assert!(prompts[7].contains(&format!("preg-{n:02}")), "turn {n}");
    }
    assert!(prompts[7].chars().count() <= 500);
}

#[test]
fn remote_node_view_truncates_multibyte_at_char_boundary_in_all_sizes() {
    let mut app = sample_app();
    select(&mut app, Tab::Remote(0));
    app.remote_nodes[0].system.as_mut().unwrap().top_processes = vec![ProcessInfo {
        pid: 1,
        name: format!("{}ñññññ", "a".repeat(20)),
        ..Default::default()
    }];
    for size in SIZES {
        let screen = draw(&app, size);
        assert!(screen.contains(&format!("{}ñ…", "a".repeat(20))));
    }
}

#[test]
fn remote_node_view_emoji_process_name_does_not_panic_in_all_sizes() {
    let mut app = sample_app();
    select(&mut app, Tab::Remote(0));
    app.remote_nodes[0].system.as_mut().unwrap().top_processes = vec![ProcessInfo {
        pid: 1,
        name: "🦀".repeat(30),
        ..Default::default()
    }];
    for size in SIZES {
        draw(&app, size);
    }
}

#[test]
fn remote_node_view_process_name_threshold_counts_chars_not_bytes() {
    let mut app = sample_app();
    select(&mut app, Tab::Remote(0));
    let multi_22 = "é".repeat(22);
    let ascii_23 = "b".repeat(23);
    let ascii_22 = "c".repeat(22);
    app.remote_nodes[0].system.as_mut().unwrap().top_processes = vec![
        ProcessInfo {
            pid: 1,
            name: multi_22.clone(),
            ..Default::default()
        },
        ProcessInfo {
            pid: 2,
            name: ascii_23.clone(),
            ..Default::default()
        },
        ProcessInfo {
            pid: 3,
            name: "sshd".into(),
            ..Default::default()
        },
        ProcessInfo {
            pid: 4,
            name: ascii_22.clone(),
            ..Default::default()
        },
    ];
    let screen = draw(&app, (120, 40));
    println!("{screen}");
    assert!(screen.contains(&multi_22) && !screen.contains(&format!("{}…", "é".repeat(21))));
    assert!(screen.contains(&format!("{}…", "b".repeat(21))) && !screen.contains(&ascii_23));
    assert!(screen.contains("sshd") && !screen.contains("sshd…"));
    assert!(screen.contains(&ascii_22) && !screen.contains(&format!("{}…", "c".repeat(21))));
}

#[test]
fn system_card_multibyte_and_emoji_process_names_in_all_sizes() {
    let mut app = sample_app();
    select(&mut app, Tab::Local);
    let multi_12 = "ñ".repeat(12);
    app.system.top_processes = [
        (1, multi_12.clone()),
        (2, "é".repeat(25)),
        (3, "🦀".repeat(30)),
    ]
    .into_iter()
    .map(|(pid, name)| ProcessInfo {
        pid,
        name,
        ..Default::default()
    })
    .collect();
    for size in SIZES {
        let screen = draw(&app, size);
        if size != (80, 24) {
            assert!(screen.contains(&multi_12) && !screen.contains(&format!("{multi_12}...")));
            assert!(screen.contains(&format!("{}…", "é".repeat(17))));
        }
    }
}

#[test]
fn system_card_process_name_threshold_counts_chars_not_bytes() {
    let mut app = sample_app();
    select(&mut app, Tab::Local);
    let (multi_12, ascii_18, ascii_19) = ("ñ".repeat(12), "a".repeat(18), "b".repeat(19));
    app.system.top_processes = [
        (1, multi_12.clone()),
        (2, ascii_18.clone()),
        (3, ascii_19.clone()),
        (4, "sshd".into()),
    ]
    .into_iter()
    .map(|(pid, name)| ProcessInfo {
        pid,
        name,
        ..Default::default()
    })
    .collect();
    let screen = draw(&app, (120, 40));
    println!("{screen}");
    assert!(screen.contains(&multi_12) && !screen.contains(&format!("{multi_12}...")));
    assert!(screen.contains(&ascii_18) && !screen.contains(&format!("{}...", "a".repeat(15))));
    assert!(screen.contains(&format!("{}…", "b".repeat(17))) && !screen.contains(&ascii_19));
    assert!(screen.contains("sshd") && !screen.contains("sshd..."));
}

fn alt(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)
}

#[test]
fn dashboard_shows_global_status_line_and_priority_footer() {
    use crate::models::{Alert, AlertSeverity};
    let mut app = sample_app();
    for size in SIZES {
        let s = draw(&app, size);
        assert!(s.contains("● TODO NOMINAL"), "status line at {size:?}");
        assert!(s.contains("1/2 NODOS"), "node count at {size:?}");
        assert!(s.contains("DATOS"), "data freshness at {size:?}");
        // ? p c are always in the footer
        let last = s.lines().last().unwrap();
        assert!(
            last.contains(" ?  AYUDA") && last.contains(" P  PREGUNTAR"),
            "{last}"
        );
        assert!(last.contains(" C  CONFIG"), "{last}");
    }
    app.alert_manager.set_alerts(vec![Alert {
        id: "d".into(),
        title: "Disco /storage 93%".into(),
        message: String::new(),
        severity: AlertSeverity::Warning,
        timestamp: Local::now(),
    }]);
    for size in SIZES {
        assert!(
            draw(&app, size).contains("▲ 1 ATENCIÓN: Disco /storage 93%"),
            "{size:?}"
        );
    }
    // Without an assistant, asking is not offered
    app.config.assistant.enabled = false;
    let last = draw(&app, (80, 24)).lines().last().unwrap().to_string();
    assert!(!last.contains("PREGUNTAR"), "{last}");
}

#[test]
fn quit_needs_confirmation_and_other_keys_cancel() {
    let mut app = sample_app();
    for size in SIZES {
        app.handle_key_event(key(KeyCode::Esc));
        assert!(app.running);
        assert!(
            draw(&app, size).contains("¿Salir? q confirma, otra tecla cancela"),
            "{size:?}"
        );
        press(&mut app, 'x');
        assert!(app.running && app.quit_pending.is_none());
    }
    press(&mut app, 'q');
    press(&mut app, 'q');
    assert!(!app.running);
}

#[test]
fn n_plus_initial_jumps_between_tabs_and_zero_is_the_tenth() {
    let mut app = sample_app();
    // Tabs: Local, Nodo3 Server, Nodo4 Cloud, Nodes, Assistant
    press(&mut app, 'n');
    assert!(draw(&app, (80, 24)).contains("Ir a"));
    press(&mut app, 'n');
    assert_eq!(app.current_tab(), Tab::Remote(0));
    // Nodo3 and Nodo4 share an initial: repeating it moves to the next
    press(&mut app, 'n');
    press(&mut app, 'n');
    assert_eq!(app.current_tab(), Tab::Remote(1));
    press(&mut app, 'n');
    press(&mut app, 'a');
    assert_eq!(app.current_tab(), Tab::Assistant);
    // An unknown initial moves nothing and does not leave the prefix pending
    press(&mut app, 'n');
    press(&mut app, 'z');
    assert_eq!(app.current_tab(), Tab::Assistant);
    assert!(app.jump_pending.is_none());
    // With more than 9 tabs, 0 is the tenth
    for i in 0..8 {
        let mut n = app.remote_nodes[0].clone();
        n.id = format!("x{i}");
        n.name = format!("Zeta {i}");
        app.remote_nodes.push(n);
    }
    assert!(app.total_tabs() > 9);
    press(&mut app, '0');
    assert_eq!(app.active_tab, 9);
    // The header still shows the active tab with its position
    let total = app.total_tabs();
    for size in SIZES {
        assert!(
            draw(&app, size).contains(&format!("10/{total}")),
            "{size:?}"
        );
    }
}

#[test]
fn history_opens_from_any_view_and_lists_notices() {
    let mut app = sample_app();
    app.log_notice("clima sin red".into());
    for tab in [Tab::Local, Tab::Remote(0), Tab::Nodes, Tab::Assistant] {
        select(&mut app, tab);
        app.handle_key_event(key(KeyCode::F(2)));
        assert!(app.show_notices);
        for size in SIZES {
            let s = draw(&app, size);
            assert!(
                s.contains("HISTORIAL DE AVISOS") && s.contains("clima sin red"),
                "{tab:?} {size:?}"
            );
        }
        press(&mut app, 'x');
        assert!(!app.show_notices);
    }
    press(&mut app, 'L');
    assert!(app.show_notices);
    app.handle_key_event(key(KeyCode::Esc));
    assert!(!app.show_notices && app.running);
    // Capped at 100 entries
    for i in 0..150 {
        app.log_notice(format!("aviso {i}"));
    }
    assert_eq!(app.notices.len(), 100);
}

#[test]
fn f1_is_help_in_the_ask_modal_and_alt_digits_pick_presets() {
    let mut app = sample_app();
    select(&mut app, Tab::Assistant);
    press(&mut app, 'p');
    app.handle_key_event(key(KeyCode::F(1)));
    assert!(app.show_help && app.assist.ask.open);
    for size in SIZES {
        assert!(draw(&app, size).contains("AYUDA"), "{size:?}");
    }
    press(&mut app, 'z');
    assert!(!app.show_help && app.assist.ask.input.is_empty());
    for size in SIZES {
        assert!(
            draw(&app, size).to_uppercase().contains("ALT+1"),
            "{size:?}"
        );
    }
    app.handle_key_event(alt('3'));
    assert_eq!(app.assist.ask.question, "¿Qué pasó anoche?");
    // `p` asks from any tab when the assistant is enabled
    let mut app = sample_app();
    press(&mut app, 'p');
    assert!(app.assist.ask.open);
}

#[test]
fn config_saves_with_w_as_well() {
    let mut app = sample_app();
    press(&mut app, 'c');
    assert_eq!(app.view_mode, ViewMode::Config);
    press(&mut app, 'w');
    assert_ne!(app.config_state, crate::app::ConfigState::Idle);
}

#[test]
fn wall_view_toggles_with_w_and_reads_big_at_distance() {
    let mut app = sample_app();
    app.system.cpu_global_usage = 42.0;
    press(&mut app, 'w');
    assert!(app.wall);
    for size in SIZES {
        let s = draw(&app, size);
        assert!(
            s.contains("NODO1-SERVER") && s.contains("NODO3 SERVER"),
            "{size:?}"
        );
        assert!(
            s.contains("EN LÍNEA") && s.contains("SIN CONEXIÓN"),
            "{size:?}"
        );
    }
    assert!(draw(&app, (170, 48)).contains('█'));
    press(&mut app, 'w');
    assert!(!app.wall);
}

#[test]
fn vga_profile_drops_decoration_and_raises_contrast() {
    let mut app = sample_app();
    app.config.ui.jp_echo = true;
    let normal = draw(&app, (120, 40));
    assert!(normal.contains('┏') && normal.contains('┄'));
    app.config.ui.display = "vga_ruidoso".into();
    for size in SIZES {
        let s = draw(&app, size);
        assert!(
            !s.contains('┏') && !s.contains('┄') && !s.contains('┊'),
            "{size:?}"
        );
        assert!(!s.contains("監視"), "no jp echoes");
    }
    let theme = crate::ui::theme::Theme::get("sec9", false);
    let vga = super::vga_theme(theme);
    assert_eq!(vga.ink_dim, theme.ink_muted);
    assert_eq!(vga.tick, theme.ink_dim);
}

#[test]
fn opening_frame_shows_while_a_view_is_being_handed_over() {
    let mut app = sample_app();
    let mut spec = crate::addons::test_support::view_spec();
    spec.name = "Galería".into();
    app.addon_views = vec![spec];
    press(&mut app, 'g');
    assert_eq!(app.opening_view(), Some("Galería"));
    for size in SIZES {
        assert!(draw(&app, size).contains("Abriendo Galería…"), "{size:?}");
    }
    assert!(app.take_view_request().is_some());
}

#[test]
fn text_captures_for_the_report() {
    // Text captures of the dashboard and wall view (visible with --nocapture)
    let mut app = sample_app();
    app.alert_manager.set_alerts(vec![crate::models::Alert {
        id: "d".into(),
        title: "Disco /storage 93%".into(),
        message: String::new(),
        severity: crate::models::AlertSeverity::Warning,
        timestamp: Local::now(),
    }]);
    println!("--- dashboard 80x24 ---\n{}", draw(&app, (80, 24)));
    press(&mut app, 'w');
    println!("--- wall 170x48 ---\n{}", draw(&app, (170, 48)));
}
