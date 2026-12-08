#!/usr/bin/env python3
# ==============================================================================
# Addon de Ejemplo: Monitoreo de Tareas de Backup / Copias de Seguridad
# Compatible con scripts en Python3, Ruby, Node.js, Go o binarios compilados
# ==============================================================================

import json
import sys
from datetime import datetime

# Simulación de verificación de log de backup (Restic, Borg, rsync, etc.)
payload = {
    "title": "Sistema de Backup (Restic)",
    "status": "ok",
    "metrics": [
        {
            "label": "Última Copia",
            "value": "Hoy 04:00 AM",
            "status": "ok"
        },
        {
            "label": "Archivos",
            "value": "184,290",
            "status": "info"
        },
        {
            "label": "Tamaño Snapshot",
            "value": "34.2 GB",
            "status": "ok"
        },
        {
            "label": "Integridad",
            "value": "100% OK",
            "status": "ok"
        }
    ],
    "alerts": []
}

# Si quisiéramos disparar una alerta por backup fallido o desactualizado:
# payload["status"] = "warning"
# payload["alerts"].append({
#     "id": "backup_delayed",
#     "title": "Alerta de Backup",
#     "message": "Hace más de 24h que no se completa un respaldo",
#     "severity": "warning"
# })

print(json.dumps(payload, indent=2))
sys.exit(0)
