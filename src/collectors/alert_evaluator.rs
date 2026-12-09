use crate::config::AppConfig;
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

        // 1. Storage (local and network disks).
        for disk in disks {
            if !disk.is_accessible {
                let title = if disk.is_network {
                    format!("Network Storage Disconnected: {}", disk.label)
                } else {
                    format!("Disk Unreachable: {}", disk.label)
                };
                alerts.push(Alert {
                    id: format!("disk_unavail_{}", disk.mount_point),
                    title,
                    message: format!(
                        "Mount point '{}' is not responding or is disconnected.",
                        disk.mount_point
                    ),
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
                    title: format!("Critical Disk Space: {}", disk.label),
                    message: format!(
                        "Usage at {:.1}% ({}/{}). Only {} left.",
                        disk.used_percent,
                        DiskMetrics::format_bytes(disk.used_bytes),
                        DiskMetrics::format_bytes(disk.total_bytes),
                        DiskMetrics::format_bytes(disk.free_bytes)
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
                    title: "Processor Overheating".to_string(),
                    message: format!(
                        "CPU temperature reached {:.1}°C (threshold: {:.1}°C).",
                        temp, config.system.alert_cpu_temp_celsius
                    ),
                    severity: AlertSeverity::Critical,
                    timestamp: now,
                });
            }
        }

        // 3. Resource saturation (CPU and RAM).
        if system.cpu_global_usage >= config.system.alert_cpu_used_percent {
            alerts.push(Alert {
                id: "cpu_usage_high".to_string(),
                title: "High CPU Usage".to_string(),
                message: format!(
                    "The processor is at {:.1}% sustained load.",
                    system.cpu_global_usage
                ),
                severity: AlertSeverity::Warning,
                timestamp: now,
            });
        }

        if system.ram_used_percent >= config.system.alert_ram_used_percent {
            alerts.push(Alert {
                id: "ram_usage_high".to_string(),
                title: "RAM Saturated".to_string(),
                message: format!(
                    "RAM usage at {:.1}% ({:.1} GB used).",
                    system.ram_used_percent,
                    system.ram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
                ),
                severity: AlertSeverity::Warning,
                timestamp: now,
            });
        }

        // 4. Network connectivity.
        if !network.is_connected {
            alerts.push(Alert {
                id: "net_offline".to_string(),
                title: "No Internet Connection".to_string(),
                message: format!(
                    "No ping reply from {} (possible network outage or unreachable gateway).",
                    network.ping_target
                ),
                severity: AlertSeverity::Warning,
                timestamp: now,
            });
        }

        // 5. Docker and Docker Compose.
        for container in &system.docker_containers {
            if !container.is_healthy {
                alerts.push(Alert {
                    id: format!("docker_unhealthy_{}", container.name),
                    title: format!("Unhealthy Docker Container: {}", container.name),
                    message: format!("The container reports status '{}'.", container.status),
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
                        title: format!("Remote Server Disconnected: {}", node.name),
                        message: format!(
                            "The remote server at '{}' is not responding ({}).",
                            node.address,
                            node.error_message.as_deref().unwrap_or("No response")
                        ),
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
                            title: format!("Disk Space on {} ({})", node.name, disk.label),
                            message: format!(
                                "Disk '{}' at {:.1}% usage. {} left.",
                                disk.mount_point,
                                disk.used_percent,
                                DiskMetrics::format_bytes(disk.free_bytes)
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
                            title: format!("High CPU on {}", node.name),
                            message: format!("CPU usage at {:.1}%.", sys.cpu_global_usage),
                            severity: AlertSeverity::Warning,
                            timestamp: now,
                        });
                    }
                    if sys.ram_used_percent >= config.system.alert_ram_used_percent {
                        alerts.push(Alert {
                            id: format!("remote_{}_ram_high", node.id),
                            title: format!("RAM Saturated on {}", node.name),
                            message: format!("RAM usage at {:.1}%.", sys.ram_used_percent),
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
