#!/usr/bin/env bash
# ==============================================================================
# Addon de Ejemplo: Monitoreo de UPS / SAI (Sistema de Alimentación Ininterrumpida)
# Compatible con cualquier script que produzca JSON en stdout.
# Contrato v1 (ADDONS_GUIDE.md): sin "id" (manda el nombre del archivo:
# "ejemplo_ups"); alertas en "alerts" con "key" estable. Necesita chmod +x.
# ==============================================================================

# Simulación de lectura de parámetros (en producción usar por ejemplo: upsc apcups@localhost)
BATTERY=100
LOAD=18
VOLTAGE=228
STATUS="OL" # OL = On Line, OB = On Battery

ESTADO="ok"
LINEA="Red Eléctrica"
ALERTAS=""
if [ "$STATUS" = "OB" ]; then
    ESTADO="warning"
    LINEA="Batería"
    ALERTAS="{ \"key\": \"ups_en_bateria\", \"title\": \"Corte de luz\", \"message\": \"El UPS funciona con batería al ${BATTERY}%.\", \"severity\": \"warning\" }"
fi

cat <<EOF
{
  "api": 1,
  "title": "UPS / SAI Principal",
  "status": "${ESTADO}",
  "metrics": [
    {
      "label": "Batería",
      "value": "${BATTERY}%",
      "status": "ok"
    },
    {
      "label": "Carga",
      "value": "${LOAD}%",
      "status": "ok"
    },
    {
      "label": "Voltaje",
      "value": "${VOLTAGE}V",
      "status": "ok"
    },
    {
      "label": "Línea",
      "value": "${LINEA}",
      "status": "${ESTADO}"
    }
  ],
  "alerts": [${ALERTAS}]
}
EOF
exit 0
