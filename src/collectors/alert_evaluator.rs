use crate::config::AppConfig;
use crate::i18n::I18n;
use crate::models::{
    AddonData, Alert, AlertSeverity, DiskMetrics, NetworkMetrics, RemoteNodeMetrics, SystemMetrics,
};
use chrono::Local;

pub struct AlertEvaluator;

impl AlertEvaluator {
    pub fn evaluate(
        config: &AppConfig,
        system: &SystemMetrics,
        disks: &[DiskMetrics],
        network: &NetworkMetrics,
        remote_nodes: &[RemoteNodeMetrics],
        addons: &[AddonData],
    ) -> Vec<Alert> {
        let mut alerts = Vec::new();
        let now = Local::now();
        let i18n = I18n::new(&config.language);

        // 1. Storage (local and network disks).
        for disk in disks {
            if !disk.is_accessible {
                let title = i18n.alert_disk_unavailable_title(&disk.label, disk.is_network);
                alerts.push(Alert {
                    id: format!("disk_unavail_{}", disk.mount_point),
                    title,
                    message: i18n.alert_disk_unavailable_msg(&disk.mount_point),
                    severity: AlertSeverity::Critical,
                    timestamp: now,
                });
            } else if disk.used_percent >= config.storage.alert_disk_used_percent {
                let severity = if disk.used_percent >= 95.0 {
                    AlertSeverity::Critical
                } else {
                    AlertSeverity::Warning
                };
                alerts.push(Alert {
                    id: format!("disk_full_{}", disk.mount_point),
                    title: i18n.alert_disk_full_title(&disk.label),
                    message: i18n.alert_disk_full_msg(
                        disk.used_percent,
                        &DiskMetrics::format_bytes(disk.used_bytes),
                        &DiskMetrics::format_bytes(disk.total_bytes),
                        &DiskMetrics::format_bytes(disk.free_bytes),
                    ),
                    severity,
                    timestamp: now,
                });
            }
        }

        // 2. CPU temperature.
        if let Some(temp) = system.cpu_temp_celsius {
            if temp >= config.system.alert_cpu_temp_celsius {
                alerts.push(Alert {
                    id: "cpu_temp_high".to_string(),
                    title: i18n.alert_cpu_temp_title().to_string(),
                    message: i18n.alert_cpu_temp_msg(temp, config.system.alert_cpu_temp_celsius),
                    severity: AlertSeverity::Critical,
                    timestamp: now,
                });
            }
        }

        // 3. Resource saturation (CPU and RAM).
        if system.cpu_global_usage >= config.system.alert_cpu_used_percent {
            alerts.push(Alert {
                id: "cpu_usage_high".to_string(),
                title: i18n.alert_cpu_high_title().to_string(),
                message: i18n.alert_cpu_high_msg(system.cpu_global_usage),
                severity: AlertSeverity::Warning,
                timestamp: now,
            });
        }

        if system.ram_used_percent >= config.system.alert_ram_used_percent {
            alerts.push(Alert {
                id: "ram_usage_high".to_string(),
                title: i18n.alert_ram_high_title().to_string(),
                message: i18n.alert_ram_high_msg(
                    system.ram_used_percent,
                    system.ram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                ),
                severity: AlertSeverity::Warning,
                timestamp: now,
            });
        }

        // 4. Network connectivity.
        if !network.is_connected {
            alerts.push(Alert {
                id: "net_offline".to_string(),
                title: i18n.alert_net_offline_title().to_string(),
                message: i18n.alert_net_offline_msg(&network.ping_target),
                severity: AlertSeverity::Warning,
                timestamp: now,
            });
        }

        // 5. Docker and Docker Compose.
        for container in &system.docker_containers {
            if !container.is_healthy {
                alerts.push(Alert {
                    id: format!("docker_unhealthy_{}", container.name),
                    title: i18n.alert_docker_unhealthy_title(&container.name),
                    message: i18n.alert_docker_unhealthy_msg(&container.status),
                    severity: AlertSeverity::Warning,
                    timestamp: now,
                });
            }
        }

        // 6. Remote nodes.
        for node in remote_nodes {
            if !node.is_online {
                if node.alert_on_disconnect {
                    alerts.push(Alert {
                        id: format!("remote_node_offline_{}", node.id),
                        title: i18n.alert_node_offline_title(&node.name),
                        message: i18n
                            .alert_node_offline_msg(&node.address, node.error_message.as_deref()),
                        severity: AlertSeverity::Critical,
                        timestamp: now,
                    });
                }
            } else {
                for disk in &node.disks {
                    if disk.used_percent >= config.storage.alert_disk_used_percent {
                        let severity = if disk.used_percent >= 95.0 {
                            AlertSeverity::Critical
                        } else {
                            AlertSeverity::Warning
                        };
                        alerts.push(Alert {
                            id: format!("remote_{}_disk_{}", node.id, disk.mount_point),
                            title: i18n.alert_node_disk_title(&node.name, &disk.label),
                            message: i18n.alert_node_disk_msg(
                                &disk.mount_point,
                                disk.used_percent,
                                &DiskMetrics::format_bytes(disk.free_bytes),
                            ),
                            severity,
                            timestamp: now,
                        });
                    }
                }

                if let Some(ref sys) = node.system {
                    if sys.cpu_global_usage >= config.system.alert_cpu_used_percent {
                        alerts.push(Alert {
                            id: format!("remote_{}_cpu_high", node.id),
                            title: i18n.alert_node_cpu_title(&node.name),
                            message: i18n.alert_node_cpu_msg(sys.cpu_global_usage),
                            severity: AlertSeverity::Warning,
                            timestamp: now,
                        });
                    }
                    if sys.ram_used_percent >= config.system.alert_ram_used_percent {
                        alerts.push(Alert {
                            id: format!("remote_{}_ram_high", node.id),
                            title: i18n.alert_node_ram_title(&node.name),
                            message: i18n.alert_node_ram_msg(sys.ram_used_percent),
                            severity: AlertSeverity::Warning,
                            timestamp: now,
                        });
                    }
                }
            }
        }

        // 7. External addons (alert and alerts[]; stable id from key or title).
        for addon in addons {
            push_addon_alerts(&mut alerts, addon, &addon.id, "[Addon]", now);
        }
        // 8. Addons of remote nodes (exported by their agent in /api/status).
        for node in remote_nodes.iter().filter(|n| n.is_online) {
            for addon in &node.addons {
                let id = format!("{}_{}", node.id, addon.id);
                let tag = format!("[{}]", node.name);
                push_addon_alerts(&mut alerts, addon, &id, &tag, now);
            }
        }

        alerts
    }
}

fn push_addon_alerts(
    alerts: &mut Vec<Alert>,
    addon: &AddonData,
    id: &str,
    tag: &str,
    now: chrono::DateTime<chrono::Local>,
) {
    // Stale data keeps its alerts: a failing addon must not silently clear an
    // alert that was still active.
    let Some(ref payload) = addon.payload else {
        return;
    };
    for alert in payload.all_alerts() {
        let severity = match alert.severity.to_lowercase().as_str() {
            "critical" | "crit" => AlertSeverity::Critical,
            "info" => AlertSeverity::Info,
            _ => AlertSeverity::Warning,
        };
        let alert_id = crate::models::addon_alert_id(id, alert);
        if alerts.iter().any(|a| a.id == alert_id) {
            continue;
        }
        alerts.push(Alert {
            id: alert_id,
            title: format!("{tag} {}", alert.title),
            message: alert.message.clone(),
            severity,
            timestamp: now,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evaluate_with(language: &str) -> Vec<Alert> {
        let config = AppConfig {
            language: language.into(),
            ..Default::default()
        };
        let system = SystemMetrics {
            cpu_global_usage: 99.0,
            ram_used_percent: 99.0,
            cpu_temp_celsius: Some(120.0),
            ..Default::default()
        };
        let disks = [DiskMetrics {
            label: "OS".into(),
            mount_point: "/".into(),
            total_bytes: 100 << 30,
            used_bytes: 97 << 30,
            free_bytes: 3 << 30,
            used_percent: 97.0,
            is_accessible: true,
            ..Default::default()
        }];
        AlertEvaluator::evaluate(
            &config,
            &system,
            &disks,
            &NetworkMetrics::default(),
            &[],
            &[],
        )
    }

    fn text(alerts: &[Alert]) -> String {
        alerts
            .iter()
            .map(|a| format!("{} | {}", a.title, a.message))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn alerts_follow_the_configured_language() {
        let en = evaluate_with("en");
        let es = evaluate_with("es");
        assert_eq!(en.len(), es.len());
        assert!(
            en.len() >= 5,
            "disk, temp, cpu, ram and network: {}",
            text(&en)
        );
        let (en_text, es_text) = (text(&en), text(&es));
        assert!(en_text.contains("Processor Overheating") && en_text.contains("High CPU Usage"));
        assert!(
            es_text.contains("Procesador sobrecalentado") && es_text.contains("Uso alto de CPU")
        );
        assert!(es_text.contains("Espacio en disco crítico") && es_text.contains("RAM saturada"));
        for english in [
            "Overheating",
            "High CPU",
            "Saturated",
            "No Internet",
            "Usage at",
            "Critical Disk",
        ] {
            assert!(
                !es_text.contains(english),
                "{english} left in Spanish:\n{es_text}"
            );
        }
        // Ids do not depend on the language (they key acknowledgements and history).
        let ids = |v: &[Alert]| v.iter().map(|a| a.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&en), ids(&es));
    }

    #[test]
    fn remote_node_alerts_are_translated() {
        let config = AppConfig {
            language: "es".into(),
            ..Default::default()
        };
        let node = RemoteNodeMetrics::new_offline(
            "n1".into(),
            "Nodo".into(),
            "http://192.0.2.1:9095".into(),
            true,
        );
        let alerts = AlertEvaluator::evaluate(
            &config,
            &SystemMetrics::default(),
            &[],
            &NetworkMetrics {
                is_connected: true,
                ..Default::default()
            },
            &[node],
            &[],
        );
        let t = text(&alerts);
        assert!(t.contains("Servidor remoto desconectado: Nodo"), "{t}");
        assert!(!t.contains("Remote Server"), "{t}");
    }
}
