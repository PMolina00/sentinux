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

        // 1. Alertas de Almacenamiento (Discos locales y en red)
        for disk in disks {
            if !disk.is_accessible {
                let title = if disk.is_network {
                    format!("Storage en Red Desconectado: {}", disk.label)
                } else {
                    format!("Disco Inaccesible: {}", disk.label)
                };
                alerts.push(Alert {
                    id: format!("disk_unavail_{}", disk.mount_point),
                    title,
                    message: format!(
                        "El punto de montaje '{}' no responde o está desconectado.",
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
                    title: format!("Espacio Crítico en Disco: {}", disk.label),
                    message: format!(
                        "Uso al {:.1}% ({}/{}). Quedan solo {}.",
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

        // 2. Alertas de Temperatura de CPU
        if let Some(temp) = system.cpu_temp_celsius {
            if temp >= config.system.alert_cpu_temp_celsius {
                alerts.push(Alert {
                    id: "cpu_temp_high".to_string(),
                    title: "Sobrecalentamiento de Procesador".to_string(),
                    message: format!(
                        "La temperatura del CPU ha alcanzado los {:.1}°C (umbral: {:.1}°C).",
                        temp, config.system.alert_cpu_temp_celsius
                    ),
                    severity: AlertSeverity::Critical,
                    timestamp: now,
                });
            }
        }

        // 3. Alertas de Saturación de Recursos (CPU y RAM)
        if system.cpu_global_usage >= config.system.alert_cpu_used_percent {
            alerts.push(Alert {
                id: "cpu_usage_high".to_string(),
                title: "Uso Elevado de CPU".to_string(),
                message: format!(
                    "El procesador se encuentra al {:.1}% de carga continua.",
                    system.cpu_global_usage
                ),
                severity: AlertSeverity::Warning,
                timestamp: now,
            });
        }

        if system.ram_used_percent >= config.system.alert_ram_used_percent {
            alerts.push(Alert {
                id: "ram_usage_high".to_string(),
                title: "Memoria RAM Saturada".to_string(),
                message: format!(
                    "Consumo de RAM al {:.1}% ({:.1} GB usados).",
                    system.ram_used_percent,
                    system.ram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
                ),
                severity: AlertSeverity::Warning,
                timestamp: now,
            });
        }

        // 4. Alerta de Conectividad de Red
        if !network.is_connected {
            alerts.push(Alert {
                id: "net_offline".to_string(),
                title: "Sin Conexión a Internet".to_string(),
                message: format!(
                    "No hay respuesta de ping hacia {} (posible corte de red o gateway inaccesible).",
                    network.ping_target
                ),
                severity: AlertSeverity::Warning,
                timestamp: now,
            });
        }

        // 5. Alertas de Docker y Docker Compose
        for container in &system.docker_containers {
            if !container.is_healthy {
                alerts.push(Alert {
                    id: format!("docker_unhealthy_{}", container.name),
                    title: format!("Contenedor Docker Inestable: {}", container.name),
                    message: format!("El contenedor reporta estado '{}'.", container.status),
                    severity: AlertSeverity::Warning,
                    timestamp: now,
                });
            }
        }

        // 6. Alertas de Nodos y Servidores Remotos (Addon Multi-Servidor)
        for node in remote_nodes {
            if !node.is_online {
                if node.alert_on_disconnect {
                    alerts.push(Alert {
                        id: format!("remote_node_offline_{}", node.id),
                        title: format!("Servidor Remoto Desconectado: {}", node.name),
                        message: format!(
                            "El servidor remoto en '{}' no responde ({}).",
                            node.address,
                            node.error_message.as_deref().unwrap_or("Sin respuesta")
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
                            title: format!("Espacio en {} ({})", node.name, disk.label),
                            message: format!(
                                "Disco '{}' al {:.1}% de uso. Quedan {}.",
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
                            title: format!("CPU Elevado en {}", node.name),
                            message: format!("Uso de CPU al {:.1}%.", sys.cpu_global_usage),
                            severity: AlertSeverity::Warning,
                            timestamp: now,
                        });
                    }
                    if sys.ram_used_percent >= config.system.alert_ram_used_percent {
                        alerts.push(Alert {
                            id: format!("remote_{}_ram_high", node.id),
                            title: format!("RAM Saturada en {}", node.name),
                            message: format!("Consumo de RAM al {:.1}%.", sys.ram_used_percent),
                            severity: AlertSeverity::Warning,
                            timestamp: now,
                        });
                    }
                }
            }
        }

        // 7. Alertas de Addons Externos (alert y alerts[]; id estable por key o título)
        for addon in addons {
            push_addon_alerts(&mut alerts, addon, &addon.id, "[Addon]", now);
        }
        // 8. Addons de los nodos remotos (los que exporta su agente en /api/status)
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
    // Un dato obsoleto conserva sus alertas: que el addon falle no debe
    // borrar en silencio una alerta que seguía vigente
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
