#!/usr/bin/env python3
# ==============================================================================
# Example addon: backup job monitoring
# Works with scripts in Python3, Ruby, Node.js, Go or compiled binaries
# ==============================================================================

import json
import sys
from datetime import datetime

# Simulated backup log check (Restic, Borg, rsync, etc.)
payload = {
    "title": "Backup system (Restic)",
    "status": "ok",
    "metrics": [
        {
            "label": "Last backup",
            "value": "Today 04:00 AM",
            "status": "ok"
        },
        {
            "label": "Files",
            "value": "184,290",
            "status": "info"
        },
        {
            "label": "Snapshot size",
            "value": "34.2 GB",
            "status": "ok"
        },
        {
            "label": "Integrity",
            "value": "100% OK",
            "status": "ok"
        }
    ],
    "alerts": []
}

# To raise an alert for a failed or outdated backup:
# payload["status"] = "warning"
# payload["alerts"].append({
#     "id": "backup_delayed",
#     "title": "Backup alert",
#     "message": "No backup has completed in over 24 h",
#     "severity": "warning"
# })

print(json.dumps(payload, indent=2))
sys.exit(0)
