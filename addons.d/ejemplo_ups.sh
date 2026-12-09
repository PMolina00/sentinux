#!/usr/bin/env bash
# ==============================================================================
# Example addon: UPS monitoring (uninterruptible power supply)
# Works with any script that prints JSON on stdout.
# Contract v1 (ADDONS_GUIDE.md): no "id" (the file name decides:
# "ejemplo_ups"); alerts in "alerts" with a stable "key". Needs chmod +x.
# ==============================================================================

# Simulated reading of the parameters (in production use e.g. upsc apcups@localhost)
BATTERY=100
LOAD=18
VOLTAGE=228
STATUS="OL" # OL = On Line, OB = On Battery

STATE="ok"
LINE="Mains"
ALERTS=""
if [ "$STATUS" = "OB" ]; then
    STATE="warning"
    LINE="Battery"
    ALERTS="{ \"key\": \"ups_en_bateria\", \"title\": \"Power cut\", \"message\": \"The UPS is running on battery at ${BATTERY}%.\", \"severity\": \"warning\" }"
fi

cat <<EOF
{
  "api": 1,
  "title": "Main UPS",
  "status": "${STATE}",
  "metrics": [
    {
      "label": "Battery",
      "value": "${BATTERY}%",
      "status": "ok"
    },
    {
      "label": "Load",
      "value": "${LOAD}%",
      "status": "ok"
    },
    {
      "label": "Voltage",
      "value": "${VOLTAGE}V",
      "status": "ok"
    },
    {
      "label": "Line",
      "value": "${LINE}",
      "status": "${STATE}"
    }
  ],
  "alerts": [${ALERTS}]
}
EOF
exit 0
