#!/usr/bin/env bash
# ==============================================================================
# Addon: Batería / UPS interno (lee /sys/class/power_supply)
# Muestra carga, estado y tiempo estimado. Si el equipo no tiene batería
# (por ejemplo un all-in-one sin pack), lo informa sin marcar error.
# Contrato v1 (ADDONS_GUIDE.md): sin "id" (manda el nombre del archivo),
# alertas en "alerts" con "key" estable (el mensaje lleva el % y cambia).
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
  "title": "Batería",
  "status": "ok",
  "metrics": [
    { "label": "Batería", "value": "Sin batería", "status": "info" },
    { "label": "Alimentación", "value": "Red eléctrica", "status": "ok" }
  ],
  "alerts": []
}
EOF
    exit 0
fi

CAP="$(cat "$BAT/capacity" 2>/dev/null || echo 0)"
STATE="$(cat "$BAT/status" 2>/dev/null || echo Unknown)"

case "$STATE" in
    Charging) STATE_TXT="Cargando" ;;
    Discharging) STATE_TXT="Descargando" ;;
    Full) STATE_TXT="Completa" ;;
    "Not charging") STATE_TXT="Enchufado" ;;
    *) [ "$AC_ONLINE" = "1" ] && STATE_TXT="Enchufado" || STATE_TXT="$STATE" ;;
esac

# Tiempo estimado: energy_now/power_now (µWh/µW) o charge_now/current_now (µAh/µA)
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
        ALERTS='{ "key": "bateria_critica", "title": "Batería crítica", "message": "El equipo funciona con batería al '"$CAP"'%. Se apagará de forma ordenada por debajo del 10%.", "severity": "critical" }'
    elif [ "$CAP" -lt 40 ]; then
        STATUS="warning"
        ALERTS='{ "key": "bateria_baja", "title": "Corte de luz: batería baja", "message": "El equipo funciona con batería al '"$CAP"'%.", "severity": "warning" }'
    fi
fi

cat <<EOF
{
  "title": "Batería",
  "status": "$STATUS",
  "metrics": [
    { "label": "Carga", "value": "${CAP}%", "status": "$CAP_STATUS" },
    { "label": "Estado", "value": "$STATE_TXT", "status": "$([ "$STATE" = "Discharging" ] && echo warning || echo ok)" },
    { "label": "Tiempo", "value": "$ETA", "status": "info" }
  ],
  "alerts": [${ALERTS}]
}
EOF
exit 0
