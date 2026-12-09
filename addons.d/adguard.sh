#!/bin/sh
# ==============================================================================
# Addon: AdGuard Home — DNS queries and blocks (API /control/stats and /status)
# DEPRECATED (legacy mode, api 0): superseded by addons/adguard/ (v1 manifest).
# If the host enables addons/adguard, this script is shadowed (same id) and the
# kiosk only notes it in the log. Delete it from /opt/sentinux/addons.d/ when migrating.
# Credentials in /opt/sentinux/adguard.env (mode 600):
#   ADGUARD_URL=http://127.0.0.1:3000
#   ADGUARD_USER=...
#   ADGUARD_PASS=...
# Caches the response for 60 s: Sentinux runs addons every 10 s and starting
# python3 on every pass is expensive on modest CPUs.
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
    return f"{n:,}"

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
    print(json.dumps(payload("warning", [{"label": "Config", "value": "Missing adguard.env", "status": "warning"}])))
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
        [{"label": "Status", "value": "No response", "status": "critical"}],
        {"title": "AdGuard down", "message": f"DNS is not responding: {e}"[:120], "severity": "critical"},
    )))
    raise SystemExit(3)  # do not cache the failure

queries = stats.get("num_dns_queries", 0)
blocked = stats.get("num_blocked_filtering", 0)
pct = blocked * 100 / queries if queries else 0.0
top = stats.get("top_blocked_domains") or []
top_domain, top_count = next(iter(top[0].items())) if top else ("-", 0)
clients = len(stats.get("top_clients") or [])
protected = status.get("protection_enabled", False) and status.get("running", False)

metrics = [
    {"label": "Protection", "value": "Active" if protected else "Paused",
     "status": "ok" if protected else "warning"},
    {"label": "Queries 24 h", "value": fmt(queries), "status": "info"},
    {"label": "Blocked", "value": f"{fmt(blocked)} ({pct:.1f}%)", "status": "ok",
     "progress_percent": round(pct, 1)},
    {"label": "Top blocked", "value": f"{top_domain} ({fmt(top_count)})"[:40], "status": "info"},
    {"label": "Clients", "value": str(clients), "status": "info"},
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
