# Agente y protocolo

[English](agente-protocolo.md) | **Español**

Nota de desarrollo dirigida a quien mantenga el agente HTTP (`sentinux --agent`) y el cliente de nodos remotos. Resume los cambios ya hechos en el protocolo del agente (puntos A1 a A10), sus decisiones, una propuesta de hardening de systemd que luego se aplicó con ajustes, los pendientes del proyecto y el modelo de amenazas. Los ejemplos usan una flota de hosts de ejemplo (`nodo1` a `nodo4`); `nodo2` y `nodo3` ejecutan agente.

Área: `src/agent.rs`, `src/models/remote_node.rs`, `src/collectors/remote_node_collector.rs`,
parte HTTP de `feed_collector.rs`, sección agent de `config.rs`.

## Qué se hizo

| Punto | Cambio |
|---|---|
| A1 | `AgentStatusPayload` con `protocol` (=1) y `agent_version`; `GET /api/version`; cabecera `X-Sentinux-Protocol` en toda respuesta; aviso de desajuste en el nodo (`version_warning`) |
| A2 | Agente no arranca con bind no loopback sin `api_token` (`agent.allow_insecure_no_token`); puerto por defecto 9095 |
| A3 | accept + `try_acquire` + 503 inmediato; cabeceras 2 s; 8 conex./IP; 20 POST/min/IP |
| A4 | Tope 256 KB por trozos en `/api/status` y `/api/feed` del kiosk |
| A6 | Single-flight del refresco de métricas; `collect()` en `spawn_blocking` |
| A8 | `buffer_unordered(8)`, backoff exponencial con jitter, `no_proxy`, métricas obsoletas, `connect_timeout` en feed |
| A9 | Log a stderr de 401/403/429/503 con IP, máx. 10 líneas por 10 s (+ aviso de omitidas) |
| A10 | ARCHITECTURE.es.md (sección agente) |

## Decisiones

- **Un solo punto de versión**: `models/remote_node.rs::agent_version()` (devuelve `crate::version::version_string()`).
  Hoy devuelve `<versión>+<sha12>` (vía `build.rs` y `src/version.rs`).
- **Aviso de versión**: protocolo distinto (incluido 0 = agente anterior al versionado) o `agent_version`
  distinta. Un agente viejo siempre avisa "agente sin versión de protocolo" hasta actualizarlo; es esperado.
  Se muestra en `remote_nodes_card` (línea 1, color `caution`) y `nodes_view` (fila 0 si cabe).
  Lo compone `RemoteNodeMetrics::note()` (aviso + "reintento en N s").
- **Obsoletas**: un nodo caído mantiene `system`/`disks` pero con `is_online=false`; las vistas ya
  filtran por `is_online`, así que visualmente no cambia nada salvo que el dato sigue en el modelo
  (`is_stale()`). Mostrarlas atenuadas en las vistas queda pendiente (no se tocaron).
- **Backoff**: 2 fallos seguidos reintentan en cada tick; desde el 3.º espera `2^(n-2)·update_interval_sec`
  hasta 120 s, ±20 % de jitter. Un éxito reinicia. La cuenta atrás se refresca en cada tick.
- **Límite de POST por IP** se aplica antes de la autenticación, para frenar adivinar `write_token`.
  Las GET con token malo solo se registran (401), no se limitan.
- **Serde**: `#[serde(default)]` a nivel de contenedor en `SystemMetrics`, `CpuCoreInfo`,
  `ProcessInfo`, `DockerContainerInfo`, `DiskMetrics` (tocados en `models/system.rs` y `storage.rs`;
  `DiskMetrics` ganó `Default`).
- Tests de contrato: `src/models/fixtures/status_f421217.json` (respuesta congelada de una versión anterior del agente,
  reconstruida a mano a partir de los structs de esa versión, que eran idénticos) y un struct
  `LegacyPayload` que replica el modelo viejo.

## Cómo probar

- `cargo test --release`. Smoke manual:
  `printf 'agent:\n  port: 19095\n  bind_address: "127.0.0.1"\n' > t.yaml; sentinux --agent --config t.yaml`
  y `curl -si localhost:19095/api/version`. Con `bind_address` por defecto y sin token debe negarse a arrancar.
- Los tests corren en Windows y en Linux; el smoke manual requiere un entorno donde se pueda abrir el puerto.

## Requisito de despliegue (incompatible)

nodo3 y nodo2 (y cualquier otro nodo con agente) deben tener `agent.api_token` ANTES de actualizar el binario, y el mismo valor en
`remote_nodes.servers[].token` del kiosk. Si no, el servicio sale con error y systemd lo reinicia en bucle.

## A7: propuesta de hardening systemd

Esta fue la propuesta original. Una versión ajustada ya está aplicada en `deploy/units/sentinux-agent.service.d/hardening.conf` (por ejemplo, con otro conjunto de capacidades); lo que sigue se conserva como razonamiento de partida.

Qué necesita el agente de verdad: leer `/proc` y `/sys` (sysinfo, temperaturas), el socket Docker
(`/var/run/docker.sock`) para listar contenedores, sockets TCP entrantes (IPv4/IPv6) y salientes a
127.0.0.1 (gateway `agent.ask`), `statvfs` de los puntos de montaje, y escribir en `/var/lib/sentinux`
(actions_file). No necesita capacidades, ni raw sockets, ni módulos.

```ini
# Añadir a [Service] de sentinux-agent.service
CapabilityBoundingSet=
AmbientCapabilities=
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
SystemCallFilter=@system-service
SystemCallFilter=~@privileged @resources @mount @swap @reboot @raw-io @debug @cpu-emulation @obsolete
SystemCallArchitectures=native
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectClock=yes
ProtectHostname=yes
ProtectControlGroups=yes
PrivateDevices=yes
RestrictNamespaces=yes
RestrictRealtime=yes
MemoryDenyWriteExecute=yes
MemoryMax=128M
TasksMax=64
LimitNOFILE=1024
UMask=0077
# Si el agente deja de correr como root (ver abajo), añadir:
# User=sentinux
# SupplementaryGroups=docker
```

Notas y riesgos (pendiente de verificar en servidores reales):
- `CapabilityBoundingSet=` vacío con `User=root` quita CAP_DAC_OVERRIDE: root ya no leería archivos de
  otros usuarios con permisos cerrados. Para `/proc/<pid>` de otros procesos hace falta
  `CAP_SYS_PTRACE` (nombres/cmdline de procesos ajenos) o `hidepid` sin restringir. Probar con
  `CapabilityBoundingSet=CAP_DAC_READ_SEARCH CAP_SYS_PTRACE` si faltan procesos en `top_processes`.
- Mejor aún: `User=sentinux` + `SupplementaryGroups=docker` (acceso al socket) y sin capacidades; el
  grupo docker equivale a root sobre el host, así que no mejora tanto como parece: valorar un proxy de
  solo lectura del socket Docker.
- `MemoryDenyWriteExecute` es seguro con Rust/musl; quitarlo si algún addon futuro usa JIT.
- `PrivateDevices=yes` oculta `/dev` real: si se leen temperaturas por `/sys` no afecta; si se usa
  `/dev/sd*` para SMART, quitarlo.
- Validar con `systemd-analyze security sentinux-agent` antes y después y probar `/api/status`.
- `ProtectSystem=strict` y `ReadWritePaths` ya existentes se mantienen.

## Pendiente / ideas (pendientes del proyecto)

- Mostrar métricas obsoletas atenuadas en las vistas (hoy se conservan en el modelo, no se pintan).
- Textos nuevos ("reintento en N s", avisos de versión) están en español fijo, sin pasar por `i18n.rs`.
- `X-Sentinux-Protocol` no se lee aún en el kiosk (se usa el campo del JSON); podría servir para
  detectar desajuste incluso con respuestas no JSON.
- Rate-limit de GET con token inválido por IP (hoy solo log).
- La caché de status sigue compartida por todos los clientes con TTL 1,5 s; el cuerpo no se comprime.
- `DiskCollector::collect` es `async` pero hace E/S bloqueante de `statvfs`; con un NFS caído podría
  frenar un worker (no verificado).
- Verificar que `to_canonical()` agrupa bien IPv4 mapeadas cuando el bind es `::`.
- Aviso de versión puede ser ruidoso en el despliegue escalonado (versiones distintas); considerar
  limitarlo a protocolo.
- En `main.rs` el kiosk no usa `/api/version`; podría sondearlo al arrancar para un diagnóstico más claro.

## Modelo de amenazas del agente

- **Transporte**: HTTP plano. Riesgo aceptado (S4): el agente debe escuchar solo en LAN de confianza o dentro de WireGuard; no exponer a Internet. Un bind no loopback sin token se rechaza al arrancar.
- **Tokens**: `agent.api_token` (lectura: GET `/api/status`, `/metrics`, `/api/version`, `/api/feed`) y `agent.write_token` (escritura: POST). Son independientes: el de lectura no autoriza POST y viceversa. Sin `write_token` todo POST da 403. `/health` y `/ping` son abiertos y no cuentan para ningún límite.
- **Comparación de token**: tiempo constante sobre max(len) con relleno de ceros; cabeceras `Authorization` duplicadas se rechazan.
- **Límites**: conexiones totales y por IP, cabeceras (tiempo y tamaño), cuerpo según `Content-Length` validado antes de leer (sin `Transfer-Encoding`, sin valores negativos/no numéricos/duplicados), plazo total por conexión, POST por IP/min, y fallos de auth (401/403) por IP: 20 en 60 s dan 429 durante 5 min a esa IP, también en GET (tabla acotada a 4096 IPs, purga por tiempo).
- **Rutas POST**: `/api/action` solo valida y registra (ack/done) una línea en el fichero de acciones; NO ejecuta comandos. `/api/ask` reenvía al gateway local configurado (solo loopback), un request a la vez.
- **Contrato**: el kiosk tolera agentes viejos (sin `protocol`/`agent_version`/`addons`) y nuevos (campos extra) y muestra `version_warning`; hay tests de contrato con fixture real antiguo y payload actual serializado.
