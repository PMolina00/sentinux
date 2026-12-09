#!/usr/bin/env bash
# ==============================================================================
# Addon: internal battery / UPS (reads /sys/class/power_supply)
# Shows charge, state and estimated time. If the machine has no battery
# (e.g. an all-in-one without a pack), it says so without flagging an error.
# Contract v1 (ADDONS_GUIDE.md): no "id" (the file name decides), alerts in
# "alerts" with a stable "key" (the message carries the % and changes).
# ==============================================================================

BAT=""
AC_ONLINE=""
for d in /sys/class/power_supply/*; do
    [ -e "$d/type" ] || continue
    case "$(cat "$d/type" 2>/dev/null)" in
        Battery) [ -z "$BAT" ] && BAT="$d" ;;
        Mains) AC_ONLINE="$(cat "$d/online" 2>/dev/null)" ;;
    esac
done

if [ -z "$BAT" ]; then
    cat <<EOF
{
  "title": "Battery",
  "status": "ok",
  "metrics": [
    { "label": "Battery", "value": "No battery", "status": "info" },
    { "label": "Power", "value": "Mains", "status": "ok" }
  ],
  "alerts": []
}
EOF
    exit 0
fi

CAP="$(cat "$BAT/capacity" 2>/dev/null || echo 0)"
STATE="$(cat "$BAT/status" 2>/dev/null || echo Unknown)"

case "$STATE" in
    Charging) STATE_TXT="Charging" ;;
    Discharging) STATE_TXT="Discharging" ;;
    Full) STATE_TXT="Full" ;;
    "Not charging") STATE_TXT="Plugged in" ;;
    *) [ "$AC_ONLINE" = "1" ] && STATE_TXT="Plugged in" || STATE_TXT="$STATE" ;;
esac

# Estimated time: energy_now/power_now (µWh/µW) or charge_now/current_now (µAh/µA)
read_num() { cat "$1" 2>/dev/null || echo 0; }
NOW=$(read_num "$BAT/energy_now"); RATE=$(read_num "$BAT/power_now"); FULL=$(read_num "$BAT/energy_full")
if [ "$NOW" -eq 0 ]; then
    NOW=$(read_num "$BAT/charge_now"); RATE=$(read_num "$BAT/current_now"); FULL=$(read_num "$BAT/charge_full")
fi
ETA="-"
if [ "$RATE" -gt 0 ]; then
    if [ "$STATE" = "Discharging" ]; then
        MIN=$(( NOW * 60 / RATE ))
    elif [ "$STATE" = "Charging" ] && [ "$FULL" -gt "$NOW" ]; then
        MIN=$(( (FULL - NOW) * 60 / RATE ))
    else
        MIN=""
    fi
    [ -n "$MIN" ] && ETA="$(( MIN / 60 ))h $(( MIN % 60 ))m"
fi

CAP_STATUS="ok"; STATUS="ok"; ALERTS=""
if [ "$STATE" = "Discharging" ]; then
    CAP_STATUS="warning"
    if [ "$CAP" -lt 15 ]; then
        CAP_STATUS="critical"; STATUS="warning"
        ALERTS='{ "key": "bateria_critica", "title": "Battery critical", "message": "The machine is running on battery at '"$CAP"'%. It will shut down cleanly below 10%.", "severity": "critical" }'
    elif [ "$CAP" -lt 40 ]; then
        STATUS="warning"
        ALERTS='{ "key": "bateria_baja", "title": "Power cut: battery low", "message": "The machine is running on battery at '"$CAP"'%.", "severity": "warning" }'
    fi
fi

cat <<EOF
{
  "title": "Battery",
  "status": "$STATUS",
  "metrics": [
    { "label": "Charge", "value": "${CAP}%", "status": "$CAP_STATUS" },
    { "label": "State", "value": "$STATE_TXT", "status": "$([ "$STATE" = "Discharging" ] && echo warning || echo ok)" },
    { "label": "Time", "value": "$ETA", "status": "info" }
  ],
  "alerts": [${ALERTS}]
}
EOF
exit 0
