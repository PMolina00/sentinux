//! Garantías visibles del sistema de addons (TestBackend) y contrato de
//! `/api/status` con el campo `addons`.

use crate::addons::discover::tests::{cfg_in, tmp};
use crate::app::{App, Tab};
use crate::collectors::AddonCollector;
use crate::config::AppConfig;
use crate::events::DataUpdate;
use crate::models::{
    AddonData, AddonMetric, AddonMetricStatus, AddonPayload, AgentStatusPayload, RemoteNodeMetrics,
    SystemMetrics,
};
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::Terminal;

const SIZES: [(u16, u16); 3] = [(80, 24), (120, 40), (227, 54)];

fn draw(app: &App, (w, h): (u16, u16)) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| crate::ui::render(f, app)).unwrap();
    t.backend().buffer().clone()
}

fn text(b: &Buffer) -> String {
    let a = b.area;
    let mut out = String::new();
    for y in 0..a.height {
        for x in 0..a.width {
            out.push_str(b[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

/// Dibuja las dos apps y compara; reintenta si justo cambió el segundo del reloj.
fn assert_same_screen(a: &App, b: &App) {
    for size in SIZES {
        let same = (0..3).any(|_| draw(a, size) == draw(b, size));
        assert!(
            same,
            "la pantalla cambió en {size:?}:\n{}",
            text(&draw(a, size))
        );
    }
}

fn base_config() -> AppConfig {
    let mut c = AppConfig {
        language: "es".into(),
        ..Default::default()
    };
    c.ui.icon_style = "unicode".into();
    c
}

/// Sin carpetas, manifiestos ni custom_addons el dashboard es idéntico al de un
/// kiosk con los addons apagados (la tarjeta no se reserva).
#[tokio::test]
async fn without_addons_the_dashboard_is_identical() {
    let root = tmp("ui-sin-addons");
    let mut with = base_config();
    with.addons = cfg_in(&root.join("no-existe"));
    let mut without = base_config();
    without.addons.enabled = false;

    let mut a = App::new(with.clone());
    let snap = AddonCollector::new(with.addons.clone())
        .tick()
        .await
        .expect("primera instantánea");
    a.apply_update(DataUpdate::Addons(Box::new(snap)));
    let b = App::new(without);
    assert!(a.addons_data.is_empty() && a.addon_views.is_empty());
    assert_same_screen(&a, &b);
    assert!(!text(&draw(&a, (227, 54))).contains("ADDONS Y SERVICIOS"));
}

fn sample_addon() -> AddonData {
    AddonData {
        id: "adguard".into(),
        name: "AdGuard Home".into(),
        is_active: true,
        payload: Some(AddonPayload {
            title: "AdGuard Home".into(),
            metrics: vec![AddonMetric {
                label: "Bloqueadas".into(),
                value: "12%".into(),
                status: AddonMetricStatus::Ok,
                progress_percent: None,
            }],
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn remote_node_view_shows_the_node_addons() {
    let mut cfg = base_config();
    cfg.remote_nodes.enabled = true;
    cfg.remote_nodes.servers = vec![crate::config::RemoteServerConfig {
        id: "nodo1".into(),
        name: "Nodo1".into(),
        address: "http://127.0.0.1:9095".into(),
        alert_on_disconnect: false,
        token: None,
    }];
    let mut app = App::new(cfg);
    let mut node = RemoteNodeMetrics::new_offline(
        "nodo1".into(),
        "Nodo1".into(),
        "http://127.0.0.1:9095".into(),
        false,
    );
    node.is_online = true;
    node.error_message = None;
    node.system = Some(SystemMetrics {
        hostname: "nodo1".into(),
        ..Default::default()
    });
    node.addons = vec![sample_addon()];
    app.remote_nodes = vec![node];
    app.active_tab = app
        .tabs()
        .iter()
        .position(|t| *t == Tab::Remote(0))
        .unwrap();
    let s = text(&draw(&app, (120, 40)));
    assert!(
        s.contains("ADDONS Y SERVICIOS") && s.contains("BLOQUEADAS 12%"),
        "{s}"
    );
    // Sin addons remotos la vista del nodo no cambia (no hay tarjeta)
    app.remote_nodes[0].addons.clear();
    assert!(!text(&draw(&app, (120, 40))).contains("ADDONS Y SERVICIOS"));
    // Alertas de addons remotos con id estable por nodo
    app.remote_nodes[0].addons = vec![sample_addon()];
    app.remote_nodes[0].addons[0]
        .payload
        .as_mut()
        .unwrap()
        .alerts = vec![crate::models::AddonAlert {
        title: "DNS caído".into(),
        message: "m".into(),
        severity: "critical".into(),
        key: Some("down".into()),
    }];
    app.reevaluate_alerts();
    assert!(app
        .alert_manager
        .active_alerts
        .iter()
        .any(|a| a.id == "addon_nodo1_adguard_down" && a.title.contains("[Nodo1]")));
}

#[test]
fn status_payload_with_and_without_addons() {
    // Sin addons, el JSON no gana el campo (idéntico al de antes)
    let mut p = AgentStatusPayload {
        system: SystemMetrics::default(),
        disks: Vec::new(),
        timestamp: 1,
        protocol: crate::models::remote_node::PROTOCOL_VERSION,
        agent_version: "x".into(),
        addons: Vec::new(),
    };
    let json = serde_json::to_string(&p).unwrap();
    assert!(!json.contains("\"addons\""));
    // Con addons: ida y vuelta, y el kiosk sanea lo que llega
    let mut a = sample_addon();
    a.payload.as_mut().unwrap().title = "Ad\x1b[2JGuard".into();
    p.addons = vec![a];
    let json = serde_json::to_string(&p).unwrap();
    assert!(json.contains("\"addons\""));
    let back: AgentStatusPayload = serde_json::from_str(&json).unwrap();
    let back = back.sanitized();
    assert_eq!(back.addons.len(), 1);
    assert_eq!(back.addons[0].payload.as_ref().unwrap().title, "Ad[2JGuard");
    assert_eq!(
        back.protocol,
        crate::models::remote_node::PROTOCOL_VERSION,
        "no sube"
    );
    // JSON viejo (sin `addons`)
    let old: AgentStatusPayload =
        serde_json::from_str(include_str!("../models/fixtures/status_f421217.json")).unwrap();
    assert!(old.addons.is_empty());
    // Un agente con demasiados addons se recorta
    p.addons = vec![sample_addon(); 40];
    let many: AgentStatusPayload =
        serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(
        many.sanitized().addons.len(),
        crate::models::remote_node::MAX_REMOTE_ADDONS
    );
}
