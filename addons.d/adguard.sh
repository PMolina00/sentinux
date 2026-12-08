#!/bin/sh
# ==============================================================================
# Addon: AdGuard Home — consultas DNS y bloqueos (API /control/stats y /status)
# OBSOLETO (modo legado, api 0): migrado a addons/adguard/ (manifiesto v1).
# Si el host activa addons/adguard, este script queda tapado (mismo id) y el
# kiosk solo lo anota en el registro. Bórralo de /opt/sentinux/addons.d/ al migrar.
# Credenciales en /opt/sentinux/adguard.env (modo 600):
#   ADGUARD_URL=http://127.0.0.1:3000
#   ADGUARD_USER=...
#   ADGUARD_PASS=...
# Cachea la respuesta 60 s: Sentinux ejecuta los addons cada 10 s y arrancar
# python3 en cada pasada es caro en CPUs modestas.
# ==============================================================================

CACHE=/run/sentinux-adguard.json
ENV_FILE="${ADGUARD_ENV:-/opt/sentinux/adguard.env}"

if [ -f "$CACHE" ] && [ $(( $(date +%s) - $(stat -c %Y "$CACHE") )) -lt 60 ]; then
    cat "$CACHE"
    exit 0
fi

out=$(ENV_FILE="$ENV_FILE" python3 - <<'EOF'
import base64, json, os, urllib.request

def fmt(n):
    return f"{n:,}".replace(",", ".")

def payload(status, metrics, alert=None):
    p = {"id": "adguard", "title": "AdGuard Home", "status": status, "metrics": metrics}
    if alert:
        p["alert"] = alert
    return p

env = {}
try:
    with open(os.environ["ENV_FILE"]) as f:
        for line in f:
            if "=" in line and not line.lstrip().startswith("#"):
                k, v = line.strip().split("=", 1)
                env[k] = v
except OSError:
    print(json.dumps(payload("warning", [{"label": "Config", "value": "Falta adguard.env", "status": "warning"}])))
    raise SystemExit(0)

base = env.get("ADGUARD_URL", "http://127.0.0.1:3000").rstrip("/")
auth = base64.b64encode(f"{env.get('ADGUARD_USER', '')}:{env.get('ADGUARD_PASS', '')}".encode()).decode()

def get(path):
    req = urllib.request.Request(base + path, headers={"Authorization": "Basic " + auth})
    with urllib.request.urlopen(req, timeout=1.5) as r:
        return json.load(r)

try:
    status = get("/control/status")
    stats = get("/control/stats")
except Exception as e:
    print(json.dumps(payload(
        "critical",
        [{"label": "Estado", "value": "Sin respuesta", "status": "critical"}],
        {"title": "AdGuard caído", "message": f"El DNS de Tailscale no responde: {e}"[:120], "severity": "critical"},
    )))
    raise SystemExit(3)  # no cachear el fallo

queries = stats.get("num_dns_queries", 0)
blocked = stats.get("num_blocked_filtering", 0)
pct = blocked * 100 / queries if queries else 0.0
top = stats.get("top_blocked_domains") or []
top_domain, top_count = next(iter(top[0].items())) if top else ("-", 0)
clients = len(stats.get("top_clients") or [])
protected = status.get("protection_enabled", False) and status.get("running", False)

metrics = [
    {"label": "Protección", "value": "Activa" if protected else "Pausada",
     "status": "ok" if protected else "warning"},
    {"label": "Consultas 24 h", "value": fmt(queries), "status": "info"},
    {"label": "Bloqueadas", "value": f"{fmt(blocked)} ({pct:.1f}%)", "status": "ok",
     "progress_percent": round(pct, 1)},
    {"label": "Más bloqueado", "value": f"{top_domain} ({fmt(top_count)})"[:40], "status": "info"},
    {"label": "Clientes", "value": str(clients), "status": "info"},
]
print(json.dumps(payload("ok" if protected else "warning", metrics), ensure_ascii=False))
EOF
)
rc=$?
printf '%s\n' "$out"
if [ $rc -eq 0 ]; then
    printf '%s\n' "$out" > "$CACHE.tmp" && mv "$CACHE.tmp" "$CACHE"
fi
exit 0
