use crate::collectors::{DiskCollector, SystemCollector};
use crate::config::AppConfig;
use crate::config::AskConfig;
use crate::models::remote_node::{agent_version, is_unsafe_char, VersionInfo, PROTOCOL_VERSION};
use crate::models::AgentStatusPayload;
use anyhow::Result;
use serde::Deserialize;
use std::collections::{HashMap, VecDeque};
use std::io::Read as _;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{RwLock, Semaphore};

struct CachedMetrics {
    payload_json: String,
    last_updated: Instant,
}

/// Tamaño máximo de la cabecera HTTP que se acepta
const MAX_REQUEST_BYTES: usize = 8 * 1024;
/// Tamaño máximo del archivo de feed que se sirve en /api/feed
const MAX_FEED_BYTES: u64 = 256 * 1024;

/// Tamaño máximo del cuerpo de POST /api/action
const MAX_ACTION_BODY: usize = 1024;
/// Tamaño máximo del cuerpo de POST /api/ask
const MAX_ASK_BODY: usize = 2048;
/// Tamaño máximo del archivo de acciones (si lo supera, 507)
const MAX_ACTIONS_FILE_BYTES: u64 = 1024 * 1024;
/// Largo máximo de la pregunta (en caracteres)
const MAX_PROMPT_CHARS: usize = 500;
/// Largo máximo de la respuesta devuelta al kiosk
const MAX_ANSWER_BYTES: usize = 8 * 1024;
/// Límites de frecuencia: acciones y preguntas por minuto
const ACTION_RATE_PER_MIN: usize = 30;
const ASK_RATE_PER_MIN: usize = 6;
/// Tiempo máximo para recibir las cabeceras (un cliente lento no retiene la conexión)
const HEADER_TIMEOUT: Duration = Duration::from_secs(2);
/// Tiempo máximo para recibir el cuerpo de una POST
const READ_TIMEOUT: Duration = Duration::from_secs(5);
/// Validez de la caché de /api/status
const CACHE_TTL: Duration = Duration::from_millis(1500);
/// Conexiones simultáneas máximas desde una misma IP
const MAX_CONN_PER_IP: usize = 8;
/// POST por minuto y por IP de origen (además del límite global)
const POST_RATE_PER_IP_PER_MIN: usize = 20;
/// IPs distintas que se recuerdan para los límites por IP
const MAX_TRACKED_IPS: usize = 4096;
/// Tareas simultáneas que responden 503 (si se agotan, se cierra sin responder)
const MAX_REJECT_TASKS: usize = 32;
/// Ventana y tope del log de rechazos
const LOG_WINDOW: Duration = Duration::from_secs(10);
const LOG_MAX_PER_WINDOW: u32 = 10;
/// Conexiones simultáneas máximas (el resto espera en el backlog del sistema)
const MAX_CONNECTIONS: usize = 64;
/// Plazo total de una conexión que no es /api/ask
const CONN_DEADLINE: Duration = Duration::from_secs(15);
/// Margen que se suma al timeout del gateway para el plazo total de /api/ask
const ASK_DEADLINE_EXTRA: Duration = Duration::from_secs(10);
/// Tiempo máximo para escribir la respuesta al cliente
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Tope de la respuesta del gateway que se lee en memoria
const MAX_UPSTREAM_BYTES: usize = 64 * 1024;
/// Una misma acción repetida dentro de esta ventana se descarta (202 sin escribir)
const DEDUP_WINDOW: Duration = Duration::from_secs(10 * 60);

/// Ruta pedida y si la autorización es válida, ya resuelto a partir de la petición.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    Health,
    Status,
    Version,
    Feed,
    Action,
    Ask,
    Unauthorized,
    /// POST sin `write_token` configurado: no se permiten escrituras sin token
    Forbidden,
    NotFound,
}

/// Errores al determinar el cuerpo de una petición POST
#[derive(Debug, PartialEq, Eq)]
enum BodyError {
    /// Sin Content-Length (o con Transfer-Encoding): 411
    Missing,
    /// Content-Length inválido o duplicado: 400
    Invalid,
    /// Content-Length mayor al máximo de la ruta: 413
    TooLarge,
}

/// Posición donde termina la cabecera (justo después de `\r\n\r\n`).
fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
}

/// Lee y valida `Content-Length` antes de leer el cuerpo.
fn content_length(head: &str, max: usize) -> Result<usize, BodyError> {
    let mut found: Option<usize> = None;
    for line in head.lines().skip(1) {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(BodyError::Missing);
        }
        if name.eq_ignore_ascii_case("content-length") {
            if found.is_some() {
                return Err(BodyError::Invalid);
            }
            let v = value.trim();
            if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
                return Err(BodyError::Invalid);
            }
            // Un número demasiado grande para u64 también es "demasiado grande"
            found = Some(v.parse::<usize>().unwrap_or(usize::MAX));
        }
    }
    match found {
        None => Err(BodyError::Missing),
        Some(n) if n > max => Err(BodyError::TooLarge),
        Some(n) => Ok(n),
    }
}

/// Ventana deslizante de 1 minuto: como mucho `max` eventos por minuto.
struct RateLimiter {
    max: usize,
    hits: Mutex<VecDeque<Instant>>,
}

impl RateLimiter {
    fn new(max: usize) -> Self {
        Self {
            max,
            hits: Mutex::new(VecDeque::new()),
        }
    }

    fn allow(&self, now: Instant) -> bool {
        let Ok(mut hits) = self.hits.lock() else {
            return false;
        };
        while hits
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= Duration::from_secs(60))
        {
            hits.pop_front();
        }
        if hits.len() >= self.max {
            return false;
        }
        hits.push_back(now);
        true
    }
}

/// Acciones ya vistas recientemente (en memoria): evita líneas duplicadas.
struct Dedup {
    seen: Mutex<HashMap<String, Instant>>,
}

impl Dedup {
    fn new() -> Self {
        Self {
            seen: Mutex::new(HashMap::new()),
        }
    }

    /// Devuelve true si la clave ya se vio dentro de la ventana; si no, la registra.
    fn is_duplicate(&self, key: &str, now: Instant) -> bool {
        let Ok(mut seen) = self.seen.lock() else {
            return false;
        };
        seen.retain(|_, t| now.saturating_duration_since(*t) < DEDUP_WINDOW);
        if seen.contains_key(key) {
            return true;
        }
        seen.insert(key.to_string(), now);
        false
    }

    /// Olvida una clave (la escritura falló: que pueda reintentarse).
    fn forget(&self, key: &str) {
        if let Ok(mut seen) = self.seen.lock() {
            seen.remove(key);
        }
    }
}

/// Estado compartido de las rutas POST.
struct PostState {
    dedup: Dedup,
    action_limiter: RateLimiter,
    ask_limiter: RateLimiter,
    /// Concurrencia 1 para /api/ask
    ask_busy: AtomicBool,
}

/// Libera `ask_busy` al terminar (incluso si la tarea se cancela).
struct BusyGuard<'a>(&'a AtomicBool);

impl<'a> BusyGuard<'a> {
    fn acquire(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(flag))
    }
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Cuerpo de POST /api/action
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionRequest {
    action: String,
    kind: String,
    id: String,
}

/// Cuerpo de POST /api/ask
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AskRequest {
    prompt: String,
}

/// `^[a-z]-[0-9a-f]{12}$`, comprobado a mano (sin crate regex).
fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 14
        && b[0].is_ascii_lowercase()
        && b[1] == b'-'
        && b[2..]
            .iter()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
}

/// Parsea y valida estrictamente el cuerpo de /api/action.
/// Combinaciones válidas: ack+notification (id `n-`) y done+task (id `t-`).
fn parse_action(body: &[u8]) -> Option<ActionRequest> {
    let req: ActionRequest = serde_json::from_slice(body).ok()?;
    let prefix = match (req.action.as_str(), req.kind.as_str()) {
        ("ack", "notification") => 'n',
        ("done", "task") => 't',
        _ => return None,
    };
    (valid_id(&req.id) && req.id.starts_with(prefix)).then_some(req)
}

/// Quita caracteres de control; saltos de línea y tabs se vuelven espacios.
fn sanitize_prompt(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter_map(|c| match c {
            '\n' | '\r' | '\t' => Some(' '),
            c if is_unsafe_char(c) => None,
            c => Some(c),
        })
        .collect();
    cleaned.trim().to_string()
}

/// Respuesta del modelo: sin caracteres de control (salvo saltos de línea) y con tope de 8 KB.
fn sanitize_answer(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        let c = match c {
            '\t' => ' ',
            '\n' => '\n',
            c if is_unsafe_char(c) => continue,
            c => c,
        };
        if out.len() + c.len_utf8() > MAX_ANSWER_BYTES {
            break;
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// Código numérico de una respuesta HTTP ya armada (`HTTP/1.1 401 ...`).
fn status_code(resp: &str) -> u16 {
    resp.split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0)
}

/// Conexiones simultáneas por IP de origen.
struct IpConns {
    max: usize,
    map: Mutex<HashMap<IpAddr, usize>>,
}

/// Libera el cupo de la IP al terminar la conexión.
struct IpConnGuard {
    owner: Arc<IpConns>,
    ip: IpAddr,
}

impl IpConns {
    fn new(max: usize) -> Self {
        Self {
            max,
            map: Mutex::new(HashMap::new()),
        }
    }

    fn acquire(self: &Arc<Self>, ip: IpAddr) -> Option<IpConnGuard> {
        let mut map = self.map.lock().ok()?;
        let n = map.entry(ip).or_insert(0);
        if *n >= self.max {
            return None;
        }
        *n += 1;
        Some(IpConnGuard {
            owner: Arc::clone(self),
            ip,
        })
    }
}

impl Drop for IpConnGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = self.owner.map.lock() {
            if let Some(n) = map.get_mut(&self.ip) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    map.remove(&self.ip);
                }
            }
        }
    }
}

/// Ventana de 1 minuto por IP de origen.
struct IpRateLimiter {
    max: usize,
    hits: Mutex<HashMap<IpAddr, VecDeque<Instant>>>,
}

impl IpRateLimiter {
    fn new(max: usize) -> Self {
        Self {
            max,
            hits: Mutex::new(HashMap::new()),
        }
    }

    fn allow(&self, ip: IpAddr, now: Instant) -> bool {
        let Ok(mut map) = self.hits.lock() else {
            return false;
        };
        let minute = Duration::from_secs(60);
        // Tope de IPs recordadas: se podan las vencidas para no crecer sin límite
        if map.len() >= MAX_TRACKED_IPS {
            map.retain(|_, q| {
                q.back()
                    .is_some_and(|t| now.saturating_duration_since(*t) < minute)
            });
            if map.len() >= MAX_TRACKED_IPS {
                return false;
            }
        }
        let q = map.entry(ip).or_default();
        while q
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= minute)
        {
            q.pop_front();
        }
        if q.len() >= self.max {
            return false;
        }
        q.push_back(now);
        true
    }
}

/// Fallos de autenticación (401/403) por IP: tras `AUTH_FAIL_MAX` en `AUTH_FAIL_WINDOW`
/// la IP recibe 429 durante `AUTH_BLOCK`. Cubre GET y POST (frena adivinar tokens).
const AUTH_FAIL_MAX: u32 = 20;
const AUTH_FAIL_WINDOW: Duration = Duration::from_secs(60);
const AUTH_BLOCK: Duration = Duration::from_secs(300);

type AuthFailEntry = (Instant, u32, Option<Instant>);

struct AuthFailLimiter {
    /// IP -> (inicio de ventana, fallos en ventana, bloqueada hasta)
    state: Mutex<HashMap<IpAddr, AuthFailEntry>>,
}

impl AuthFailLimiter {
    fn new() -> Self {
        Self {
            state: Mutex::new(HashMap::new()),
        }
    }

    fn is_blocked(&self, ip: IpAddr, now: Instant) -> bool {
        let Ok(map) = self.state.lock() else {
            return true;
        };
        map.get(&ip)
            .and_then(|e| e.2)
            .is_some_and(|until| now < until)
    }

    fn record_failure(&self, ip: IpAddr, now: Instant) {
        let Ok(mut map) = self.state.lock() else {
            return;
        };
        if map.len() >= MAX_TRACKED_IPS && !map.contains_key(&ip) {
            map.retain(|_, e| {
                e.2.is_some_and(|u| now < u)
                    || now.saturating_duration_since(e.0) < AUTH_FAIL_WINDOW
            });
            if map.len() >= MAX_TRACKED_IPS {
                return; // tabla llena de IPs activas: no crece
            }
        }
        let e = map.entry(ip).or_insert((now, 0, None));
        if now.saturating_duration_since(e.0) >= AUTH_FAIL_WINDOW {
            *e = (now, 0, e.2);
        }
        e.1 += 1;
        if e.1 >= AUTH_FAIL_MAX {
            *e = (now, 0, Some(now + AUTH_BLOCK));
        }
    }
}

/// Limita el log de rechazos (401/403/429/503) para que un ataque no inunde el journal.
struct LogLimiter {
    /// (inicio de ventana, líneas emitidas, líneas suprimidas)
    state: Mutex<(Instant, u32, u32)>,
}

impl LogLimiter {
    fn new() -> Self {
        Self {
            state: Mutex::new((Instant::now(), 0, 0)),
        }
    }

    /// Decide si se emite una línea ahora. Devuelve `(emitir, suprimidas_previas)`.
    fn decide(&self, now: Instant) -> (bool, u32) {
        let Ok(mut st) = self.state.lock() else {
            return (false, 0);
        };
        let mut previous = 0;
        if now.saturating_duration_since(st.0) >= LOG_WINDOW {
            previous = st.2;
            *st = (now, 0, 0);
        }
        if st.1 >= LOG_MAX_PER_WINDOW {
            st.2 += 1;
            return (false, 0);
        }
        st.1 += 1;
        (true, previous)
    }

    /// Escribe a stderr (journal) los rechazos con la IP de origen.
    fn log(&self, code: u16, ip: IpAddr) {
        if !matches!(code, 401 | 403 | 429 | 503) {
            return;
        }
        let (emit, suppressed) = self.decide(Instant::now());
        if suppressed > 0 {
            eprintln!(
                "agente: {suppressed} rechazos omitidos en la ventana anterior ({} s)",
                LOG_WINDOW.as_secs()
            );
        }
        if emit {
            eprintln!("agente: HTTP {code} para {ip}");
        }
    }
}

/// Responde 503 y cierra, sin leer nada de la petición.
async fn reject_busy(mut socket: tokio::net::TcpStream, _slot: tokio::sync::OwnedSemaphorePermit) {
    let resp = json_error("503 Service Unavailable", "Busy");
    let _ = tokio::time::timeout(Duration::from_secs(1), async {
        socket.write_all(resp.as_bytes()).await?;
        socket.shutdown().await
    })
    .await;
}

/// JSON cacheado si todavía es reciente.
async fn fresh_cache(cache: &RwLock<Option<CachedMetrics>>) -> Option<String> {
    let guard = cache.read().await;
    guard
        .as_ref()
        .filter(|c| c.last_updated.elapsed() <= CACHE_TTL)
        .map(|c| c.payload_json.clone())
}

/// JSON de `/api/status`. Un solo refresco a la vez (single-flight): los demás
/// esperan la puerta y reutilizan el resultado; la lectura de /proc va a un hilo
/// bloqueante para no frenar el runtime.
async fn status_json(
    cache: &RwLock<Option<CachedMetrics>>,
    gate: &tokio::sync::Mutex<()>,
    sys: &Arc<RwLock<SystemCollector>>,
    disks: &DiskCollector,
    addons: &RwLock<Vec<crate::models::AddonData>>,
) -> String {
    if let Some(json) = fresh_cache(cache).await {
        return json;
    }
    let _gate = gate.lock().await;
    // Otro cliente pudo refrescar mientras esperábamos
    if let Some(json) = fresh_cache(cache).await {
        return json;
    }
    let guard = Arc::clone(sys).write_owned().await;
    let collected = tokio::task::spawn_blocking(move || {
        let mut guard = guard;
        guard.collect()
    })
    .await;
    let Ok(sys_metrics) = collected else {
        // El hilo falló: se sirve lo último que haya, aunque esté viejo
        let guard = cache.read().await;
        return guard
            .as_ref()
            .map(|c| c.payload_json.clone())
            .unwrap_or_else(|| "{}".to_string());
    };
    let disk_metrics = disks.collect().await;
    let payload = AgentStatusPayload {
        system: sys_metrics,
        disks: disk_metrics,
        timestamp: chrono::Local::now().timestamp(),
        protocol: PROTOCOL_VERSION,
        agent_version: agent_version(),
        // Último resultado de los addons (corren por intervalo, nunca por petición)
        addons: addons.read().await.clone(),
    };
    let serialized = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
    *cache.write().await = Some(CachedMetrics {
        payload_json: serialized.clone(),
        last_updated: Instant::now(),
    });
    serialized
}

/// Comprueba que la URL apunte a un host loopback (127.0.0.0/8, ::1 o localhost).
/// Evita que `agent.ask` se use para llegar a otros equipos de la red.
fn is_loopback_url(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Sin credenciales embebidas (evita trucos tipo http://127.0.0.1@evil)
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return false;
    }
    let host = if let Some(v6) = authority.strip_prefix('[') {
        match v6.split_once(']') {
            Some((h, tail)) if tail.is_empty() || tail.starts_with(':') => h,
            _ => return false,
        }
    } else {
        authority.rsplit_once(':').map_or(authority, |(h, _)| h)
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// Compara dos secretos sin cortar en el primer byte distinto (tiempo constante
/// respecto del contenido), para no filtrar el token por diferencias de tiempo.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    // Se recorre siempre max(len) bytes, rellenando con 0 el más corto, de modo que
    // el tiempo no depende de dónde difiere ni de cuánto mide la entrada del atacante
    // más allá del máximo. La longitud se compara sin cortocircuito.
    let n = a.len().max(b.len());
    let mut diff = a.len() ^ b.len();
    for i in 0..n {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= (x ^ y) as usize;
    }
    std::hint::black_box(diff) == 0
}

/// Extrae el token de la cabecera `Authorization: Bearer <token>`.
/// Con más de una cabecera `Authorization` no devuelve nada (petición ambigua).
fn bearer_token(request: &str) -> Option<&str> {
    let mut values = request.lines().skip(1).filter_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("authorization")
            .then_some(value.trim())
    });
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then_some(token.trim())
}

/// Decide qué responder. `/health` y `/ping` siempre están abiertos; las rutas GET
/// exigen `agent.api_token` si está configurado y las POST exigen siempre
/// `agent.write_token` (el token de lectura no autoriza escrituras).
fn route(request: &str, api_token: Option<&str>, write_token: Option<&str>) -> Route {
    let first_line = request.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else {
        return Route::NotFound;
    };
    // Ignorar query string
    let path = path.split('?').next().unwrap_or(path);

    let (route, is_post) = match (method, path) {
        ("GET", "/health" | "/ping") => return Route::Health,
        ("GET", "/api/status" | "/metrics" | "/") => (Route::Status, false),
        ("GET", "/api/version") => (Route::Version, false),
        ("GET", "/api/feed") => (Route::Feed, false),
        ("POST", "/api/action") => (Route::Action, true),
        ("POST", "/api/ask") => (Route::Ask, true),
        _ => return Route::NotFound,
    };

    // Las escrituras nunca se permiten sin token de escritura, y solo ese las autoriza
    let expected = if is_post {
        match write_token.filter(|t| !t.is_empty()) {
            Some(t) => Some(t),
            None => return Route::Forbidden,
        }
    } else {
        api_token.filter(|t| !t.is_empty())
    };
    match expected {
        None => route,
        Some(expected) => match bearer_token(request) {
            Some(given) if constant_time_eq(given.as_bytes(), expected.as_bytes()) => route,
            _ => Route::Unauthorized,
        },
    }
}

fn http_response(status: &str, content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Sentinux-Protocol: {PROTOCOL_VERSION}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Opciones de apertura que no siguen enlaces simbólicos (unix) ni se cuelgan en
/// un FIFO: `O_NOFOLLOW | O_NONBLOCK`.
fn safe_open_options() -> std::fs::OpenOptions {
    #[allow(unused_mut)]
    let mut opts = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    opts
}

/// Lee el archivo del feed ya abierto: debe ser un archivo regular y se cuenta el
/// tamaño sobre el mismo descriptor (sin carreras entre comprobar y leer).
fn read_feed_blocking(path: &str) -> Option<String> {
    let mut opts = safe_open_options();
    opts.read(true);
    let file = opts.open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_FEED_BYTES {
        return None;
    }
    let mut content = String::new();
    // El archivo pudo crecer tras el metadata: se lee con tope y se rechaza si lo pasa
    let n = file
        .take(MAX_FEED_BYTES + 1)
        .read_to_string(&mut content)
        .ok()?;
    if n as u64 > MAX_FEED_BYTES {
        return None;
    }
    // Solo servir JSON válido, para no propagar un archivo a medio escribir
    serde_json::from_str::<serde_json::Value>(&content).ok()?;
    Some(content)
}

/// Lee el feed del disco en cada petición (el generador lo reescribe aparte).
async fn read_feed(path: Option<&str>) -> Option<String> {
    let path = path.filter(|p| !p.is_empty())?.to_string();
    tokio::task::spawn_blocking(move || read_feed_blocking(&path))
        .await
        .ok()?
}

/// Respuesta JSON corta; `msg` nunca debe contener detalles internos.
fn json_error(status: &str, msg: &str) -> String {
    let body = serde_json::json!({ "error": msg }).to_string();
    http_response(status, "application/json; charset=utf-8", &body)
}

/// Estado HTTP para un error de cuerpo.
fn body_error_response(e: &BodyError) -> String {
    match e {
        BodyError::Missing => json_error("411 Length Required", "Content-Length required"),
        BodyError::Invalid => json_error("400 Bad Request", "Invalid Content-Length"),
        BodyError::TooLarge => json_error("413 Payload Too Large", "Body too large"),
    }
}

/// Agrega una línea al archivo de acciones (append, nunca trunca; 0600 en unix).
/// Devuelve `Ok(false)` si el archivo ya supera el máximo.
fn append_action_line(path: &str, line: &str) -> std::io::Result<bool> {
    use std::io::Write;
    // Sin seguir enlaces simbólicos: el agente corre como root
    let mut opts = safe_open_options();
    opts.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    let meta = file.metadata()?;
    // Se verifica sobre el archivo ya abierto (no sobre la ruta)
    if !meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "no es un archivo regular",
        ));
    }
    if meta.len() > MAX_ACTIONS_FILE_BYTES {
        return Ok(false);
    }
    // Una sola escritura para que las líneas no se mezclen
    file.write_all(line.as_bytes())?;
    Ok(true)
}

async fn handle_action(body: &[u8], actions_file: Option<&str>, state: &PostState) -> String {
    let Some(path) = actions_file.filter(|p| !p.is_empty()) else {
        return json_error("404 Not Found", "Not available");
    };
    let Some(req) = parse_action(body) else {
        return json_error("400 Bad Request", "Invalid action");
    };
    // Misma acción vista hace poco: se acepta pero no se vuelve a escribir
    let dedup_key = format!("{}|{}|{}", req.action, req.kind, req.id);
    if state.dedup.is_duplicate(&dedup_key, Instant::now()) {
        return http_response(
            "202 Accepted",
            "application/json; charset=utf-8",
            "{\"ok\":true}",
        );
    }
    if !state.action_limiter.allow(Instant::now()) {
        state.dedup.forget(&dedup_key);
        return json_error("429 Too Many Requests", "Rate limit exceeded");
    }
    let mut line = serde_json::json!({
        "ts": chrono::Local::now().to_rfc3339(),
        "action": req.action,
        "kind": req.kind,
        "id": req.id,
    })
    .to_string();
    line.push('\n');

    let path = path.to_string();
    match tokio::task::spawn_blocking(move || append_action_line(&path, &line)).await {
        Ok(Ok(true)) => http_response(
            "202 Accepted",
            "application/json; charset=utf-8",
            "{\"ok\":true}",
        ),
        Ok(Ok(false)) => {
            state.dedup.forget(&dedup_key);
            json_error("507 Insufficient Storage", "Actions file full")
        }
        _ => {
            state.dedup.forget(&dedup_key);
            json_error("500 Internal Server Error", "Could not store action")
        }
    }
}

/// Extrae `choices[0].message.content` de una respuesta OpenAI-compatible.
fn extract_answer(v: &serde_json::Value) -> Option<String> {
    v.get("choices")?
        .get(0)?
        .get("message")?
        .get("content")?
        .as_str()
        .map(sanitize_answer)
}

/// Lee y parsea el cuerpo del gateway por trozos con un tope de `cap` bytes.
/// El error indica si fue por timeout (true) o por otra causa (false).
async fn read_upstream(mut resp: reqwest::Response, cap: usize) -> Result<serde_json::Value, bool> {
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.is_timeout())? {
        if body.len() + chunk.len() > cap {
            return Err(false);
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| false)
}

async fn handle_ask(body: &[u8], ask: Option<&AskConfig>, state: &PostState) -> String {
    let Some(ask) = ask else {
        return json_error("404 Not Found", "Not available");
    };
    let prompt = match serde_json::from_slice::<AskRequest>(body) {
        Ok(r) => sanitize_prompt(&r.prompt),
        Err(_) => return json_error("400 Bad Request", "Invalid request"),
    };
    let n = prompt.chars().count();
    if n == 0 || n > MAX_PROMPT_CHARS {
        return json_error("400 Bad Request", "Invalid prompt length");
    }
    let Some(_guard) = BusyGuard::acquire(&state.ask_busy) else {
        return json_error("429 Too Many Requests", "Another question is in progress");
    };
    if !state.ask_limiter.allow(Instant::now()) {
        return json_error("429 Too Many Requests", "Rate limit exceeded");
    }

    let started = Instant::now();
    let timeout = Duration::from_secs(ask.timeout_sec.clamp(1, 300));
    // Sin redirecciones: la URL validada como loopback no debe poder salir de ahí
    let Ok(client) = reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        // El gateway es local: nunca por un proxy del entorno
        .no_proxy()
        .build()
    else {
        return json_error("502 Bad Gateway", "Upstream unavailable");
    };
    let payload = serde_json::json!({
        "model": ask.model,
        "messages": [
            { "role": "system", "content": ask.system_prompt },
            { "role": "user", "content": prompt },
        ],
        "stream": false,
        "user": "sentinux-kiosk",
    });
    let mut rb = client.post(&ask.url).json(&payload);
    if let Some(t) = ask.token.as_deref().filter(|t| !t.is_empty()) {
        rb = rb.bearer_auth(t);
    }

    let resp = match rb.send().await {
        Ok(r) => r,
        Err(e) if e.is_timeout() => return json_error("504 Gateway Timeout", "Upstream timeout"),
        Err(_) => return json_error("502 Bad Gateway", "Upstream unavailable"),
    };
    if !resp.status().is_success() {
        return json_error("502 Bad Gateway", "Upstream error");
    }
    let value: serde_json::Value = match read_upstream(resp, MAX_UPSTREAM_BYTES).await {
        Ok(v) => v,
        Err(true) => return json_error("504 Gateway Timeout", "Upstream timeout"),
        Err(false) => return json_error("502 Bad Gateway", "Upstream error"),
    };
    let Some(answer) = extract_answer(&value) else {
        return json_error("502 Bad Gateway", "Upstream error");
    };
    let out = serde_json::json!({
        "answer": answer,
        "elapsed_ms": started.elapsed().as_millis() as u64,
    })
    .to_string();
    http_response("200 OK", "application/json; charset=utf-8", &out)
}

/// ¿`bind_address` solo acepta conexiones de este equipo?
fn is_loopback_bind(bind: &str) -> bool {
    let b = bind.trim();
    if b.eq_ignore_ascii_case("localhost") {
        return true;
    }
    b.trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// Un agente expuesto a la red sin `api_token` no arranca, salvo que se pida
/// explícitamente con `agent.allow_insecure_no_token`.
fn check_bind_security(bind: &str, has_token: bool, allow_insecure: bool) -> Result<(), String> {
    if has_token || allow_insecure || is_loopback_bind(bind) {
        return Ok(());
    }
    Err(format!(
        "agent.bind_address={bind} no es loopback y no hay agent.api_token: el agente NO arranca.\n\
         Define agent.api_token en config.yaml, usa bind_address: 127.0.0.1, o (bajo tu riesgo)\n\
         agent.allow_insecure_no_token: true."
    ))
}

/// Lanza el planificador de addons del agente (solo activaciones del host y
/// `custom_addons`; nunca `addons.d/` ni vistas). Devuelve la caché que lee
/// `/api/status`. Sin addons queda vacía y el JSON no cambia.
fn spawn_agent_addons(
    cfg: &crate::config::AddonsConfig,
) -> Arc<RwLock<Vec<crate::models::AddonData>>> {
    let shared: Arc<RwLock<Vec<crate::models::AddonData>>> = Arc::default();
    if !cfg.enabled {
        return shared;
    }
    let collector = crate::collectors::AddonCollector::with_mode(
        cfg.clone(),
        crate::addons::discover::Mode::Agent,
    );
    let out = Arc::clone(&shared);
    tokio::spawn(async move {
        let mut iv = tokio::time::interval(crate::collectors::addon_collector::ADDON_TICK);
        iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            iv.tick().await;
            if let Some(snap) = collector.tick().await {
                for n in &snap.notices {
                    eprintln!("agente: addons: {n}");
                }
                *out.write().await = snap.data;
            }
        }
    });
    shared
}

pub async fn run_agent(config: AppConfig) -> Result<()> {
    let has_token_cfg = config
        .agent
        .api_token
        .as_deref()
        .is_some_and(|t| !t.is_empty());
    if let Err(msg) = check_bind_security(
        &config.agent.bind_address,
        has_token_cfg,
        config.agent.allow_insecure_no_token,
    ) {
        eprintln!("============================================================");
        eprintln!("Error de seguridad: {msg}");
        eprintln!("============================================================");
        anyhow::bail!("agente sin api_token expuesto a la red");
    }
    let bind_addr = format!("{}:{}", config.agent.bind_address, config.agent.port);
    let listener = match TcpListener::bind(&bind_addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("============================================================");
            eprintln!("Error iniciando el Agente en {}: {}", bind_addr, e);
            if e.kind() == std::io::ErrorKind::AddrInUse {
                eprintln!("El puerto {} ya está en uso en este servidor (por ejemplo por Cockpit u otro servicio).", config.agent.port);
                eprintln!("Puedes cambiar el puerto en config.yaml (sección 'agent: port:') o usar '--port 9095'.");
            }
            eprintln!("============================================================");
            return Err(e.into());
        }
    };

    let api_token: Arc<Option<String>> = Arc::new(config.agent.api_token.clone());
    let feed_file: Arc<Option<String>> = Arc::new(config.agent.feed_file.clone());

    let has_token = api_token.as_deref().is_some_and(|t| !t.is_empty());
    let write_token: Arc<Option<String>> = Arc::new(config.agent.write_token.clone());
    let has_write = write_token.as_deref().is_some_and(|t| !t.is_empty());
    let actions_file: Arc<Option<String>> = Arc::new(
        config
            .agent
            .actions_file
            .clone()
            .filter(|p| !p.is_empty() && has_write),
    );
    // agent.ask solo se habilita con token y con una URL loopback
    let ask_cfg: Arc<Option<AskConfig>> = Arc::new(
        config
            .agent
            .ask
            .clone()
            .filter(|a| {
                let ok = is_loopback_url(&a.url);
                if !ok {
                    eprintln!("AVISO: agent.ask.url no es loopback (127.0.0.1, ::1, localhost); /api/ask deshabilitado");
                }
                ok
            })
            .filter(|_| has_write),
    );
    if !has_write && (config.agent.actions_file.is_some() || config.agent.ask.is_some()) {
        eprintln!("AVISO: sin agent.write_token; /api/action y /api/ask quedan deshabilitados");
    }
    if has_write && has_token && write_token == api_token {
        eprintln!("AVISO: agent.write_token igual a agent.api_token; usá tokens distintos");
    }
    let post_state = Arc::new(PostState {
        dedup: Dedup::new(),
        action_limiter: RateLimiter::new(ACTION_RATE_PER_MIN),
        ask_limiter: RateLimiter::new(ASK_RATE_PER_MIN),
        ask_busy: AtomicBool::new(false),
    });

    println!("============================================================");
    println!("Sentinux Metrics Agent (Modo Demonio / Daemon)");
    println!("Escuchando en: http://{}", bind_addr);
    println!("Endpoints disponibles:");
    println!("   - GET /api/status  (JSON de CPU, RAM, Discos, Procesos, Docker)");
    println!(
        "   - GET /api/version (protocolo {}, versión {})",
        PROTOCOL_VERSION,
        agent_version()
    );
    if feed_file.is_some() {
        println!("   - GET /api/feed   (feed del asistente)");
    }
    if actions_file.is_some() {
        println!("   - POST /api/action (ack/done de notificaciones y tareas)");
    }
    if ask_cfg.is_some() {
        println!("   - POST /api/ask    (preguntas al asistente, proxy loopback)");
    }
    println!("   - GET /health      (Comprobación rápida de estado, sin token)");
    if has_write {
        println!("Escrituras (POST): write_token requerido");
    }
    if api_token.as_deref().is_some_and(|t| !t.is_empty()) {
        println!("Autenticación: token bearer requerido");
    } else {
        println!("AVISO: sin api_token; cualquiera que llegue al puerto puede leer las métricas");
    }
    println!("============================================================");

    let system_collector = Arc::new(RwLock::new(SystemCollector::new(
        config.system.clone(),
        config.docker.clone(),
    )));
    let disk_collector = Arc::new(DiskCollector::new(config.storage.clone()));

    // Addons `kind: data` del host: en segundo plano, cada uno a su intervalo
    let addons_state = spawn_agent_addons(&config.addons);

    // Cache para evitar re-lecturas excesivas de /proc
    let cache: Arc<RwLock<Option<CachedMetrics>>> = Arc::new(RwLock::new(None));

    // Tope de conexiones simultáneas: se acepta y luego se intenta tomar permiso;
    // sin permiso se responde 503 al instante (no se deja la cola al sistema)
    let permits = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let reject_slots = Arc::new(Semaphore::new(MAX_REJECT_TASKS));
    let ip_conns = Arc::new(IpConns::new(MAX_CONN_PER_IP));
    let post_ip_limiter = Arc::new(IpRateLimiter::new(POST_RATE_PER_IP_PER_MIN));
    let auth_fail_limiter = Arc::new(AuthFailLimiter::new());
    let log_limiter = Arc::new(LogLimiter::new());
    let refresh_gate = Arc::new(tokio::sync::Mutex::new(()));
    let ask_deadline = ask_cfg
        .as_ref()
        .as_ref()
        .map(|a| Duration::from_secs(a.timeout_sec.clamp(1, 300)) + ASK_DEADLINE_EXTRA);

    loop {
        let (mut socket, peer_addr) = match listener.accept().await {
            Ok(conn) => conn,
            Err(e) => {
                eprintln!("Error aceptando conexión: {e}");
                // Evita un bucle caliente si falla de forma persistente (p. ej. sin descriptores)
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let ip = peer_addr.ip().to_canonical();
        let permit = Arc::clone(&permits).try_acquire_owned().ok();
        let ip_guard = permit.as_ref().and_then(|_| ip_conns.acquire(ip));
        let (Some(permit), Some(ip_guard)) = (permit, ip_guard) else {
            log_limiter.log(503, ip);
            if let Ok(slot) = Arc::clone(&reject_slots).try_acquire_owned() {
                tokio::spawn(reject_busy(socket, slot));
            }
            continue;
        };
        let post_ip_limiter = Arc::clone(&post_ip_limiter);
        let auth_fail_limiter = Arc::clone(&auth_fail_limiter);
        let log_limiter = Arc::clone(&log_limiter);
        let refresh_gate = Arc::clone(&refresh_gate);

        let sys_col = Arc::clone(&system_collector);
        let dsk_col = Arc::clone(&disk_collector);
        let cache_ref = Arc::clone(&cache);
        let addons_ref = Arc::clone(&addons_state);
        let api_token = Arc::clone(&api_token);
        let write_token = Arc::clone(&write_token);
        let feed_file = Arc::clone(&feed_file);
        let actions_file = Arc::clone(&actions_file);
        let ask_cfg = Arc::clone(&ask_cfg);
        let post_state = Arc::clone(&post_state);

        tokio::spawn(async move {
            // El permiso se libera al terminar la conexión (o al cancelarse la tarea)
            let _permit = permit;
            let _ip_guard = ip_guard;
            let started = Instant::now();
            // Leer hasta el fin de las cabeceras (o el límite), con timeout
            let mut buf = Vec::with_capacity(1024);
            let mut chunk = [0u8; 1024];
            let read_headers = async {
                loop {
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if buf.windows(4).any(|w| w == b"\r\n\r\n")
                                || buf.len() >= MAX_REQUEST_BYTES
                            {
                                break;
                            }
                        }
                    }
                }
            };
            if tokio::time::timeout(HEADER_TIMEOUT, read_headers)
                .await
                .is_err()
                || buf.is_empty()
            {
                return;
            }

            // Solo la cabecera se usa para rutear; el cuerpo (si hay) queda aparte
            let header_end = find_header_end(&buf);
            let req_str =
                String::from_utf8_lossy(&buf[..header_end.unwrap_or(buf.len())]).into_owned();
            let matched = route(&req_str, api_token.as_deref(), write_token.as_deref());
            // Plazo total de la conexión: 15 s, o el timeout del gateway + 10 s para /api/ask
            let deadline = match (matched == Route::Ask, ask_deadline) {
                (true, Some(d)) => d,
                _ => CONN_DEADLINE,
            };
            let remaining = deadline.saturating_sub(started.elapsed());
            // Las POST también se limitan por IP de origen (frena adivinar tokens)
            let now = Instant::now();
            // /health y /ping no cuentan ni se bloquean
            let ip_limited = if matched == Route::Health {
                false
            } else {
                auth_fail_limiter.is_blocked(ip, now)
                    || (req_str.starts_with("POST ") && !post_ip_limiter.allow(ip, now))
            };
            if matches!(matched, Route::Unauthorized | Route::Forbidden) && !ip_limited {
                auth_fail_limiter.record_failure(ip, now);
            }
            let respond = async {
                if ip_limited {
                    return Some(json_error("429 Too Many Requests", "Rate limit exceeded"));
                }
                Some(match matched {
                    Route::Forbidden => json_error("403 Forbidden", "Forbidden"),
                    Route::Action | Route::Ask => {
                        let max = if matched == Route::Action {
                            MAX_ACTION_BODY
                        } else {
                            MAX_ASK_BODY
                        };
                        // Validar Content-Length ANTES de leer el cuerpo
                        let len = match (header_end, content_length(&req_str, max)) {
                            (None, _) => return Some(json_error("400 Bad Request", "Bad request")),
                            (_, Err(e)) => return Some(body_error_response(&e)),
                            (Some(_), Ok(len)) => len,
                        };
                        let start = header_end.unwrap_or(0);
                        let read_body = async {
                            let mut chunk = [0u8; 1024];
                            while buf.len() < start + len {
                                match socket.read(&mut chunk).await {
                                    Ok(0) | Err(_) => return false,
                                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                                }
                            }
                            true
                        };
                        let complete = tokio::time::timeout(READ_TIMEOUT, read_body)
                            .await
                            .unwrap_or(false);
                        if !complete {
                            return None;
                        }
                        let body = &buf[start..start + len];
                        if matched == Route::Action {
                            handle_action(body, actions_file.as_deref(), &post_state).await
                        } else {
                            handle_ask(body, ask_cfg.as_ref().as_ref(), &post_state).await
                        }
                    }
                    Route::Health => http_response("200 OK", "text/plain; charset=utf-8", "OK"),
                    Route::Unauthorized => http_response(
                        "401 Unauthorized",
                        "text/plain; charset=utf-8",
                        "Unauthorized",
                    ),
                    Route::NotFound => {
                        http_response("404 Not Found", "text/plain; charset=utf-8", "Not Found")
                    }
                    Route::Feed => match read_feed(feed_file.as_deref()).await {
                        Some(json) => {
                            http_response("200 OK", "application/json; charset=utf-8", &json)
                        }
                        None => http_response(
                            "404 Not Found",
                            "text/plain; charset=utf-8",
                            "Feed not available",
                        ),
                    },
                    Route::Version => http_response(
                        "200 OK",
                        "application/json; charset=utf-8",
                        &serde_json::to_string(&VersionInfo::current())
                            .unwrap_or_else(|_| "{}".to_string()),
                    ),
                    Route::Status => {
                        let json_payload =
                            status_json(&cache_ref, &refresh_gate, &sys_col, &dsk_col, &addons_ref)
                                .await;
                        http_response("200 OK", "application/json; charset=utf-8", &json_payload)
                    }
                })
            };
            let resp = match tokio::time::timeout(remaining, respond).await {
                Ok(Some(resp)) => resp,
                Ok(None) => return,
                Err(_) => json_error("504 Gateway Timeout", "Timeout"),
            };

            log_limiter.log(status_code(&resp), ip);

            // Un cliente que no lee no debe retener la conexión
            let _ = tokio::time::timeout(WRITE_TIMEOUT, async {
                socket.write_all(resp.as_bytes()).await?;
                socket.flush().await
            })
            .await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(path: &str, auth: Option<&str>) -> String {
        let mut r = format!("GET {path} HTTP/1.1\r\nHost: 10.0.0.4:9095\r\n");
        if let Some(a) = auth {
            r.push_str(&format!("Authorization: {a}\r\n"));
        }
        r.push_str("\r\n");
        r
    }

    /// Ruta GET: no importa el token de escritura
    fn route_ro(request: &str, api_token: Option<&str>) -> Route {
        route(request, api_token, None)
    }

    #[test]
    fn without_token_everything_is_open() {
        assert_eq!(route(&req("/api/status", None), None, None), Route::Status);
        assert_eq!(route(&req("/api/feed", None), None, None), Route::Feed);
        assert_eq!(
            route(&req("/api/status", None), Some(""), None),
            Route::Status
        );
    }

    #[test]
    fn token_required_returns_401_when_missing_or_wrong() {
        let t = Some("s3cret-token");
        assert_eq!(
            route(&req("/api/status", None), t, None),
            Route::Unauthorized
        );
        assert_eq!(
            route_ro(&req("/api/status", Some("Bearer nope")), t),
            Route::Unauthorized
        );
        assert_eq!(
            route_ro(&req("/api/feed", Some("Basic s3cret-token")), t),
            Route::Unauthorized
        );
        assert_eq!(
            route_ro(&req("/api/status", Some("Bearer s3cret-tokenX")), t),
            Route::Unauthorized
        );
    }

    #[test]
    fn token_required_returns_200_routes_when_valid() {
        let t = Some("s3cret-token");
        assert_eq!(
            route_ro(&req("/api/status", Some("Bearer s3cret-token")), t),
            Route::Status
        );
        // El nombre de la cabecera y el esquema no distinguen mayúsculas
        let r = "GET /api/feed?x=1 HTTP/1.1\r\nauthorization: bearer s3cret-token\r\n\r\n";
        assert_eq!(route(r, t, None), Route::Feed);
    }

    #[test]
    fn version_route_uses_read_auth_and_responses_carry_protocol_header() {
        assert_eq!(
            route(&req("/api/version", None), None, None),
            Route::Version
        );
        let t = Some("tok");
        assert_eq!(
            route(&req("/api/version", None), t, None),
            Route::Unauthorized
        );
        assert_eq!(
            route(&req("/api/version", Some("Bearer tok")), t, None),
            Route::Version
        );
        let r = http_response("200 OK", "text/plain", "x");
        assert!(r.contains(&format!("X-Sentinux-Protocol: {PROTOCOL_VERSION}\r\n")));
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn per_ip_connection_cap_and_release() {
        let c = Arc::new(IpConns::new(2));
        let a = c.acquire(ip("10.0.0.1")).unwrap();
        let _b = c.acquire(ip("10.0.0.1")).unwrap();
        assert!(c.acquire(ip("10.0.0.1")).is_none());
        // Otra IP no se ve afectada
        assert!(c.acquire(ip("10.0.0.2")).is_some());
        drop(a);
        assert!(c.acquire(ip("10.0.0.1")).is_some());
    }

    #[test]
    fn per_ip_post_rate_limit() {
        let rl = IpRateLimiter::new(2);
        let t0 = Instant::now();
        assert!(rl.allow(ip("10.0.0.1"), t0));
        assert!(rl.allow(ip("10.0.0.1"), t0));
        assert!(!rl.allow(ip("10.0.0.1"), t0));
        assert!(rl.allow(ip("10.0.0.2"), t0));
        assert!(rl.allow(ip("10.0.0.1"), t0 + Duration::from_secs(61)));
    }

    #[test]
    fn log_limiter_caps_lines_and_reports_suppressed() {
        let l = LogLimiter::new();
        let t0 = Instant::now();
        for _ in 0..LOG_MAX_PER_WINDOW {
            assert!(l.decide(t0).0);
        }
        assert!(!l.decide(t0).0);
        assert!(!l.decide(t0).0);
        // Nueva ventana: vuelve a emitir y avisa de las 2 omitidas
        assert_eq!(l.decide(t0 + LOG_WINDOW), (true, 2));
    }

    #[test]
    fn status_code_is_parsed_from_response() {
        assert_eq!(
            status_code(&json_error("503 Service Unavailable", "x")),
            503
        );
        assert_eq!(
            status_code(&http_response("401 Unauthorized", "t", "")),
            401
        );
        assert_eq!(status_code(""), 0);
    }

    #[test]
    fn insecure_bind_without_token_is_refused() {
        // Expuesto sin token: error
        assert!(check_bind_security("0.0.0.0", false, false).is_err());
        assert!(check_bind_security("10.0.0.4", false, false).is_err());
        assert!(check_bind_security("::", false, false).is_err());
        // Con token, loopback u opción explícita: arranca
        assert!(check_bind_security("0.0.0.0", true, false).is_ok());
        assert!(check_bind_security("127.0.0.1", false, false).is_ok());
        assert!(check_bind_security("::1", false, false).is_ok());
        assert!(check_bind_security("[::1]", false, false).is_ok());
        assert!(check_bind_security("localhost", false, false).is_ok());
        assert!(check_bind_security("0.0.0.0", false, true).is_ok());
    }

    #[test]
    fn health_is_always_open_and_unknown_is_404() {
        let t = Some("s3cret-token");
        assert_eq!(route(&req("/health", None), t, None), Route::Health);
        assert_eq!(route(&req("/ping", None), t, None), Route::Health);
        assert_eq!(route(&req("/etc/passwd", None), t, None), Route::NotFound);
        assert_eq!(
            route("POST /api/status HTTP/1.1\r\n\r\n", None, None),
            Route::NotFound
        );
    }

    fn post(path: &str, auth: Option<&str>) -> String {
        let mut r = format!("POST {path} HTTP/1.1\r\nHost: x\r\n");
        if let Some(a) = auth {
            r.push_str(&format!("Authorization: {a}\r\n"));
        }
        r.push_str("\r\n");
        r
    }

    #[test]
    fn post_routes_require_a_configured_write_token() {
        // Sin write_token configurado: 403 (no se escribe sin token), aunque haya api_token
        assert_eq!(
            route(&post("/api/action", None), None, None),
            Route::Forbidden
        );
        assert_eq!(
            route(&post("/api/ask", None), None, Some("")),
            Route::Forbidden
        );
        assert_eq!(
            route(
                &post("/api/action", Some("Bearer lectura")),
                Some("lectura"),
                None
            ),
            Route::Forbidden
        );
        let (r, w) = (Some("lectura"), Some("escritura"));
        assert_eq!(route(&post("/api/action", None), r, w), Route::Unauthorized);
        assert_eq!(
            route(&post("/api/ask", Some("Bearer mal")), r, w),
            Route::Unauthorized
        );
        assert_eq!(
            route(&post("/api/action", Some("Bearer escritura")), r, w),
            Route::Action
        );
        assert_eq!(
            route(&post("/api/ask", Some("Bearer escritura")), r, w),
            Route::Ask
        );
        // También sin api_token de lectura
        assert_eq!(
            route(&post("/api/ask", Some("Bearer escritura")), None, w),
            Route::Ask
        );
        // GET sobre rutas POST y POST sobre rutas GET no existen
        assert_eq!(
            route(&req("/api/action", None), None, None),
            Route::NotFound
        );
        assert_eq!(
            route(&post("/api/feed", Some("Bearer escritura")), r, w),
            Route::NotFound
        );
    }

    #[test]
    fn read_token_cannot_authorize_posts_and_write_token_cannot_read() {
        let (r, w) = (Some("lectura"), Some("escritura"));
        for path in ["/api/action", "/api/ask"] {
            assert_eq!(
                route(&post(path, Some("Bearer lectura")), r, w),
                Route::Unauthorized,
                "{path}"
            );
        }
        // El token de escritura tampoco sirve para leer
        assert_eq!(
            route(&req("/api/status", Some("Bearer escritura")), r, w),
            Route::Unauthorized
        );
        assert_eq!(
            route(&req("/api/feed", Some("Bearer lectura")), r, w),
            Route::Feed
        );
    }

    #[test]
    fn duplicate_authorization_headers_are_rejected() {
        let (r, w) = (Some("lectura"), Some("escritura"));
        let dup = |m: &str, path: &str, a: &str, b: &str| {
            format!("{m} {path} HTTP/1.1\r\nAuthorization: {a}\r\nauthorization: {b}\r\n\r\n")
        };
        // Aun si ambas (o una de las dos) son válidas
        assert_eq!(
            route(
                &dup("GET", "/api/status", "Bearer lectura", "Bearer lectura"),
                r,
                w
            ),
            Route::Unauthorized
        );
        assert_eq!(
            route(
                &dup("POST", "/api/action", "Bearer x", "Bearer escritura"),
                r,
                w
            ),
            Route::Unauthorized
        );
        assert_eq!(
            route(
                &dup("POST", "/api/ask", "Bearer escritura", "Bearer escritura"),
                r,
                w
            ),
            Route::Unauthorized
        );
    }

    #[test]
    fn dedup_drops_repeated_actions_within_window() {
        let d = Dedup::new();
        let t0 = Instant::now();
        assert!(!d.is_duplicate("ack|notification|n-3f2a9c1b7d0e", t0));
        assert!(d.is_duplicate(
            "ack|notification|n-3f2a9c1b7d0e",
            t0 + Duration::from_secs(60)
        ));
        // Otra acción u otro id no es duplicado
        assert!(!d.is_duplicate("done|task|t-9a8b7c6d5e4f", t0));
        // Pasada la ventana vuelve a aceptarse
        assert!(!d.is_duplicate(
            "ack|notification|n-3f2a9c1b7d0e",
            t0 + DEDUP_WINDOW + Duration::from_secs(1)
        ));
        // Si la escritura falló se olvida y puede reintentarse
        d.forget("done|task|t-9a8b7c6d5e4f");
        assert!(!d.is_duplicate("done|task|t-9a8b7c6d5e4f", t0));
    }

    #[tokio::test]
    async fn handle_action_returns_202_for_duplicates_without_writing_twice() {
        let dir = std::env::temp_dir().join(format!("sentinux-dedup-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("actions.jsonl");
        let p = path.to_str().unwrap();
        let _ = std::fs::remove_file(p);
        let state = PostState {
            dedup: Dedup::new(),
            action_limiter: RateLimiter::new(30),
            ask_limiter: RateLimiter::new(6),
            ask_busy: AtomicBool::new(false),
        };
        let body = br#"{"action":"ack","kind":"notification","id":"n-3f2a9c1b7d0e"}"#;
        let r1 = handle_action(body, Some(p), &state).await;
        let r2 = handle_action(body, Some(p), &state).await;
        assert!(r1.starts_with("HTTP/1.1 202"));
        assert!(r2.starts_with("HTTP/1.1 202"));
        assert_eq!(std::fs::read_to_string(p).unwrap().lines().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_files_are_refused() {
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!("sentinux-symlink-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let real = dir.join("real.json");
        std::fs::write(&real, "{\"version\":2}").unwrap();
        let link = dir.join("link.json");
        let _ = std::fs::remove_file(&link);
        symlink(&real, &link).unwrap();
        // El feed por symlink no se sirve; el real sí
        assert!(read_feed_blocking(link.to_str().unwrap()).is_none());
        assert!(read_feed_blocking(real.to_str().unwrap()).is_some());
        // Las acciones por symlink fallan y no tocan el destino
        assert!(append_action_line(link.to_str().unwrap(), "{\"a\":1}\n").is_err());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "{\"version\":2}");
        // Un directorio no es un archivo regular
        assert!(append_action_line(dir.to_str().unwrap(), "x\n").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_feed_is_refused() {
        let dir = std::env::temp_dir().join(format!("sentinux-feedcap-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("feed.json");
        let big = format!("\"{}\"", "x".repeat(MAX_FEED_BYTES as usize));
        std::fs::write(&f, big).unwrap();
        assert!(read_feed_blocking(f.to_str().unwrap()).is_none());
        std::fs::write(&f, "{\"version\":2}").unwrap();
        assert!(read_feed_blocking(f.to_str().unwrap()).is_some());
        assert!(read_feed_blocking(dir.to_str().unwrap()).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn content_length_limits() {
        let h = |v: &str| format!("POST /api/action HTTP/1.1\r\nContent-Length: {v}\r\n\r\n");
        assert_eq!(content_length(&h("10"), 1024), Ok(10));
        assert_eq!(content_length(&h("1024"), 1024), Ok(1024));
        assert_eq!(content_length(&h("1025"), 1024), Err(BodyError::TooLarge));
        assert_eq!(
            content_length(&h("99999999999999999999999"), 1024),
            Err(BodyError::TooLarge)
        );
        assert_eq!(content_length(&h("-1"), 1024), Err(BodyError::Invalid));
        assert_eq!(content_length(&h("abc"), 1024), Err(BodyError::Invalid));
        assert_eq!(
            content_length("POST /api/action HTTP/1.1\r\n\r\n", 1024),
            Err(BodyError::Missing)
        );
        assert_eq!(
            content_length(
                "POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
                1024
            ),
            Err(BodyError::Missing)
        );
        assert_eq!(
            content_length(
                "POST /x HTTP/1.1\r\nContent-Length: 1\r\ncontent-length: 2\r\n\r\n",
                1024
            ),
            Err(BodyError::Invalid)
        );
    }

    #[test]
    fn header_end_is_found() {
        assert_eq!(find_header_end(b"POST / HTTP/1.1\r\n\r\nbody"), Some(19));
        assert_eq!(find_header_end(b"POST / HTTP/1.1\r\n"), None);
    }

    #[test]
    fn action_validation() {
        let ok = |s: &str| parse_action(s.as_bytes()).is_some();
        assert!(ok(
            r#"{"action":"ack","kind":"notification","id":"n-3f2a9c1b7d0e"}"#
        ));
        assert!(ok(
            r#"{"action":"done","kind":"task","id":"t-9a8b7c6d5e4f"}"#
        ));
        // Combinaciones inválidas
        assert!(!ok(
            r#"{"action":"done","kind":"notification","id":"n-3f2a9c1b7d0e"}"#
        ));
        assert!(!ok(
            r#"{"action":"ack","kind":"task","id":"t-9a8b7c6d5e4f"}"#
        ));
        assert!(!ok(
            r#"{"action":"delete","kind":"task","id":"t-9a8b7c6d5e4f"}"#
        ));
        // Prefijo del id que no coincide con el kind
        assert!(!ok(
            r#"{"action":"done","kind":"task","id":"n-9a8b7c6d5e4f"}"#
        ));
        // Campos desconocidos o faltantes
        assert!(!ok(
            r#"{"action":"done","kind":"task","id":"t-9a8b7c6d5e4f","x":1}"#
        ));
        assert!(!ok(r#"{"action":"done","kind":"task"}"#));
        assert!(!ok("no es json"));
    }

    #[test]
    fn id_validation() {
        assert!(valid_id("n-3f2a9c1b7d0e"));
        assert!(!valid_id("n-3f2a9c1b7d0"));
        assert!(!valid_id("n-3f2a9c1b7d0ee"));
        assert!(!valid_id("N-3f2a9c1b7d0e"));
        assert!(!valid_id("n_3f2a9c1b7d0e"));
        assert!(!valid_id("n-3F2A9C1B7D0E"));
        assert!(!valid_id("n-3f2a9c1b7d0g"));
        assert!(!valid_id("1-3f2a9c1b7d0e"));
        assert!(!valid_id(""));
        // Multibyte: no debe entrar en pánico ni validar
        assert!(!valid_id("n-3f2a9c1b7dñ"));
    }

    #[test]
    fn loopback_url_check() {
        assert!(is_loopback_url(
            "http://127.0.0.1:18789/v1/chat/completions"
        ));
        assert!(is_loopback_url("http://localhost:18789/x"));
        assert!(is_loopback_url("http://[::1]:18789/x"));
        assert!(is_loopback_url("http://127.0.0.1"));
        assert!(!is_loopback_url("http://10.0.0.4:18789/x"));
        assert!(!is_loopback_url("http://example.com/x"));
        assert!(!is_loopback_url("http://127.0.0.1@evil.com/x"));
        assert!(!is_loopback_url("http://localhost.evil.com/x"));
        assert!(!is_loopback_url("http://0.0.0.0:80/x"));
        assert!(!is_loopback_url("ftp://127.0.0.1/x"));
        assert!(!is_loopback_url("127.0.0.1:80"));
        assert!(!is_loopback_url("http://"));
    }

    #[test]
    fn rate_limiter_blocks_and_recovers() {
        let rl = RateLimiter::new(3);
        let t0 = Instant::now();
        assert!(rl.allow(t0));
        assert!(rl.allow(t0));
        assert!(rl.allow(t0));
        assert!(!rl.allow(t0));
        assert!(!rl.allow(t0 + Duration::from_secs(59)));
        assert!(rl.allow(t0 + Duration::from_secs(61)));
    }

    #[test]
    fn ask_concurrency_is_one() {
        let flag = AtomicBool::new(false);
        let g = BusyGuard::acquire(&flag);
        assert!(g.is_some());
        assert!(BusyGuard::acquire(&flag).is_none());
        drop(g);
        assert!(BusyGuard::acquire(&flag).is_some());
    }

    #[test]
    fn sanitizers_strip_control_chars() {
        assert_eq!(
            sanitize_prompt("  hola\x1b[31m\nmundo\t! "),
            "hola[31m mundo !"
        );
        assert_eq!(sanitize_prompt("\x00\x07"), "");
        assert_eq!(sanitize_answer("a\x1bb\nc\x00"), "ab\nc");
        // Invisibles y bidireccionales también se descartan
        assert_eq!(
            sanitize_answer("a\u{200B}b\u{202E}c\u{2066}d\u{FEFF}e\u{E0041}f\u{2028}g"),
            "abcdefg"
        );
        assert_eq!(sanitize_prompt("x\u{202E}y\u{200D}z"), "xyz");
        let long = "é".repeat(MAX_ANSWER_BYTES);
        assert!(sanitize_answer(&long).len() <= MAX_ANSWER_BYTES);
    }

    #[test]
    fn extract_answer_reads_openai_shape() {
        let v = serde_json::json!({"choices":[{"message":{"content":"hola\x07"}}]});
        assert_eq!(extract_answer(&v).as_deref(), Some("hola"));
        assert_eq!(extract_answer(&serde_json::json!({})), None);
    }

    #[test]
    fn append_action_line_creates_and_appends() {
        let dir = std::env::temp_dir().join(format!("sentinux-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("actions.jsonl");
        let p = path.to_str().unwrap();
        let _ = std::fs::remove_file(p);
        assert!(append_action_line(p, "{\"a\":1}\n").unwrap());
        assert!(append_action_line(p, "{\"a\":2}\n").unwrap());
        assert_eq!(
            std::fs::read_to_string(p).unwrap(),
            "{\"a\":1}\n{\"a\":2}\n"
        );
        // Archivo demasiado grande: no escribe
        std::fs::write(p, vec![b'x'; MAX_ACTIONS_FILE_BYTES as usize + 1]).unwrap();
        assert!(!append_action_line(p, "{\"a\":3}\n").unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn constant_time_eq_matches_only_equal_inputs() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(!constant_time_eq(b"", b"a"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn auth_fail_limiter_blocks_after_threshold_and_recovers() {
        let l = AuthFailLimiter::new();
        let t0 = Instant::now();
        let a = ip("10.0.0.1");
        for _ in 0..AUTH_FAIL_MAX - 1 {
            l.record_failure(a, t0);
        }
        assert!(!l.is_blocked(a, t0));
        l.record_failure(a, t0);
        assert!(l.is_blocked(a, t0 + Duration::from_secs(10)));
        assert!(!l.is_blocked(ip("10.0.0.2"), t0));
        assert!(!l.is_blocked(a, t0 + AUTH_BLOCK + Duration::from_secs(1)));
    }

    #[test]
    fn auth_fail_limiter_window_expires_and_table_is_bounded() {
        let l = AuthFailLimiter::new();
        let t0 = Instant::now();
        let a = ip("10.0.0.1");
        for _ in 0..AUTH_FAIL_MAX - 1 {
            l.record_failure(a, t0);
        }
        let t1 = t0 + AUTH_FAIL_WINDOW + Duration::from_secs(1);
        l.record_failure(a, t1);
        assert!(!l.is_blocked(a, t1));
        for i in 0..(MAX_TRACKED_IPS as u32 + 500) {
            let addr = IpAddr::from(std::net::Ipv4Addr::from(0x0a00_0000 + i));
            l.record_failure(addr, t0);
        }
        assert!(l.state.lock().unwrap().len() <= MAX_TRACKED_IPS);
    }

    #[test]
    fn constant_time_eq_handles_lengths_and_prefixes() {
        assert!(!constant_time_eq(b"abc", b"abc\0"));
        assert!(!constant_time_eq(b"abc\0", b"abc"));
        assert!(!constant_time_eq(b"a", b""));
        assert!(!constant_time_eq(b"abcabcabc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abcabcabc"));
        assert!(constant_time_eq(&[7u8; 300], &[7u8; 300]));
        assert!(!constant_time_eq(&[7u8; 300], &[7u8; 299]));
    }
}
