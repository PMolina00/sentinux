# Informe UI/UX de Sentinux

[English](ui-ux.md) | **Español**

Nota de desarrollo dirigida a quien contribuya a la interfaz. Es un informe de análisis y propuesta: las secciones 0 a 11 recogen el análisis de la interfaz tal como estaba justo después del rediseño DENNŌ (entonces `src/ui/**` tenía unas 12.000 líneas, frente a unas 2.500 antes del rediseño) y un plan de pasos pequeños; la sección 12 indica el estado de implementación de esos pasos. Los números de línea y de archivo de las secciones de análisis pueden no coincidir con el código actual. Lo marcado como **[no verificado]** o **pendiente** es una suposición o un pendiente del proyecto. Para los temas, ver `docs/dev/ui-temas-propuesta.es.md`. Los ejemplos usan una flota de hosts de ejemplo (`nodo1` a `nodo4`); `nodo2` es un kiosk con pantalla VGA.

## 0. Resumen ejecutivo: las 10 mejoras más valiosas

| # | Mejora | Prioridad | Esfuerzo |
|---|---|---|---|
| 1 | **Aprovechar el espacio en pantallas grandes** (170x48, 227x54): hoy la tarjeta SISTEMA y ALMACENAMIENTO dejan 20 y 10 filas vacías; los medidores se cortan en 24 segmentos. Escalar medidores al ancho, añadir historial de CPU/RAM con área braille y núcleos por barra | Alta | M |
| 2 | **Editor de Config con estado**: marca de "cambios sin guardar" (`*`), contador, confirmación al descartar, error de validación por campo, etiqueta de qué campos requieren reinicio, estado APLICADO / RECARGANDO | Alta | M |
| 3 | **Frescura visible**: edad del dato y estado "obsoleto/desconectado" en cada tarjeta (clima, agenda, discos, red, nodos) con estilo `stale`, no solo en nodos | Alta | M (requiere timestamps de núcleo) |
| 4 | **Franja crítica sin burn-in ni coste de 3 filas**: en 80x24 ocupa 12,5% de la pantalla y las rayas `╱╱╱` son estáticas, también en standby | Alta | S |
| 5 | **Vista "pared" (far view)**: números grandes (CPU, RAM, peor disco) y un mosaico de nodos con la lámpara de estado como protagonista; legible a 3 m | Alta | M |
| 6 | **Daltonismo y standby legible**: tema `claro` (azul/amarillo/naranja) + glifos distintos por nivel + atenuado de standby con contraste mínimo (hoy `ink_dim` cae a 2,2:1) | Media | S |
| 7 | **Modo noche** (paleta ámbar y petición de brillo) con horario | Media | M |
| 8 | **Temas como datos** (YAML de usuario, caché de resolución, un solo `resolve`) | Media | M-L |
| 9 | **Integración de addons de vista**: pestaña con marca, indicador en el pie, pantalla de transición "cediendo el terminal", recuperación si el addon falla | Media | M |
| 10 | **Descubribilidad**: el pie omite `C CONFIG` a 80x24; añadir segmento de estado a la derecha; ayuda por vista; atajo de hard reload visible | Media | S |

Otros hallazgos menores en las secciones siguientes (swap recolectado y no mostrado, RX/TX duplicado entre NET y TLM, `NÚCLEOS 0` y `CARGA 0.00` si el dato falta, emoji `💾` que desalinea el borde).

## 1. Inventario de la UI

### 1.1 Estructura (`src/ui`)

| Archivo | Líneas | Qué dibuja | Fuente del dato |
|---|---|---|---|
| `mod.rs` | 238 | `render()`: resuelve tema/iconos/i18n por frame (`:128`, `:152`, `:154`), pinta fondo, banner crítico, despacha por `ViewMode`, scanlines | `App.config`, `App.view_mode` |
| `theme.rs` | 801 | tokens, temas, modos de color | config `theme`, `ui.color_mode`, entorno |
| `widgets/hud.rs` | 1465 | `HudFrame`, `SegmentMeter`, `StatusLamp`, `Readout`, `HazardBanner`, `Scanner`, `TitleCard`, `kbd`, `truncate_cells`, `cell_width`, `pad_num` | - |
| `widgets/big_clock.rs` | 151 | dígitos de bloque del reloj | hora local |
| `widgets/icons.rs` | 133 | iconos unicode / ascii / nerd | `ui.icon_style`, `use_nerd_fonts` |
| `views/dashboard_view.rs` | 467 | Local: cabecera, alertas, 1/2/3 columnas (`is_compact`, `WIDE_MIN_WIDTH=180`) | `App.system/disks/network/...` |
| `views/remote_node_view.rs` | 406 | pestaña de un nodo remoto (sistema, discos, contenedores) | `App.remote_nodes[i]` |
| `views/nodes_view.rs` | 478 | rejilla de todos los nodos con barras CPU/RAM/DSK y edad (`STALE_SECS=30`) | `App.remote_nodes` |
| `views/assistant_view.rs` | 1082 | resumen del día, salud, notificaciones, agenda, tareas, selección | `App.assistant.feed` (JSON del feed) |
| `views/standby_view.rs` | 1227 | reloj grande, páginas rotativas (nodos, asistente, próximo evento), desplazamiento anti burn-in | `App` + `burnin_offset_*` |
| `views/config_view.rs` | 564 | editor de 12 opciones + 2 botones | `App.config_draft` |
| `components/header.rs` | 429 | marca, host, uptime, pestañas `01 LOCAL │ …`, fecha, brillo, reloj | `App.tabs()`, `brightness` |
| `components/footer.rs` | 189 | teclas contextuales con prioridad, o aviso (toast) | `i18n.footer_keys()` |
| `components/help_overlay.rs` | 148 | ayuda `?` | `i18n.help_rows()` |
| `components/critical_banner.rs` | 251 | franja `WARNING` sobre cualquier vista | `app.assist` críticas pendientes |
| `components/alerts_banner.rs` | 173 | alertas del `AlertManager` (3 filas) | `alert_manager.active_alerts` |
| `components/ask_modal.rs` | 532 | modal "Preguntar a OpenClaw", historial 6 turnos, `Scanner` | `assist.ask` |
| `components/system_card.rs` | 515 | CPU, carga, temp, núcleos (4), RAM, Docker, top procesos | `SystemMetrics` |
| `components/storage_card.rs` | 195 | 2 filas por disco: datos + medidor | `Vec<DiskMetrics>` |
| `components/network_card.rs` | 161 | RX/TX, lámpara de enlace, ping, 2 sparklines | `NetworkMetrics` |
| `components/trends_card.rs` | 158 | 4 sparklines (CPU, RAM, RX, TX) | `cpu_history`, `ram_history`, `rx/tx_history` |
| `components/remote_nodes_card.rs` | 228 | mini-tarjeta: 2 filas por nodo | `RemoteNodeMetrics` |
| `components/addons_card.rs` | 241 | resultados de addons de datos (tope de 3) | `addons_data` |
| `components/weather_card.rs` | 183 | tiempo actual | `WeatherData` |
| `components/calendar_card.rs` | 184 | próximos eventos | `CalendarData` (`events.yaml`) |

Distribución de pestañas: `Local`, `Remote(i)` por nodo, `Nodes`, `Assistant` (`app.rs: Tab`, `tabs()` reconstruye un `Vec` por llamada, `header.rs:105,149`).
Modos: `Dashboard`, `Standby`, `Config` (`app.rs:168`).

### 1.2 Qué muestra cada tarjeta

| Tarjeta (código) | Muestra | Cómo se dibuja | Observaciones |
|---|---|---|---|
| SISTEMA `SYS.01` | CPU % (medidor), carga 1/5/15, temp, nº de núcleos y 4 primeros, RAM % + usado/total/caché, Docker, top 4 procesos con PID/CPU/MB | `SegmentMeter` 8-24 segmentos (`hud.rs:338`), `Readout` | No muestra swap (`swap_*` se recolecta en `models/system.rs:32-35`, 0 usos en `src/ui`); carga sin normalizar por nº de núcleos; solo 4 núcleos; sin historial pese a existir `cpu_history` |
| ALMACENAMIENTO `STO` | por disco: icono local/red, etiqueta, punto de montaje, usado/total, libre, temp, medidor | 2 filas por disco (`storage_card.rs:46`) | Disco inaccesible -> lámpara FALLO + medidor apagado (bien). Un disco con `💾` (ancho 2) desalinea el borde derecho en el volcado de 80x24 (ver 1.4) |
| RED `NET` | RX/TX con unidad, lámpara EN LÍNEA/FALLO, ping, interfaz, 2 sparklines | `Sparkline` autoescalado | Escala no indicada: dos sparklines distintos parecen comparables y no lo son |
| TENDENCIAS `TLM` | CPU, RAM (% con escala 0-100), RX, TX | `Sparkline` por serie | Duplica RX/TX de NET cuando ambas se ven (dashboard ancho y de 2 columnas con alto >= 40) |
| NODOS `NOD` | por nodo: lámpara, nombre, ping, CPU/RAM/disco, error | 2 filas por nodo | Edad del dato solo en `nodes_view` |
| CLIMA `WX` / AGENDA `CAL` | tiempo, sensación, humedad, viento / eventos de `events.yaml` | texto | Sin edad del dato ni lámpara de "sin red" |
| ADDONS `ADD` | título, estado y métricas de cada addon | texto | Tope de 3 (arquitectura §7.6) |
| Cabecera | marca, host, uptime, pestañas con lámpara de nodo, fecha, brillo, hora | línea | A 170 cols: densa, pero legible |
| Asistente | resumen, salud (lámparas), notificaciones, agenda, tareas | 4 `HudFrame` | Selección por `j/k`, acciones `a`, `x` (doble), `p` pregunta |
| Standby | reloj grande + páginas rotativas | `big_clock` | Ver sección 4.3 |

### 1.3 Volcados de referencia (datos de prueba de `tests.rs`)

Se generaron con `TestBackend`. Los tests existentes tienen `dump_screens` y `dump_modal` marcados `#[ignore]`:
```
cargo test --release dump_screens -- --ignored --nocapture      # Local/Nodes/Assistant en 80x24, 120x40, 227x54
cargo test --release dump_modal  -- --ignored --nocapture       # modal de preguntas 120x40
```
`SIZES` en `src/ui/tests.rs:17` es `[(80,24),(120,40),(227,54)]`: **no incluye 170x48** (el tamaño estimado de un kiosk como `nodo2`). Para este informe se añadió temporalmente un test de volcado (170x48, todas las pestañas, ayuda, standby y config) y se revirtió; **propuesta (paso 1 del plan)**: añadir 170x48 a `SIZES` y un `dump_all` permanente. Los datos de prueba son planos (sin historial real, RX/TX en 0), por eso los gráficos salen vacíos; no son representativos del movimiento real.

**Local 80x24** (compacto: sistema + almacenamiento + nodos; con una crítica activa):
```
╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱
 WARNING  CRÍTICO (1) · Servicio caído - jellyfin no responde desde hace 10 min…
╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱ PESTAÑA ASISTENTE: ENTER CONFIRMA ╱╱
 SENTINUX  01 LOCAL │ 02 NODO3 │ 03 NODO4 ● │ 04 NODOS │ 05 ASISTENTE 21:17:32
────────────────────────────────────────────────────────────────────────────────
┏━ SISTEMA ─────────────────────────────────────────────────────────── SYS.01 ━┓
┃CPU ▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱▱▱▱▱▱ 42.0%                                            ┃
│CARGA 0.00 0.00 0.00                                                          │
│NÚCLEOS 0                                                                     │
│RAM ▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱ 61.0%                                            │
│USADO 2.00 / 3.00 GB  CACHÉ 0.00 GB                                           │
┗━────────────────────────────────────────────────────────────────────────────━┛
┏━ ALMACENAMIENTO ─────────────────────────────────────────────────────── STO ━┓
┃💾  OS (/)  USADO 43.0 GB / 100.0 GB  LIBRE 57.0 GB                            ┃
│▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱▱▱▱▱▱ 43.0%                                                │
│                                                                              │
│                                                                              │
┗━────────────────────────────────────────────────────────────────────────────━┛
┏━ NODOS REMOTOS ──────────────────────────────────────────────────────── NOD ━┓
┃ 2  ● EN LÍNEA Nodo3 Server · 0003 ms                                         ┃
│    CPU 42 %  RAM 61 % (2.00 GB / 3.00 GB)  DISCO / 43 %                      │
│ 3  ● FALLO Nodo4 Cloud · sin datos desde el arranque                        │
┗━────────────────────────────────────────────────────────────────────────────━┛
 TAB/1-9  PESTAÑAS   S  SALVAPANTALLAS   +/-  BRILLO   ?  AYUDA   Q  SALIR
```
Se ve: (a) la franja crítica come 3 de 24 filas; (b) falta `C CONFIG` en el pie; (c) el emoji `💾` hace que la línea de disco quede un carácter más ancha en el volcado (el `TestBackend` cuenta 2 celdas y el borde se corre); (d) la tarjeta de sistema con `NÚCLEOS 0` y `CARGA 0.00` cuando falta el dato (datos de prueba) no distingue "cero" de "sin dato".

**Local 170x48** (2 columnas; wide empieza en 180): recorte, la columna izquierda queda con ~28 filas vacías
```
 SENTINUX  nodo1-server UPTIME 1d 1h 0m  01 LOCAL │ 02 NODO3 SERVER │ 03 NODO4 CLOUD ● │ 04 NODOS │ 05 ASISTENTE   LUNES, 9 DE NOVIEMBRE DE 2026  BRILLO 080 %  21:17:32
┏━ SISTEMA ───────────────── SYS.01 ━┓ ┏━ RED ───────────────────── NET ━┓
┃CPU ▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱▱▱▱▱▱ 42.0%  ┃ ┃RX 0 B/s  TX 0 B/s  ● EN LÍNEA PING ----
│CARGA 0.00 0.00 0.00                │ │RX      (sparkline vacío, 2 filas)
│NÚCLEOS 0                           │ │TX
│RAM ▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱ 61.0%  │ ┗━ TENDENCIAS (15 MIN) ── TLM ━┓
│USADO 2.00 / 3.00 GB  CACHÉ 0.00 GB │ │CPU 42.0 %   ▃▃▃▃▃▃ (sparkline)
│● ACTIVO DOCKER 6 activos           │ │RAM 61.0 %   ▄▄▄▄▄▄
│  (14 filas vacías)                 │ │RX / TX      (vacío)
┗━ ALMACENAMIENTO ───────── STO ━┓    │ ... NODOS, CLIMA (7 filas vacías), AGENDA (6 filas vacías)
│💾 OS (/) USADO 43.0 GB / 100.0 GB  │
│▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱▱▱▱▱▱ 43.0%      │
│  (10 filas vacías)                 │
```
(El volcado completo está en la sección 1.3 del repo con el comando de arriba; aquí se acortó para legibilidad.) El medidor mide 24 celdas aunque la tarjeta tenga 80.

**Nodos 170x48**: 3 tarjetas de ~54 columnas; cada una usa 14 filas de 38 (el resto está vacío), medidores de 24 segmentos. **Config 80x24**: 12 opciones + 2 botones, la fila "GUARDAR" es una fila más de la lista (ver 5). **Standby 80x24**: página del asistente con la franja crítica completa encima.

### 1.4 Hallazgos del inventario (con referencias)

| Hallazgo | Ref. |
|---|---|
| `SegmentMeter` limita a 8..24 segmentos | `hud.rs:338` |
| Umbrales 0,75/0,9 fijos (`SegmentMeter::new`), temperaturas 75/85 (CPU) y 50/60 (disco) fijos; ni siquiera leen los umbrales de `alerts` de la config | `hud.rs:282`, `system_card.rs:197,205`, `storage_card.rs:108` |
| Swap recolectado, nunca mostrado | `models/system.rs:32-35` |
| RX/TX en NET y en TLM | `network_card.rs:62-96`, `trends_card.rs:35-62` |
| Sparklines de RX/TX sin escala indicada (autoescala) | `network_card.rs:84-96` |
| `mark_active` repinta el marco de SISTEMA "a posteriori" porque las tarjetas `_ctx` no reciben `active` | `dashboard_view.rs:78-103` |
| Dos APIs de tarjeta (`render_x` legacy con `&Theme,&Icons,...` y `render_x_ctx`): 14 referencias a `legacy_ctx`, que fija `jp: false` y `color_mode: TrueColor` | `system_card.rs:22` |
| `tabs()` se reconstruye por llamada (varias por frame) | `header.rs:105,149`, `app.rs:278` |
| `STALE_SECS=30` fijo aunque el intervalo de nodos sea configurable | `nodes_view.rs:20` |
| `anim_frame()` llama a `chrono::Local::now()` en cada `Ctx` y `legacy_ctx` | `ui/mod.rs:64` |

## 2. Gráficos y datos

### 2.1 Qué falta / qué sobra

| Dato | Estado | Propuesta |
|---|---|---|
| Swap | recolectado, oculto | línea `SWAP 0.0 / 2.0 GB` bajo RAM, solo si `swap_total > 0`; alerta visual si > 50% sostenido (señal de presión de memoria) |
| Carga normalizada | `CARGA 0.42 0.30 0.20` sin referencia | mostrar `CARGA 0.42 (11% de 4 núcleos)`; tono según carga/núcleos |
| Núcleos | solo 4 primeros | mini-barra por núcleo (`▁▂▃▄▅▆▇█`) para todos hasta 16; en 4 núcleos, 4 columnas anchas |
| CPU iowait / IO de disco / errores de red | no recolectados | **[nuevo, requiere colector]** al menos IO de disco (MB/s) y iowait: explican "lentitud" que CPU% no explica |
| Procesos | top 4 con PID | PID sobra para lectura a distancia; sustituir por barra de mini-CPU y nombre más largo; en pared, ocultar la tabla |
| Edad del dato | solo nodos | todos los orígenes (clima, agenda, discos, feed) con `hace N min` |
| Temperaturas | CPU y disco con umbral fijo | umbrales configurables por host (`thresholds.cpu_temp_warn/crit`) |
| Uptime/host | cabecera | OK |
| NÚCLEOS 0 / CARGA 0.00 | engaña cuando no hay dato | usar `----` y estilo `stale` si el colector aún no entregó |

Sobran: `PID` y MB en los procesos en pantallas pared; el doble RX/TX NET+TLM (unificar en una sola tarjeta "RED" con áreas).

### 2.2 Gráficos más legibles a distancia

1. **Medidor segmentado que escala** (`ui.meter_max_segments`, por defecto 40; con ancho extra, separador cada 10 segmentos). Hoy 24 fijos en una tarjeta de 80 columnas.
2. **Umbrales visibles en el medidor**: marcar con `┊` en 75% y 90% (donde cambian de color). Se lee "falta poco" sin leer el número.
3. **Gráfico de área en braille** (2x4 puntos por celda: resolución de 8 niveles por fila x 2 columnas por celda) para CPU/RAM: 3-4 filas de alto = 24-32 niveles, líneas de umbral dibujadas punteadas. Se implementa con `ratatui::widgets::Canvas` + `Marker::Braille` o con un `BrailleChart` propio (menos costoso). Para 900 muestras a 1 s: remuestrear a `width*2` columnas (máx/ media por bucket).
4. **Escala explícita** en cada gráfico de red: `RX ▁▂▅▇ (máx 12,4 MB/s)`; misma escala para RX y TX (para compararlos) o aviso `escala propia`.
5. **Mini-heatmap por nodo** (nodos y pared): una fila de N celdas coloreadas con `ramp` (últimos N minutos de CPU), una celda = 1 minuto; se ve "qué nodo estuvo caliente" sin leer números. Nodos remotos guardan `REMOTE_HISTORY_LEN=180` muestras por 5 s, suficiente para 15 min.
6. **Dígitos grandes** (`big_clock` ya existe) para 1-3 cifras clave en modo pared (sección 6).

### 2.3 Bocetos por tarjeta

**SISTEMA (170x48, columna de 82)** — historial + núcleos, sin filas vacías
```
┏━ SISTEMA ─────────────────────────────────────────────────────── SYS.01 ━┓
┃CPU  42.0%  ▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱▱┊▱▱▱┊▱▱  CARGA 1.68 (42% de 4)  58°C ┃
│     ⣀⣀⣠⣴⣶⣿⣿⣷⣤⣀⣀⣀⣠⣴⣶⣶⣤⣀⣀⣀⣀⣠⣴⣶⣿⣿⣷⣦⣄⣀  ← 15 min, línea ┊ en 75/90 %          │
│     ⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿⣿                                            │
│C0 ▆ 61%  C1 ▃ 22%  C2 █ 90% ▲LÍMITE  C3 ▂ 12%                               │
│RAM  61.0% ▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱┊▱▱▱┊▱▱   2.0 / 3.0 GB  caché 0.4 GB          │
│SWAP 0.1 / 2.0 GB  ▱▱▱▱▱▱▱▱▱▱ 5%                                              │
│● ACTIVO  DOCKER 6 activos (3 proyectos)                                       │
│ PROCESOS            CPU%    MEM                                               │
│ jellyfin            12.5   1.2 GB  ▃                                          │
│ ...                                                                           │
┗━───────────────────────────────────────────────────────────────────────────━┛
```
Notas: líneas de 1 celda de alto para CPU/RAM en pantallas chicas (hoy ya existen); el historial braille solo si `inner.height >= 14`. Palabra de nivel (`▲ LÍMITE`) por núcleo caliente, no solo color.

**ALMACENAMIENTO** — barra con umbral y tendencia
```
┏━ ALMACENAMIENTO ─────────────────────────────── STO ━┓
┃ /          100.0 GB  ▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱┊▱▱┊▱▱  43%   libre 57.0 GB  ┃
│ /storage   3.6 TB    ▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰┊▱▱  93% ▲ LÍMITE  libre 252 GB │
│ nfs:nube   ▱▱▱▱▱▱▱▱  ✕ INACCESIBLE · hace 4 min                              │
┗━────────────────────────────────────────────────────┛
```
Una fila por disco (hoy 2) cuando el ancho >= 100: la etiqueta, la barra, el % y la palabra caben en una línea. Con ancho menor se mantiene el formato de 2 filas. Orden: peor primero (más lleno o inaccesible). Temperatura solo si supera el umbral o con `ui.show_disk_temp`. Sustituir el emoji `💾` por un glifo de ancho 1 (ver 6).

**RED + TENDENCIAS unificadas**
```
┏━ RED ───────────────────────────────────────────────── NET ━┓
┃ ● EN LÍNEA  eth0   PING 0014 ms ▁▂▁▁▃▁                                   ┃
│ ↓ 12.4 MB/s  ⣀⣀⣠⣴⣶⣿⣿⣷⣤⣀⣀⣠⣴⣶⣶⣤⣀   máx 38 MB/s                          │
│ ↑ 0.9 MB/s   ⣀⣀⣀⣀⣠⣤⣀⣀⣀⣀⣀⣀⣀⣠⣴⣤⣀   (misma escala)                         │
┗━───────────────────────────────────────────────────────┛
```
Se quita TLM de la columna cuando NET ya muestra RX/TX; TLM queda para CPU y RAM (o se fusiona en SISTEMA como arriba).

**NODOS (nodes_view, 170x48)** — mosaico con latido
```
┏━ NODO3 SERVER ───────────────── NOD.02 ━┓
┃ ● EN LÍNEA   ping 0003 ms · visto hace 2 s ┃
│ CPU ▰▰▰▰▰▰▱▱▱▱▱▱ 42%  ⣀⣠⣴⣶⣴⣠⣀           │
│ RAM ▰▰▰▰▰▰▰▰▱▱▱▱ 61%                     │
│ DSK ▰▰▰▰▱▱▱▱▱▱▱▱ 43%   /storage 93% ▲     │
│ 15 min  ▁▁▂▂▃▃▅▅▇▇▅▃▂▁  (heatmap ramp)    │
│ ● jellyfin  ● adguard  ○ plex (parado)    │
┗━─────────────────────────────────────────┛
```
Cada tarjeta llena su alto; el contenido crece (lista de contenedores/servicios) en vez de dejar 24 filas vacías.

**CLIMA y AGENDA**: mostrar `actualizado hace 12 min` en la cabecera de la tarjeta y atenuar con `stale` si > 2x el intervalo del colector (3600 s para clima). Con altura sobrante (170x48: 7 filas vacías), añadir pronóstico de 12 h / siguiente día (dato ya disponible en la API del clima **[no verificado]**).

### 2.4 Jerarquía visual y densidad

- Un solo foco por pantalla: hoy el marco SISTEMA va "activo" (esquineros `signal`). A distancia el ojo debería ir primero al **estado global** (lámpara grande), luego al peor número, luego al detalle. Propuesta: una *línea de estado global* bajo la cabecera: `● TODO NOMINAL` / `▲ 1 ATENCIÓN: disco /storage 93%` / `✕ 1 FALLO: nodo4 sin datos`. Es la versión compacta de la franja crítica y no ocupa 3 filas.
- Densidad: compacta (<100x28) ya cumple; media (100-179) deja espacio vacío; ancha (>=180) fija 3 columnas pero nodo2 (170) cae en 2 columnas: el diseño de `WIDE_MIN_WIDTH=180` **no sirve al monitor de nodo2** (170 < 180). Bajar el umbral a ~160, o hacerlo dependiente de si todas las columnas superan 52 celdas de ancho útil.
- Alturas porcentuales (`Percentage(46/32/22)`) provocan huecos; preferir `Constraint::Min`/`Fill` con contenido que crece.

### 2.5 Unidades y formatos

| Caso | Hoy | Propuesta |
|---|---|---|
| Bytes de disco | `43.0 GB` / `3.6 TB` (potencias de 1024, etiquetas decimales) | usar `GiB/TiB` solo si se quiere precisión; o mantener `GB` pero documentarlo; coherente en toda la UI. **Decisión pendiente del usuario** |
| Tasas de red | `NetworkMetrics::format_rate` | añadir modo bits (`Mb/s`) opcional; mostrar siempre con ancho fijo (`  12.4 MB/s`) para que no "salte" el layout |
| Tiempo relativo | `visto hace 0 s`, `hace N s/min` | unificar: `<5 s` = "ahora"; `s` hasta 90 s; `min` hasta 90 min; `h` luego |
| Porcentajes | `42.0%` en medidor y `42 %` en Readout | un solo formato (sin decimal en pantalla; decimal solo en config de detalle) |
| Ping | `0003 ms` (relleno con ceros, estilo DENNŌ) | OK; mantener |
| Sin dato | `----` (ping), `0.00` (carga) | `----` siempre, con estilo `stale` |
| Carga | 3 decimales fijos | `1.68` con porcentaje por núcleo |

### 2.6 Estados obsoletos, desconectados y alertas

Estado: solo nodos y asistente muestran frescura. Propuesta de modelo único (campo `fetched_at: Option<Instant>` por colector en `App`, núcleo):

| Estado | Condición | Presentación |
|---|---|---|
| Fresco | edad <= 1,5 x intervalo | normal |
| Retrasado | edad 1,5-3 x | cabecera de la tarjeta con `hace N s` en `caution` |
| Obsoleto | edad > 3 x, o error del colector | contenido con `stale` (ink_dim + itálica), marco `line`, palabra `OBSOLETO`/`STALE`; no se oculta el dato (sirve el último valor) |
| Desconectado | nodo/red sin respuesta | lámpara FALLO + `sin datos desde HH:MM` |
| Sin datos | nunca hubo | `----` y `ESPERANDO` |

Alertas (`alerts_banner`, 3 filas, `AlertManager`) y críticas (`critical_banner`) son dos mecanismos distintos que se parecen. Propuesta: una sola jerarquía visual (nivel INFO < AVISO < CRÍTICO) con la misma chapa y una sola zona. La franja `╱╱╱` solo para CRÍTICO; AVISO usa una fila.

## 3. Temas y accesibilidad de color

Diseño completo en `docs/dev/ui-temas-propuesta.es.md`. Lo esencial para este informe:

- Ya hay tokens semánticos y degradación 24/256/16/mono. Los colores hardcodeados fuera de `theme.rs` son 3 (`ui/mod.rs:229-230`, `standby_view.rs:1036`): la migración de colores está esencialmente completa.
- Falta: temas como datos, caché de resolución (hoy `Theme::resolve` por frame, 2 veces con banner crítico), paleta apta para daltonismo, modo noche, contraste verificado también en acentos y en standby (`ink_dim` a 2,2:1).
- 3.3 **Redundancia de forma** (independiente del tema, la mejora de accesibilidad más barata): glifo por nivel en los medidores — `▰` normal, `▲▰`/`!` prefijo en precaución, `✕` en crítico; en ascii `#`, `!`, `X`. La palabra `ALTO/LÍMITE` ya existe; añadir el glifo la hace visible aun con 16 colores.
- `claro` (azul/amarillo/naranja) como tema seleccionable, y `ui.color_vision: normal|deuteranopia|protanopia|tritanopia` que ajusta `nominal/caution/alert` y la rampa **[propuesto, requiere más estudio]**.

## 4. UX: navegación, descubribilidad y feedback

### 4.1 Teclado (resumen de `app.rs:840-960`)

| Contexto | Teclas |
|---|---|
| Dashboard | `Tab/Shift+Tab`, `←/→`, `1-9`, `s`/`Espacio` standby, `+/-` brillo, `c` config, `?`/`F1` ayuda, `q`/`Esc` **sale del programa** |
| Asistente | `j/k`/`↑↓` elegir, `Enter/a` confirmar notificación, `x` tarea (doble pulsación), `p`/`/` preguntar, `Esc` cancela confirmación |
| Config | `↑↓/jk` mover, `←→/hl` cambiar, `Enter/Espacio` cambiar o guardar, `s` guardar, `Esc/q` descartar sin preguntar |
| Standby | cualquier tecla despierta |

Problemas:
1. `q`/`Esc` en el dashboard cierra el kiosk (arquitectura K13). Con teclado físico en nodo2, un `Esc` accidental termina la sesión de pared. Propuesta: pedir doble pulsación (`q` otra vez en 2 s, con aviso en el pie) como el patrón de `x` en tareas; opción `ui.confirm_quit: true`.
2. `1-9` solo llega a 9 pestañas; con N nodos + Nodos + Asistente + addons de vista se pasa de 9. Propuesta: `0` = última, `g` + número, o letra por pestaña; las vistas de addons usan su `key` (contrato v1).
3. `s`/`Espacio` entra en standby: `Espacio` es fácil de pulsar sin querer. Mantener `s`, quitar `Espacio` o pedirlo con `Enter`.
4. Config: `Esc` y `q` descartan los cambios sin aviso; `Enter` sobre un campo lo cambia (+1) mientras sobre botón guarda, comportamientos mezclados. 
5. Los índices de Config están hardcodeados (`13`, `12`) en `app.rs:937,942,963` y `config_view.rs:25-27` (`ITEMS`, `SAVE_IDX`): añadir un campo exige tocar cuatro sitios. Propuesta: lista de definiciones de campo (ver 5.4).

### 4.2 Descubribilidad

- El pie recorta por prioridad (`footer.rs:13-27`); `c` (config) tiene `rank=8` y desaparece primero: a 80x24 ya no se ve `C CONFIG`.
- La ayuda `?` es modal, de una pantalla, y cualquier tecla la cierra. En 80x24 con ~24 filas de ayuda se corta (helps `help_rows()` tiene ~22 filas más bordes).
- Propuestas: (a) segmento derecho del pie con **estado** (`NODOS 2/3 · DATOS hace 1 s · v0.3.0`); (b) ayuda contextual por vista (Config explica sus propias teclas; hoy el pie de Config es distinto pero la ayuda no lo recoge); (c) rank de `c` y de la tecla de recarga más alto; (d) mensaje de bienvenida de una vez ("pulsa ? para ayuda") durante los primeros 20 s tras arrancar el kiosk, fuera del burn-in.

### 4.3 Standby y anti burn-in

`app.rs: check_idle_timeout` desplaza el contenido `burnin_offset_x = (x+1) % 3` y `y = (y+1) % 2` **cada 60 s**: amplitud de 2 celdas en X y 1 en Y. Observaciones:
- En una fuente de 8x16 px son 16 px y 16 px de recorrido: suficiente para repartir el desgaste de las líneas finas, pero **no** para bloques grandes de color (el reloj de bloques) ni la franja `╱` que ocupa todo el ancho.
- La franja crítica **no se desplaza ni se atenúa en standby** (a propósito: debe verse), y es una banda de 3 filas fija con color saturado: es el peor caso de quemado en una pantalla all-in-one VGA vieja (CRT/LCD, nodo2). Propuesta: en standby, la franja usa desplazamiento (el patrón `╱╱╱` avanza 1 celda cada pocos segundos, "marquee"), parpadeo lento del texto (cada 2 s) y reduce su alto a 1 fila tras 5 min sin acuse; los colores saturados pasan a `alert_soft` + texto `alert`.
- Mover offset a patrón distinto cada hora (órbita de 3x3), y aleatorizar el orden de las páginas rotativas.
- Standby atenuado con 55% de mezcla deja `ink_dim` a 2,2:1; la fecha y las etiquetas no se leen a 3 m. Ver niveles `Standby`/`Night` en la propuesta de temas.
- `ui.scanlines` está en `false` por defecto y es correcto para LCD; con el ruido analógico de VGA puede mejorar la sensación pero baja legibilidad.

### 4.4 Feedback de acciones

Hoy: el pie reemplaza las teclas por un aviso (`toast`) unos segundos (`footer.rs:67-86`) con lámpara `FALLO`/`PRECAUCIÓN`; acción de asistente optimista con rollback; `x` pide confirmación. Faltan: aviso de **éxito** (OK en `nominal`), avance para operaciones largas (preguntar al asistente ya tiene `Scanner`), y registro de los últimos N avisos (tecla `!` o `n` para ver historial; hoy un error de 3 s se pierde si nadie mira la pantalla).

## 5. Vista Config: diseño de UX

### 5.1 Cómo es hoy
`config_view.rs`: formulario único de 14 filas (12 opciones + GUARDAR + DESCARTAR). Booleanos `[ OFF │ ON ]`, listas `‹ valor ›` que giran con ←/→, tema con muestra de 6 colores. Se edita `config_draft`; `save_and_apply_config` (`app.rs:1081`) escribe **siempre `config.yaml`** (ignoraba `--config`; hallazgo K8, ya resuelto: ahora guarda en la ruta de `--config`, ver `kiosk-runtime.es.md`), actualiza `config` y `screensaver_timeout` y deja un mensaje de una línea. Solo 12 campos de ~40; nodos, token de asistente, intervalos, `ui.jp_echo`, `ui.scanlines`, `ui.paint_background`, `ui.color_mode` no son editables. No hay validación (los valores salen de listas cerradas), ni indicación de qué cambió, ni qué requiere reinicio. No se aplican: tema/iconos/bordes sí se leen del `config` por frame (se ve el cambio al volver), pero colectores, nodos, addons e idioma de colectores no.

Requisito: al guardar, la app recarga con la nueva config completa, o hay un botón de recarga completa (mecanismo ya implementado, ver `kiosk-runtime.es.md`). Lo siguiente es la UX de ese mecanismo.

### 5.2 Estados que la UI debe mostrar

| Estado | Condición | Presentación (cabecera de la chapa SYS.CFG) |
|---|---|---|
| Limpio | draft == config | `SIN CAMBIOS` en `ink_dim` |
| Con cambios | draft != config | lámpara `PRECAUCIÓN` + `3 CAMBIOS SIN GUARDAR`; cada campo cambiado con `*` y valor anterior atenuado: `TEMA  * ‹ nord › (era sec9)` |
| Error de validación | algún campo inválido | `FALLO` + `2 ERRORES`; bloquea GUARDAR; fila marcada y mensaje debajo |
| Guardando | escritura/recarga en curso | lámpara `PROCESANDO` + `Scanner` corto; teclas bloqueadas |
| Aplicado | recarga completada | `APLICADO  config v7 · 21:31:07` en `nominal`; los `*` desaparecen |
| Aplicado parcialmente | guardó pero hay campos que piden reinicio | `GUARDADO · REINICIO PENDIENTE: puerto del agente` en `caution` |
| Error de escritura/recarga | disco lleno, YAML inválido, recarga rechazada | `FALLO` + mensaje; el draft se conserva; no se pierde nada |

El mensaje de resultado (`config_status_message`, hoy un `String` con prefijo `✓/✗` que la vista inspecciona con `starts_with`, `config_view.rs:253`) pasa a un enum `ConfigStatus { Clean, Dirty(usize), Invalid(Vec<FieldError>), Saving, Applied{version, at}, NeedsRestart(Vec<&str>), Failed(String) }`.

### 5.3 Boceto (120x40)

```
┏━ CONFIGURACIÓN ──────────────────────── ▲ 3 CAMBIOS SIN GUARDAR ──────── SYS.CFG ━┓
┃┄┄┄┄┄┄┄┊┄┄┄┄┄┄┄┊┄┄┄┄┄┄┄┊┄┄┄┄┄┄┄┊┄┄┄┄┄┄┄┊┄┄┄┄┄┄┄┊┄┄┄┄┄┄┄┊┄┄┄┄┄┄┄┊┄┄┄┄┄┄┄┊┄┄┄┄┄┄┄┊┄┄┄┄┃
│ [INTERFAZ]  BRILLO   NODOS   ADDONS   ASISTENTE   AVANZADO       (Tab / ←→ pestañas)  │
│                                                                                       │
│▸ TEMA                                       ██████ ‹ nord ›          *  era: sec9     │
│  ESTILO DE ICONOS                                     ‹ unicode ›                     │
│  ECO JAPONÉS                                          [ OFF │ ON ]                    │
│  PROFUNDIDAD DE COLOR            ↻ aplica al guardar ‹ auto ›                          │
│  PUERTO DEL AGENTE               ⟳ requiere reinicio    9095    ✕ debe ser 1024-65535 │
│  TOKEN DEL ASISTENTE                                    ••••••••••3f2a   [ E ]ditar    │
│                                                                                       │
│  ─── vista previa en vivo del tema ──────────────────────────────                     │
│   CPU ▰▰▰▰▰▰▰▱▱▱ 42%   ● EN LÍNEA   ▲ ATENCIÓN   ✕ FALLO                              │
│                                                                                       │
│  [ GUARDAR Y APLICAR (S) ]   [ DESCARTAR (Esc) ]   [ RECARGA COMPLETA (Ctrl+R) ]       │
┗━───────────────────────────────────────────────────────────────────────────────────━┛
 ↑↓ NAVEGAR  ←→ CAMBIAR  TAB SECCIÓN  S GUARDAR  Esc VOLVER (pide confirmar si hay cambios)
```

Reglas:
1. **Secciones** (INTERFAZ, BRILLO, NODOS, ADDONS, ASISTENTE, AVANZADO) en lugar de una lista de 14 filas; `Tab`/`Shift+Tab` cambia de sección. En 80x24 se muestra una sección a la vez.
2. **Cada campo declara una "política de aplicación"**:
   - `Live` (sin etiqueta): se aplica al instante en la vista previa y al guardar (tema, iconos, bordes, reloj, `jp_echo`, `scanlines`).
   - `↻ al guardar`: requiere recarga de colectores o de estado interno (brillo, nodos, addons, idioma, `color_mode`, intervalos). La recarga la hace el mecanismo de "aplicar config completa".
   - `⟳ requiere reinicio`: cambios que el proceso no puede aplicar sin reiniciar (puerto del agente, ruta de `--config`, `listen`). Tras guardar se muestra `REINICIO PENDIENTE` y, si el kiosk corre bajo systemd, un botón `[ REINICIAR SENTINUX (R) ]` con doble pulsación.
3. **Vista previa en vivo del tema/iconos/bordes**: al mover `←/→` en TEMA se pinta la propia pantalla de Config con el tema candidato (el `draft` ya tiene el valor; `Theme::resolve(draft.theme)` en el render de esta vista). `Esc` revierte. No toca el resto de la app hasta guardar.
4. **Validación por campo** (función `validate(&AppConfig) -> Vec<FieldError>` en `config.rs`, no en la vista): rangos (`brightness 0-100`, `standby <= active`), formatos (URL de nodo, puerto), existencia del tema (con aviso), tokens no vacíos si la función está activada. La vista pinta el error en la fila y bloquea GUARDAR; `Enter` sobre GUARDAR con errores salta al primer campo inválido.
5. **Confirmaciones**: descartar con cambios (`¿DESCARTAR 3 CAMBIOS? [Y]/[N]`, `Esc` otra vez descarta), salir de la app con Config sucia (`q` no sale), y recarga completa con doble pulsación (`Ctrl+R`, igual que `x` de tareas). Guardar no pide confirmación.
6. **Campos secretos** (tokens): se muestran enmascarados `••••3f2a` (últimos 4), se editan en un campo de texto aparte, nunca se imprimen en el pie ni en logs.
7. **Edición de texto/números** (puerto, nodos): campo con cursor, validación por tecla, `Esc` cancela el campo (no la pantalla). Los nodos se editan en una subpantalla de lista (añadir/borrar/editar nombre, URL, token, `alert_on_disconnect`).
8. **Tras guardar**: la UI muestra `APLICADO` solo cuando el mecanismo de recarga confirma que la nueva config está en uso (versión incrementada); hasta entonces `GUARDANDO`. Si falla la recarga, `config` activa queda como estaba y se explica por qué (YAML inválido, nodo duplicado...).
9. **Recarga completa (tecla)**: `Ctrl+R` desde cualquier vista (también `R` mayúscula en Dashboard), con doble pulsación y aviso en el pie: `R de nuevo para recargar toda la configuración`. Durante la recarga: pantalla con `Scanner` y `RECARGANDO…`, sin pasar por la terminal en blanco; al terminar, toast `APLICADO config v8`. Registrar la tecla en `help_rows()` y en el pie con rank alto.
10. El botón de recarga también aparece en Config como acción propia (`RECARGA COMPLETA`) para quien edita `config.yaml` a mano por SSH y quiere que el kiosk lo relea sin guardar desde la UI.

### 5.4 Modelo de datos del formulario (refactor recomendado)

Sustituir los `match idx { 0 => ..., 13 => ...}` de `adjust_config_item` y de las teclas por:
```rust
struct Field {
    key: &'static str,            // "ui.icon_style"
    section: Section,
    label: fn(&I18n) -> &str,
    kind: FieldKind,              // List(&[..]) | Switch | Number{min,max,step} | Text{secret} | Button(Action)
    apply: Apply,                 // Live | OnSave | NeedsRestart
    get: fn(&AppConfig) -> Value, // o rutas con serde_yaml::Value
    set: fn(&mut AppConfig, Value),
}
```
Una tabla `FIELDS: &[Field]` genera las filas, la navegación y la validación; añadir un campo es una línea. Se puede migrar campo a campo sin cambiar el comportamiento visible.

## 6. Modo "pared" (lectura a distancia, nueva vista)

El kiosk de nodo2 se mira de lejos. Propuesta de una pestaña/modo `WALL` (tecla `w`, o como vista por defecto del kiosk por `ui.default_view`), con dos tamaños de dígitos (el actual `big_clock` y uno de 3x5 más pequeño) y sin tablas.

```
 SENTINUX                                        LUNES 9 NOV                  21:17
─────────────────────────────────────────────────────────────────────────────────
 ● TODO NOMINAL                       ← línea de estado global (un solo foco)

   NODO1  (local)            NODO3                    NODO4
   ┌───────────────┐         ┌───────────────┐        ┌───────────────┐
   │ CPU  ██ ██    │         │ CPU  ██ ██    │        │   ✕ FALLO     │
   │      █ █  42% │         │      █ █  18% │        │ sin datos     │
   │ RAM    61%    │         │ RAM    55%    │        │ desde 21:02   │
   │ ▁▂▃▅▇▅▃▂▁     │         │ ▁▁▂▂▂▃▂▂▁     │        │ (15 min)      │
   │ DSK /storage  │         │ DSK 43%       │        │               │
   │ ▰▰▰▰▰▰▰▰▱ 93%▲│         │ ▰▰▰▰▱▱▱▱▱     │        │               │
   └───────────────┘         └───────────────┘        └───────────────┘
 RED ↓ 12.4 MB/s ↑ 0.9 MB/s     TEMP 58°C     CONTENEDORES 6/6   PING 0014 ms
```
- La **lámpara de estado** de cada nodo pinta el fondo de su mosaico con `*_soft` (verde tenue/ámbar tenue/rojo tenue): se reconoce el estado por mancha de color antes de leer.
- Máximo 3 números por mosaico; todo número crítico en dígitos grandes (3 filas de alto mínimo).
- Un solo foco: el peor mosaico va con borde `signal`/`alert` y esquineros activos.
- Los textos pequeños (< 3 celdas de alto) no deben ser información necesaria.
- La franja crítica se reduce a la línea de estado global (1 fila) con la chapa.
- Se reaprovecha `nodes_view` (que ya tiene tarjetas por nodo) cambiando contenido por dígitos grandes y heatmap; el trabajo está en `widgets/` (dígitos de 2 tamaños).

## 7. Rendimiento del render en CPU débil (solo señalamiento)

El redibujado es 1-2 fps en reposo y 4 fps con animación (tick 250 ms), el diff de ratatui limita los bytes por frame. Puntos a vigilar (no se midió nada; **[no verificado]**: no hay perfiles de CPU en Atom/E1-1200):

| Punto | Ref. | Costo estimado |
|---|---|---|
| `Theme::resolve` por frame (+ otra vez para el banner crítico, + una por muestra de tema en Config) | `ui/mod.rs:128,204`, `config_view.rs:143` | ~30 colores, `map_colors` + `mix`: microsegundos, pero evitable con caché |
| `I18n::new`, `Icons::from_style` por frame | `ui/mod.rs:152-154` | reconstruyen structs con `&'static str`; barato, sin heap probable |
| `app.tabs()` reconstruye `Vec<Tab>` varias veces por frame | `header.rs:105,149`, `app.rs:278` | pequeñas allocations por frame |
| `format!`/`String` por celda de texto en cada tarjeta (`format!` aparece ~190 veces en `src/ui`) | todas las tarjetas | decenas de allocations por frame; con diff de ratatui solo se escribe lo cambiado, pero el cálculo se repite |
| `Span::styled(on.repeat(lit), ...)` por medidor (`hud.rs`) | `SegmentMeter::line` | 2 `String` por medidor; con 40 segmentos y 6 medidores es irrelevante |
| `Sparkline` con `Vec<u64>` copiado en cada frame (`tail`, `tail_u64`) y `NET_HISTORY_LEN=900` | `network_card.rs:93`, `trends_card.rs:70` | copia hasta ~`width` valores x 4 series: bien |
| Gráfico braille propuesto: remuestrear 900 muestras por frame | propuesta | calcular una vez por segundo y cachear la fila de puntos; no por frame |
| `ratatui::Block` de fondo a pantalla completa + `Clear` por popup | `ui/mod.rs:132` | ratatui diferencia; el primer frame escribe todo |
| `anim_frame()` con `chrono::Local::now()` en cada `Ctx`/`legacy_ctx` | `ui/mod.rs:64` | `localtime` con TZ; calcular una vez por frame y guardarlo en `Ctx` |
| Scanlines recorren todo el buffer cada frame | `ui/mod.rs:219-236` | O(w*h) por frame, solo si `ui.scanlines`; ok |

Conclusión: para la UI actual no hay un cuello evidente en render; los riesgos están en lo que se propone agregar (braille, heatmaps, caché de resampleo) y en el bucle (K1), que bloquea el render. Medir con `perf`/`strace -c` en nodo1 antes y después de cada fase.

## 8. Accesibilidad e i18n

| Tema | Hallazgo | Propuesta |
|---|---|---|
| Ancho de celdas | `truncate_cells`/`cell_width` ya miden por grafema con `unicode-width` (`hud.rs:21-47`) | Verificar que NO queden recortes por `chars()`: `rg "chars\(\)\.take\|\.chars\(\)\.count" src/ui` |
| Emoji de ancho 2 | `💾` en el icono de disco (`widgets/icons.rs`) desalinea el borde derecho en el volcado | Reemplazar iconos "unicode" por glifos de ancho 1 (`◼`, `▣`, `⛁` según fuente) o añadir test que mida el ancho de todos los iconos |
| Nerd Fonts on/off | `effective_icon_style` da prioridad a `use_nerd_fonts` sobre `ui.icon_style` (`ui/mod.rs:57`): dos opciones para lo mismo; en Config `icon_style` y `use_nerd_fonts` se escriben juntos (`app.rs:975`) | Retirar `use_nerd_fonts` de la UI (mantener solo por compatibilidad de lectura) |
| Kmscon sin fuentes de reserva | PLAN_UI_DENNO: ecos japoneses desactivados por defecto; correcto | OK. Los iconos nerd con kmscon requieren fuente instalada en nodo1/nodo2 **[verificar en nodo2]** |
| Textos que no caben | Pie recorta por prioridad, cabecera recorta nombres, help overlay corta con `…` | Añadir pruebas con nombres largos de host (>=32) y 80 columnas en cabecera: `render_header` a 80x24 con 5 pestañas ya usa abreviaturas (`NODO3` vs `NODO3 SERVER`) |
| i18n | `i18n.rs` con enums `Language::{Es,En}` y strings en `match`; algunas cadenas están en el render (`"ERROR"`, `"GUARDADO"/"SAVED"` en `config_view.rs:263`, `LAMP` words en `hud.rs`, `ALTO/LÍMITE` en `hud.rs:300`) | Mover todas las cadenas a `I18n`; test que verifique que ninguna cadena visible está fuera de `i18n.rs` (excepto códigos `SYS.01`) |
| Fechas/horas | `LUNES, 9 DE NOVIEMBRE DE 2026` | Ya traducido; formato 24 h |
| Contraste | ver temas | `ink_dim` a 2,2:1 en standby; `neotokyo` signal/selection 3,66 |
| Solo color | las lámparas y medidores llevan palabra (regla DENNŌ) | Añadir glifo por nivel; probar con `NO_COLOR=1` el tema mono |
| Teclado | todo es operable por teclado (no hay ratón) | ok; documentar que no hay ratón |
| Pantalla pequeña | `is_compact` (<100 cols o <28 filas) | Sin nodos ni asistente en compacto; añadir indicador `+2 tarjetas ocultas · pestaña 04` |

## 9. Integración de addons de vista (galería)

Según el contrato v1 (arquitectura §7): `kind: view`, `key`, `command`; el núcleo pausa teclado y render, deja el modo raw y la pantalla alterna, lanza el ejecutable heredando la TTY y espera, luego restaura y redibuja. **[Hay que prototiparlo bajo kmscon antes de fijar el diseño; lo siguiente es la parte visible.]**

### 9.1 Pestaña, tecla e indicadores
- Los addons de vista aparecen en la cabecera después de las pestañas del sistema, con marca de "cede el terminal": `06 GALERÍA ⧉` (ASCII: `06 GALERIA [>]`). Elegirla con su tecla (`g`) o con `Tab` + `Enter`: **no se entra con solo mover el foco** (evita ceder el terminal por accidente).
- En el pie: nueva ficha `[G] GALERÍA`, rank alto cuando el addon está activo; en la ayuda, sección `ADDONS` con sus teclas.
- Si el addon falta o `requires.bins` no se cumple: la pestaña se muestra apagada con `FALTA mpv` y `Enter` explica qué instalar (solo muestra el texto, no instala).
- Conflicto de teclas: el núcleo reserva las suyas (`q ? c s + - j k p a x / 1-9 h l`); un addon con `key` reservada se rechaza al cargar con aviso visible en Config > ADDONS.

### 9.2 Pantalla de transición (cediendo el terminal)
Antes de salir de la pantalla alterna, un frame de despedida de ~600 ms (sin bloquear colectores):
```
┏━ GALERÍA ───────────────────────────── VIEW.01 ━┓
┃                                                  ┃
│   ● PROCESANDO   CEDIENDO LA PANTALLA A GALERÍA  │
│   ▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱                              │
│                                                  │
│   Para volver: sal del addon (q) o Ctrl+C        │
│   El monitor sigue recolectando en segundo plano │
┗━────────────────────────────────────────────────┛
```
Al volver (códigos de salida):
- `0`: borrar pantalla, forzar redibujado completo, reanudar el teclado (descartar teclas acumuladas durante el addon) y toast `VOLVISTE DE GALERÍA`.
- Distinto de 0 o señal: toast `FALLO` con código y primeras líneas de `stderr` (recortadas), nunca dejar el kiosk en pantalla negra.
- Si el addon se cuelga: temporizador de seguridad (`max_runtime_sec` en manifiesto, por defecto sin límite en interactivos pero con una combinación de teclas "reservada del núcleo" que mata al addon, p. ej. 3x `Esc` rápido, interceptada por un proxy de TTY **[a diseñar]**).
- Las críticas que lleguen mientras el terminal está cedido no se pueden dibujar: al volver se muestra la franja crítica pendiente y, si el addon es la galería de fotos, ofrecer `ui.addons.interrupt_on_critical` que termina el addon al llegar una crítica **[decisión de producto]**.
- Anti burn-in con addon en pantalla: la responsabilidad pasa al addon (documentarlo en `ADDONS_GUIDE.es.md`); el núcleo conserva el `standby_timeout` y puede terminar el addon por inactividad (`idle_kill_after`).

### 9.3 Estado en el pie y en la cabecera mientras un addon corre en segundo plano
Si se llega a tener addons de vista embebidos (pty + emulador): un indicador `⧉ GALERÍA ACTIVA` en la cabecera y la tecla de retorno. **No recomendado para la primera versión** (más memoria, dependencia nueva).

## 10. Plan de implementación (pasos pequeños e independientes)

Pensado para ejecutarse **después** de integrar los cambios de núcleo (recarga de config, bucle sin bloqueos, timestamps por colector). Cada paso deja `cargo test --release` y `cargo clippy --release` verdes y compila en Linux (máquina de build). Los pasos U1-U5 y T1-T3 no cambian nada visible o son estrictamente aditivos.

| Paso | Qué | Archivos | Riesgo | Tests |
|---|---|---|---|---|
| U1 | Añadir `(170,48)` a `SIZES` y crear `dump_all` (todas las pestañas/modos/tamaños) permanente; añadir test que ningún icono "unicode" tenga ancho != 1 | `src/ui/tests.rs`, `widgets/icons.rs` (si hay que cambiar `💾`) | Bajo | los nuevos |
| U2 | Pie: subir `rank` de `c` y de recarga; segmento derecho de estado (nodos en línea, edad del último dato). Ayuda: filas nuevas de recarga/quit | `components/footer.rs`, `i18n.rs` | Bajo | footer tests 80x24 |
| U3 | `SegmentMeter`: máximo configurable (por defecto 40), marcas de umbral `┊`, glifo de nivel (`▲`, `✕`; ASCII `!`, `X`) | `widgets/hud.rs` | Bajo | `hud.rs` tests + dumps |
| U4 | Línea de estado global bajo la cabecera y franja crítica reducible a 1 fila en 80x24; en standby, franja con desplazamiento y parpadeo | `components/critical_banner.rs`, `views/dashboard_view.rs`, `ui/mod.rs` | Medio (cambia altura de contenido; los tests de altura `height_is_unchanged` deben actualizarse) | tests del banner |
| U5 | Mostrar swap, carga normalizada y todos los núcleos como mini-barras; `----` en vez de ceros cuando no hay dato | `components/system_card.rs`, `models/system.rs` (helper) | Bajo | system_card tests |
| U6 | Layout adaptable: bajar `WIDE_MIN_WIDTH` a 160, `Fill` en lugar de porcentajes; tarjetas que crecen con el espacio (procesos, discos en una fila, contenedores) | `ui/mod.rs`, `views/dashboard_view.rs`, `nodes_view.rs`, tarjetas | Medio | snapshots por tamaño |
| U7 | Fusión NET+TLM, escala explícita, gráfico de área braille (`widgets/braille_chart.rs` nuevo) con remuestreo cacheado | `components/network_card.rs`, `trends_card.rs`, nuevo widget | Medio | test del widget, fixture con historial real |
| U8 | Frescura por tarjeta: `Freshness` enum + estilo `stale` en clima/agenda/discos/red/addons; texto `hace N` en cabecera de tarjeta | `components/*_card.rs`, `models`, `app.rs` (lee timestamps de núcleo) | Medio (depende de los timestamps del núcleo) | tests con tiempo falso |
| U9 | Config: `ConfigStatus` enum + marca de cambios (`*`), contador, confirmación al descartar, secciones; tabla `FIELDS` (sección 5.4). **Requiere que la recarga del núcleo esté integrada** | `views/config_view.rs`, `app.rs` (extraer `ConfigEditor`), `config.rs` (`validate`) | Medio-alto | tests de estados y de validación; golden de 3 tamaños |
| U10 | Tecla de recarga completa (UX: doble pulsación, `RECARGANDO…`, `APLICADO`) y etiqueta `↻`/`⟳` por campo | `app.rs` (teclas), `components/footer.rs`, `help_overlay.rs`, `config_view.rs` | Medio (acoplado al mecanismo de recarga del núcleo) | test: doble pulsación, estado tras fallo |
| U11 | Vista pared (`w`), dígitos grandes de 2 tamaños, mosaico de nodos | `views/wall_view.rs` (nuevo), `widgets/big_digits.rs`, `app.rs` (Tab/ViewMode), `i18n.rs` | Medio | tests por tamaño |
| U12 | Quit con confirmación (`ui.confirm_quit`), navegación >9 pestañas, `Espacio` ya no entra a standby | `app.rs` (teclas), `i18n.rs` | Bajo-medio (cambia comportamiento del kiosk; opcional por config) | tests de teclas |
| U13 | Addons de vista: pestaña con marca, ficha en pie, pantalla de transición, restauración y toast de salida | `app.rs`, `ui/components/addon_transition.rs` (nuevo), `header.rs`, `footer.rs`, `main.rs` (suspender/restaurar) | Alto (toca terminal y bucle) | tests de frame de transición; prueba manual en un kiosk como `nodo2` |
| U14 | Retiro de la API `legacy_ctx` (14 referencias) y de `Theme::get`; `Ctx` único | tarjetas, `views/*`, tests | Medio (mucho código, mecánico) | todos |
| T1-T8 | Ver `ui-temas-propuesta.es.md` §6 (temas como datos, claro, noche) | `theme.rs` y adyacentes | Bajo-medio | goldens de equivalencia |

Orden sugerido: U1 -> U2 -> U3 -> U5 -> U4 -> U6 -> U7 -> (T1-T3) -> U8 -> U9/U10 (después del mecanismo de recarga) -> U11 -> U12 -> U13 -> T4-T8 -> U14.

## 11. Pendiente / dudas / ideas (pendientes del proyecto)

- No se pudo verificar el tamaño de la rejilla en `nodo2` ni su `TERM`/`COLORTERM` (sin permisos para leer `/dev/tty1`); kmscon es v10.0.4 (`kmscon --version`). Medir con una sesión local en el kiosk.
- El volcado usa datos sintéticos planos: re-generar con historial real (inyectar 900 muestras con picos) para revisar sparklines y braille.
- Decisión de producto pendiente: unidades (`GB` vs `GiB`), bits vs bytes en red, `Espacio` para standby, confirmación al salir.
- `critical_banner` y `alerts_banner` se solapan en concepto; unificar.
- `Ctx::from_app` y la construcción manual de `Ctx` en `ui/mod.rs:155-165` duplican campos: usar `Ctx::from_app` en `render`.
- `config_view.rs:253` detecta fallo con `starts_with('✗')` o `contains("error")` (frágil en inglés/español): resuelto por el enum `ConfigStatus`.
- `app.rs:1082`: antes `save("config.yaml")` ignoraba `--config` (K8, ya resuelto en el núcleo), pero la UI todavía debería mostrar la ruta real en el mensaje (`GUARDADO en /etc/sentinux/config.yaml`).
- El mosaico de pared y el modo noche dependen de pruebas visuales en un monitor VGA real como el de `nodo2`.


## 12. Estado de implementación

La numeración U1 a U14 de esta sección corresponde a una revisión posterior, que reordena los pasos de la tabla de la sección 10.

| Id | Mejora | Estado | Dónde |
|---|---|---|---|
| U1 | Línea de estado global bajo la cabecera (`● TODO NOMINAL` / `▲ N ATENCIÓN: peor alerta` / `✕ N CRÍTICO`, `k/n NODOS`) | hecho | `components/status_line.rs`, `header.rs` |
| U2 | Pie con prioridades: `?`, `p`, `c` nunca se descartan; las secundarias caen primero | hecho | `components/footer.rs` (`rank`), `i18n.rs` |
| U3 | Medidores escalados al ancho / marcas de umbral | pendiente | `widgets/hud.rs` |
| U4 | `ui.confirm_quit` (defecto `true`): `q`/`Esc` piden otra `q`; `Esc` ya no sale directo | hecho | `app.rs`, `footer.rs` |
| U5 | Vista pared (`w`): lámpara + palabra, CPU, RAM y peor disco en dígitos grandes, 1 a 8+ nodos | hecho | `views/wall_view.rs` |
| U6 | `n` + inicial salta a una pestaña; `0` = décima; con muchas pestañas la cabecera muestra la activa y `3/12` | hecho | `app.rs`, `header.rs` |
| U7 | Glifo de nivel en medidores (`▲ ALTO`, `✕ LÍMITE`; ASCII `^`, `X`) | hecho | `widgets/hud.rs` |
| U8 | Historial de avisos y acciones (`L`/`F2`, 100 entradas, hora, alertas activas arriba) | hecho | `components/history_overlay.rs`, `app.rs` |
| U9 | Perfil `ui.display: vga_ruidoso` (bordes simples, sin reglas ni ecos, contraste de `ink_dim`) | hecho | `ui/mod.rs`, `widgets/hud.rs` |
| U10 | Antigüedad del dato más viejo (`DATOS hace Ns`, en color de aviso si llega tarde) | hecho | `components/status_line.rs` |
| U11 | Cuadro "Abriendo <addon>…" antes de ceder la terminal | hecho | `app.rs` (`take_view_request`), `history_overlay.rs` |
| U12-U14 | Fusión NET+TLM, frescura por tarjeta, retiro de `legacy_ctx` | sin cambios en esta fase | |

### 12.1 Tabla final de teclas (dashboard)

| Tecla | Acción |
|---|---|
| `Tab` / `Shift+Tab` / `←` `→` | pestaña siguiente / anterior |
| `1`-`9`, `0` | pestaña 1-9; `0` = la décima |
| `n` + letra | salta a la pestaña con esa inicial (circular; repetir avanza entre iguales) |
| `w` | alterna la vista pared |
| `L` / `F2` | historial de avisos (↑↓ desplazan, otra tecla cierra) |
| `s` / `Espacio` | salvapantallas |
| `+` `-` | brillo |
| `p` / `/` | preguntar al asistente (cualquier pestaña si está habilitado) |
| `c` | configuración |
| `?` / `F1` | ayuda (también dentro del cuadro de preguntas) |
| `q` / `Esc` | salir, con confirmación (`ui.confirm_quit`) |
| `Ctrl+R` x2 | recarga completa |
| Asistente: `↑↓ j k`, `Enter`/`a`/`x` | elegir / confirmar |
| Preguntas: `Alt+1`-`Alt+4`, `↑↓`, `Enter`, `Esc` | sugerencia directa / elegir / enviar / cancelar |
| Config: `s` / `w` / `Ctrl+S` guardan, `R` relee, `L`/`F2` registro, `Ctrl+R` x2 reinicia | |

Colisiones resueltas: F1 ya no es sugerencia 1 del cuadro de preguntas (ahora `Alt+1..4`); en Config se puede guardar con `w` o `Ctrl+S` además de `s` (que sigue funcionando); `L`/`F2` abren el mismo historial en dashboard y Config.
