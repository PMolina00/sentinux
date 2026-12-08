# Sentinux UI/UX report

**English** | [Español](ui-ux.md)

Development note for anyone contributing to the interface. It is an analysis and proposal report: sections 0 to 11 collect the analysis of the interface as it was right after the DENNŌ redesign (at that time `src/ui/**` had about 12,000 lines, versus about 2,500 before the redesign) and a plan of small steps; section 12 states the implementation status of those steps. The line and file numbers in the analysis sections may not match the current code. Anything marked **[not verified]** or **pending** is an assumption or a pending item of the project. For themes, see `docs/dev/ui-temas-propuesta.en.md`. The examples use a fleet of example hosts (`nodo1` to `nodo4`); `nodo2` is a kiosk with a VGA screen.

## 0. Executive summary: the 10 most valuable improvements

| # | Improvement | Priority | Effort |
|---|---|---|---|
| 1 | **Make use of the space on large screens** (170x48, 227x54): today the SISTEMA (SYSTEM) and ALMACENAMIENTO (STORAGE) cards leave 20 and 10 rows empty; the meters are cut at 24 segments. Scale meters to the width, add a CPU/RAM history with a braille area chart and per-core bars | High | M |
| 2 | **Config editor with state**: "unsaved changes" mark (`*`), counter, confirmation on discard, per-field validation error, a label for which fields require a restart, APLICADO (APPLIED) / RECARGANDO (RELOADING) state | High | M |
| 3 | **Visible freshness**: age of the data and an "obsolete/disconnected" state on every card (weather, agenda, disks, network, nodes) with the `stale` style, not only on nodes | High | M (requires core timestamps) |
| 4 | **Critical banner without burn-in or the 3-row cost**: at 80x24 it takes 12.5% of the screen and the `╱╱╱` stripes are static, also in standby | High | S |
| 5 | **"Wall" view (far view)**: big numbers (CPU, RAM, worst disk) and a node mosaic with the status lamp as the protagonist; legible from 3 m | High | M |
| 6 | **Color blindness and legible standby**: `claro` theme (blue/yellow/orange) + distinct glyphs per level + standby dimming with a minimum contrast (today `ink_dim` falls to 2.2:1) | Medium | S |
| 7 | **Night mode** (amber palette and brightness request) with a schedule | Medium | M |
| 8 | **Themes as data** (user YAML, resolution cache, a single `resolve`) | Medium | M-L |
| 9 | **View addon integration**: tab with a mark, indicator in the footer, "handing over the terminal" transition screen, recovery if the addon fails | Medium | M |
| 10 | **Discoverability**: the footer omits `C CONFIG` at 80x24; add a status segment on the right; per-view help; visible hard-reload shortcut | Medium | S |

Other minor findings in the following sections (swap collected and not shown, RX/TX duplicated between NET and TLM, `NÚCLEOS 0` (CORES 0) and `CARGA 0.00` (LOAD 0.00) if the data is missing, `💾` emoji that misaligns the border).

## 1. UI inventory

### 1.1 Structure (`src/ui`)

| File | Lines | What it draws | Data source |
|---|---|---|---|
| `mod.rs` | 238 | `render()`: resolves theme/icons/i18n per frame (`:128`, `:152`, `:154`), paints the background, critical banner, dispatches by `ViewMode`, scanlines | `App.config`, `App.view_mode` |
| `theme.rs` | 801 | tokens, themes, color modes | config `theme`, `ui.color_mode`, environment |
| `widgets/hud.rs` | 1465 | `HudFrame`, `SegmentMeter`, `StatusLamp`, `Readout`, `HazardBanner`, `Scanner`, `TitleCard`, `kbd`, `truncate_cells`, `cell_width`, `pad_num` | - |
| `widgets/big_clock.rs` | 151 | block digits of the clock | local time |
| `widgets/icons.rs` | 133 | unicode / ascii / nerd icons | `ui.icon_style`, `use_nerd_fonts` |
| `views/dashboard_view.rs` | 467 | Local: header, alerts, 1/2/3 columns (`is_compact`, `WIDE_MIN_WIDTH=180`) | `App.system/disks/network/...` |
| `views/remote_node_view.rs` | 406 | tab of a remote node (system, disks, containers) | `App.remote_nodes[i]` |
| `views/nodes_view.rs` | 478 | grid of all nodes with CPU/RAM/DSK bars and age (`STALE_SECS=30`) | `App.remote_nodes` |
| `views/assistant_view.rs` | 1082 | summary of the day, health, notifications, agenda, tasks, selection | `App.assistant.feed` (feed JSON) |
| `views/standby_view.rs` | 1227 | big clock, rotating pages (nodes, assistant, next event), anti burn-in shift | `App` + `burnin_offset_*` |
| `views/config_view.rs` | 564 | editor with 12 options + 2 buttons | `App.config_draft` |
| `components/header.rs` | 429 | brand, host, uptime, tabs `01 LOCAL │ …`, date, brightness, clock | `App.tabs()`, `brightness` |
| `components/footer.rs` | 189 | contextual keys with priority, or a notice (toast) | `i18n.footer_keys()` |
| `components/help_overlay.rs` | 148 | `?` help | `i18n.help_rows()` |
| `components/critical_banner.rs` | 251 | `WARNING` banner over any view | `app.assist` pending criticals |
| `components/alerts_banner.rs` | 173 | alerts from the `AlertManager` (3 rows) | `alert_manager.active_alerts` |
| `components/ask_modal.rs` | 532 | "Preguntar a OpenClaw" (Ask OpenClaw) modal, 6-turn history, `Scanner` | `assist.ask` |
| `components/system_card.rs` | 515 | CPU, load, temp, cores (4), RAM, Docker, top processes | `SystemMetrics` |
| `components/storage_card.rs` | 195 | 2 rows per disk: data + meter | `Vec<DiskMetrics>` |
| `components/network_card.rs` | 161 | RX/TX, link lamp, ping, 2 sparklines | `NetworkMetrics` |
| `components/trends_card.rs` | 158 | 4 sparklines (CPU, RAM, RX, TX) | `cpu_history`, `ram_history`, `rx/tx_history` |
| `components/remote_nodes_card.rs` | 228 | mini-card: 2 rows per node | `RemoteNodeMetrics` |
| `components/addons_card.rs` | 241 | results of data addons (cap of 3) | `addons_data` |
| `components/weather_card.rs` | 183 | current weather | `WeatherData` |
| `components/calendar_card.rs` | 184 | upcoming events | `CalendarData` (`events.yaml`) |

Tab layout: `Local`, `Remote(i)` per node, `Nodes`, `Assistant` (`app.rs: Tab`, `tabs()` rebuilds a `Vec` per call, `header.rs:105,149`).
Modes: `Dashboard`, `Standby`, `Config` (`app.rs:168`).

### 1.2 What each card shows

| Card (code) | Shows | How it is drawn | Observations |
|---|---|---|---|
| SISTEMA (SYSTEM) `SYS.01` | CPU % (meter), load 1/5/15, temp, number of cores and the first 4, RAM % + used/total/cache, Docker, top 4 processes with PID/CPU/MB | `SegmentMeter` 8-24 segments (`hud.rs:338`), `Readout` | Does not show swap (`swap_*` is collected in `models/system.rs:32-35`, 0 uses in `src/ui`); load not normalized by number of cores; only 4 cores; no history although `cpu_history` exists |
| ALMACENAMIENTO (STORAGE) `STO` | per disk: local/network icon, label, mount point, used/total, free, temp, meter | 2 rows per disk (`storage_card.rs:46`) | Inaccessible disk -> FALLO (FAILURE) lamp + unlit meter (good). A disk with `💾` (width 2) misaligns the right border in the 80x24 dump (see 1.4) |
| RED (NETWORK) `NET` | RX/TX with unit, EN LÍNEA (ONLINE)/FALLO lamp, ping, interface, 2 sparklines | Auto-scaled `Sparkline` | Scale not indicated: two different sparklines look comparable and are not |
| TENDENCIAS (TRENDS) `TLM` | CPU, RAM (% with 0-100 scale), RX, TX | `Sparkline` per series | Duplicates RX/TX of NET when both are visible (wide dashboard and 2-column one with height >= 40) |
| NODOS (NODES) `NOD` | per node: lamp, name, ping, CPU/RAM/disk, error | 2 rows per node | Age of the data only in `nodes_view` |
| CLIMA (WEATHER) `WX` / AGENDA `CAL` | weather, feels-like, humidity, wind / events from `events.yaml` | text | No age of the data or "no network" lamp |
| ADDONS `ADD` | title, status and metrics of each addon | text | Cap of 3 (architecture §7.6) |
| Header | brand, host, uptime, tabs with node lamp, date, brightness, time | line | At 170 cols: dense, but legible |
| Assistant | summary, health (lamps), notifications, agenda, tasks | 4 `HudFrame` | Selection with `j/k`, actions `a`, `x` (double), `p` ask |
| Standby | big clock + rotating pages | `big_clock` | See section 4.3 |

### 1.3 Reference dumps (test data from `tests.rs`)

They were generated with `TestBackend`. The existing tests have `dump_screens` and `dump_modal` marked `#[ignore]`:
```
cargo test --release dump_screens -- --ignored --nocapture      # Local/Nodes/Assistant en 80x24, 120x40, 227x54
cargo test --release dump_modal  -- --ignored --nocapture       # modal de preguntas 120x40
```
`SIZES` in `src/ui/tests.rs:17` is `[(80,24),(120,40),(227,54)]`: **it does not include 170x48** (the estimated size of a kiosk such as `nodo2`). For this report a dump test (170x48, all tabs, help, standby and config) was temporarily added and then reverted; **proposal (step 1 of the plan)**: add 170x48 to `SIZES` and a permanent `dump_all`. The test data is flat (no real history, RX/TX at 0), which is why the charts come out empty; it is not representative of real movement.

**Local 80x24** (compact: system + storage + nodes; with an active critical):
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
What can be seen: (a) the critical banner eats 3 of 24 rows; (b) `C CONFIG` is missing from the footer; (c) the `💾` emoji makes the disk line one character wider in the dump (`TestBackend` counts 2 cells and the border shifts); (d) the system card with `NÚCLEOS 0` and `CARGA 0.00` when the data is missing (test data) does not distinguish "zero" from "no data".

**Local 170x48** (2 columns; wide starts at 180): excerpt, the left column is left with ~28 empty rows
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
(The full dump is in section 1.3 of the repo with the command above; it was shortened here for legibility.) The meter is 24 cells wide even though the card is 80 wide.

**Nodes 170x48**: 3 cards of ~54 columns; each one uses 14 rows out of 38 (the rest is empty), 24-segment meters. **Config 80x24**: 12 options + 2 buttons, the "GUARDAR" (SAVE) row is just one more row of the list (see 5). **Standby 80x24**: assistant page with the full critical banner on top.

### 1.4 Inventory findings (with references)

| Finding | Ref. |
|---|---|
| `SegmentMeter` limits to 8..24 segments | `hud.rs:338` |
| Fixed thresholds 0.75/0.9 (`SegmentMeter::new`), fixed temperatures 75/85 (CPU) and 50/60 (disk); they do not even read the `alerts` thresholds from the config | `hud.rs:282`, `system_card.rs:197,205`, `storage_card.rs:108` |
| Swap collected, never shown | `models/system.rs:32-35` |
| RX/TX in NET and in TLM | `network_card.rs:62-96`, `trends_card.rs:35-62` |
| RX/TX sparklines with no indicated scale (autoscale) | `network_card.rs:84-96` |
| `mark_active` repaints the SISTEMA frame "after the fact" because the `_ctx` cards do not receive `active` | `dashboard_view.rs:78-103` |
| Two card APIs (legacy `render_x` with `&Theme,&Icons,...` and `render_x_ctx`): 14 references to `legacy_ctx`, which fixes `jp: false` and `color_mode: TrueColor` | `system_card.rs:22` |
| `tabs()` is rebuilt per call (several per frame) | `header.rs:105,149`, `app.rs:278` |
| Fixed `STALE_SECS=30` even though the node interval is configurable | `nodes_view.rs:20` |
| `anim_frame()` calls `chrono::Local::now()` in every `Ctx` and `legacy_ctx` | `ui/mod.rs:64` |

## 2. Charts and data

### 2.1 What is missing / what is superfluous

| Data | State | Proposal |
|---|---|---|
| Swap | collected, hidden | line `SWAP 0.0 / 2.0 GB` under RAM, only if `swap_total > 0`; visual alert if > 50% sustained (a sign of memory pressure) |
| Normalized load | `CARGA 0.42 0.30 0.20` with no reference | show `CARGA 0.42 (11% de 4 núcleos)` (LOAD 0.42 (11% of 4 cores)); tone according to load/cores |
| Cores | only the first 4 | mini-bar per core (`▁▂▃▄▅▆▇█`) for all up to 16; with 4 cores, 4 wide columns |
| CPU iowait / disk IO / network errors | not collected | **[new, requires a collector]** at least disk IO (MB/s) and iowait: they explain "slowness" that CPU% does not |
| Processes | top 4 with PID | PID is superfluous for distance reading; replace with a mini-CPU bar and a longer name; in wall mode, hide the table |
| Age of the data | only nodes | all sources (weather, agenda, disks, feed) with `hace N min` (N min ago) |
| Temperatures | CPU and disk with a fixed threshold | per-host configurable thresholds (`thresholds.cpu_temp_warn/crit`) |
| Uptime/host | header | OK |
| NÚCLEOS 0 / CARGA 0.00 | misleading when there is no data | use `----` and the `stale` style if the collector has not yet delivered |

Superfluous: `PID` and MB in the processes on wall screens; the double RX/TX NET+TLM (unify into a single "RED" card with areas).

### 2.2 Charts that are more legible from a distance

1. **Segmented meter that scales** (`ui.meter_max_segments`, default 40; with extra width, a separator every 10 segments). Today 24 fixed in an 80-column card.
2. **Visible thresholds on the meter**: mark with `┊` at 75% and 90% (where they change color). "Almost there" can be read without reading the number.
3. **Braille area chart** (2x4 dots per cell: resolution of 8 levels per row x 2 columns per cell) for CPU/RAM: 3-4 rows high = 24-32 levels, threshold lines drawn dotted. Implemented with `ratatui::widgets::Canvas` + `Marker::Braille` or with a custom `BrailleChart` (less costly). For 900 samples at 1 s: resample to `width*2` columns (max/mean per bucket).
4. **Explicit scale** on each network chart: `RX ▁▂▅▇ (máx 12,4 MB/s)` (max 12.4 MB/s); same scale for RX and TX (to compare them) or a `escala propia` (own scale) notice.
5. **Mini-heatmap per node** (nodes and wall): a row of N cells colored with `ramp` (last N minutes of CPU), one cell = 1 minute; "which node was hot" is visible without reading numbers. Remote nodes keep `REMOTE_HISTORY_LEN=180` samples every 5 s, enough for 15 min.
6. **Big digits** (`big_clock` already exists) for 1-3 key figures in wall mode (section 6).

### 2.3 Sketches per card

**SISTEMA (170x48, 82-wide column)** — history + cores, no empty rows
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
Notes: 1-cell-high lines for CPU/RAM on small screens (they already exist today); the braille history only if `inner.height >= 14`. A level word (`▲ LÍMITE`) per hot core, not only color.

**ALMACENAMIENTO** — bar with threshold and trend
```
┏━ ALMACENAMIENTO ─────────────────────────────── STO ━┓
┃ /          100.0 GB  ▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱┊▱▱┊▱▱  43%   libre 57.0 GB  ┃
│ /almacen   3.6 TB    ▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰┊▱▱  93% ▲ LÍMITE  libre 252 GB │
│ nfs:nube   ▱▱▱▱▱▱▱▱  ✕ INACCESIBLE · hace 4 min                              │
┗━────────────────────────────────────────────────────┛
```
One row per disk (today 2) when the width is >= 100: the label, the bar, the % and the word fit on one line. With a smaller width the 2-row format is kept. Order: worst first (fullest or inaccessible). Temperature only if it exceeds the threshold or with `ui.show_disk_temp`. Replace the `💾` emoji with a width-1 glyph (see 6).

**NETWORK + TRENDS unified**
```
┏━ RED ───────────────────────────────────────────────── NET ━┓
┃ ● EN LÍNEA  eth0   PING 0014 ms ▁▂▁▁▃▁                                   ┃
│ ↓ 12.4 MB/s  ⣀⣀⣠⣴⣶⣿⣿⣷⣤⣀⣀⣠⣴⣶⣶⣤⣀   máx 38 MB/s                          │
│ ↑ 0.9 MB/s   ⣀⣀⣀⣀⣠⣤⣀⣀⣀⣀⣀⣀⣀⣠⣴⣤⣀   (misma escala)                         │
┗━───────────────────────────────────────────────────────┛
```
TLM is removed from the column when NET already shows RX/TX; TLM stays for CPU and RAM (or is merged into SISTEMA as above).

**NODES (nodes_view, 170x48)** — mosaic with heartbeat
```
┏━ NODO3 SERVER ───────────────── NOD.02 ━┓
┃ ● EN LÍNEA   ping 0003 ms · visto hace 2 s ┃
│ CPU ▰▰▰▰▰▰▱▱▱▱▱▱ 42%  ⣀⣠⣴⣶⣴⣠⣀           │
│ RAM ▰▰▰▰▰▰▰▰▱▱▱▱ 61%                     │
│ DSK ▰▰▰▰▱▱▱▱▱▱▱▱ 43%   /almacen 93% ▲     │
│ 15 min  ▁▁▂▂▃▃▅▅▇▇▅▃▂▁  (heatmap ramp)    │
│ ● jellyfin  ● adguard  ○ plex (parado)    │
┗━─────────────────────────────────────────┛
```
Each card fills its height; the content grows (list of containers/services) instead of leaving 24 empty rows.

**WEATHER and AGENDA**: show `actualizado hace 12 min` (updated 12 min ago) in the card header and dim with `stale` if > 2x the collector interval (3600 s for weather). With spare height (170x48: 7 empty rows), add a 12 h / next-day forecast (data already available in the weather API **[not verified]**).

### 2.4 Visual hierarchy and density

- A single focus per screen: today the SISTEMA frame goes "active" (`signal` corner brackets). From a distance the eye should go first to the **global state** (big lamp), then to the worst number, then to the detail. Proposal: a *global status line* under the header: `● TODO NOMINAL` (ALL NOMINAL) / `▲ 1 ATENCIÓN: disco /almacen 93%` (1 WARNING: disk /almacen 93%) / `✕ 1 FALLO: nodo4 sin datos` (1 FAILURE: nodo4 no data). It is the compact version of the critical banner and does not take 3 rows.
- Density: compact (<100x28) already works; medium (100-179) leaves empty space; wide (>=180) fixes 3 columns but nodo2 (170) falls into 2 columns: the `WIDE_MIN_WIDTH=180` design **does not serve nodo2's monitor** (170 < 180). Lower the threshold to ~160, or make it depend on whether all columns exceed 52 cells of usable width.
- Percentage heights (`Percentage(46/32/22)`) cause gaps; prefer `Constraint::Min`/`Fill` with content that grows.

### 2.5 Units and formats

| Case | Today | Proposal |
|---|---|---|
| Disk bytes | `43.0 GB` / `3.6 TB` (powers of 1024, decimal labels) | use `GiB/TiB` only if precision is wanted; or keep `GB` but document it; consistent across the whole UI. **Pending user decision** |
| Network rates | `NetworkMetrics::format_rate` | add an optional bits mode (`Mb/s`); always show with fixed width (`  12.4 MB/s`) so the layout does not "jump" |
| Relative time | `visto hace 0 s`, `hace N s/min` | unify: `<5 s` = "ahora" (now); `s` up to 90 s; `min` up to 90 min; `h` after that |
| Percentages | `42.0%` in the meter and `42 %` in Readout | a single format (no decimal on screen; decimal only in a detail config) |
| Ping | `0003 ms` (zero-padded, DENNŌ style) | OK; keep |
| No data | `----` (ping), `0.00` (load) | `----` always, with the `stale` style |
| Load | 3 fixed decimals | `1.68` with percentage per core |

### 2.6 Stale, disconnected states and alerts

State: only nodes and the assistant show freshness. Proposal for a single model (a `fetched_at: Option<Instant>` field per collector in `App`, core):

| State | Condition | Presentation |
|---|---|---|
| Fresh | age <= 1.5 x interval | normal |
| Delayed | age 1.5-3 x | card header with `hace N s` (N s ago) in `caution` |
| Stale | age > 3 x, or collector error | content with `stale` (ink_dim + italic), `line` frame, word `OBSOLETO`/`STALE`; the data is not hidden (the last value is served) |
| Disconnected | node/network not responding | FALLO lamp + `sin datos desde HH:MM` (no data since HH:MM) |
| No data | there never was any | `----` and `ESPERANDO` (WAITING) |

Alerts (`alerts_banner`, 3 rows, `AlertManager`) and criticals (`critical_banner`) are two different mechanisms that look alike. Proposal: a single visual hierarchy (level INFO < AVISO (WARNING) < CRÍTICO (CRITICAL)) with the same plate and a single zone. The `╱╱╱` stripe only for CRÍTICO; AVISO uses one row.

## 3. Themes and color accessibility

Full design in `docs/dev/ui-temas-propuesta.en.md`. The essentials for this report:

- There are already semantic tokens and 24/256/16/mono degradation. The hardcoded colors outside `theme.rs` are 3 (`ui/mod.rs:229-230`, `standby_view.rs:1036`): the color migration is essentially complete.
- Missing: themes as data, a resolution cache (today `Theme::resolve` per frame, 2 times with a critical banner), a palette suitable for color blindness, night mode, contrast verified also on accents and in standby (`ink_dim` at 2.2:1).
- 3.3 **Shape redundancy** (theme-independent, the cheapest accessibility improvement): a glyph per level in the meters — `▰` normal, `▲▰`/`!` prefix on caution, `✕` on critical; in ascii `#`, `!`, `X`. The word `ALTO/LÍMITE` (HIGH/LIMIT) already exists; adding the glyph makes it visible even with 16 colors.
- `claro` (blue/yellow/orange) as a selectable theme, and `ui.color_vision: normal|deuteranopia|protanopia|tritanopia`, which adjusts `nominal/caution/alert` and the ramp **[proposed, requires more study]**.

## 4. UX: navigation, discoverability and feedback

### 4.1 Keyboard (summary of `app.rs:840-960`)

| Context | Keys |
|---|---|
| Dashboard | `Tab/Shift+Tab`, `←/→`, `1-9`, `s`/`Space` standby, `+/-` brightness, `c` config, `?`/`F1` help, `q`/`Esc` **quits the program** |
| Assistant | `j/k`/`↑↓` choose, `Enter/a` confirm notification, `x` task (double press), `p`/`/` ask, `Esc` cancels confirmation |
| Config | `↑↓/jk` move, `←→/hl` change, `Enter/Space` change or save, `s` save, `Esc/q` discard without asking |
| Standby | any key wakes up |

Problems:
1. `q`/`Esc` on the dashboard closes the kiosk (architecture K13). With a physical keyboard on nodo2, an accidental `Esc` ends the wall session. Proposal: ask for a double press (`q` again within 2 s, with a notice in the footer) like the `x` pattern on tasks; option `ui.confirm_quit: true`.
2. `1-9` only reaches 9 tabs; with N nodes + Nodes + Assistant + view addons it goes past 9. Proposal: `0` = last, `g` + number, or a letter per tab; view addons use their `key` (contract v1).
3. `s`/`Space` enters standby: `Space` is easy to press by accident. Keep `s`, remove `Space` or require it with `Enter`.
4. Config: `Esc` and `q` discard changes without warning; `Enter` on a field changes it (+1) while on a button it saves, mixed behaviors.
5. The Config indices are hardcoded (`13`, `12`) in `app.rs:937,942,963` and `config_view.rs:25-27` (`ITEMS`, `SAVE_IDX`): adding a field requires touching four places. Proposal: a list of field definitions (see 5.4).

### 4.2 Discoverability

- The footer truncates by priority (`footer.rs:13-27`); `c` (config) has `rank=8` and disappears first: at 80x24 `C CONFIG` is no longer visible.
- The `?` help is modal, one screen long, and any key closes it. At 80x24 with ~24 help rows it gets cut (`help_rows()` has ~22 rows plus borders).
- Proposals: (a) right segment of the footer with **status** (`NODOS 2/3 · DATOS hace 1 s · v0.3.0`) (NODES 2/3 · DATA 1 s ago · v0.3.0); (b) contextual help per view (Config explains its own keys; today the Config footer is different but the help does not pick it up); (c) higher rank for `c` and for the reload key; (d) a one-time welcome message ("pulsa ? para ayuda" — press ? for help) during the first 20 s after the kiosk starts, outside the burn-in.

### 4.3 Standby and anti burn-in

`app.rs: check_idle_timeout` shifts the content `burnin_offset_x = (x+1) % 3` and `y = (y+1) % 2` **every 60 s**: an amplitude of 2 cells in X and 1 in Y. Observations:
- With an 8x16 px font that is 16 px and 16 px of travel: enough to spread the wear of thin lines, but **not** for large blocks of color (the block clock) or the `╱` stripe that spans the whole width.
- The critical banner **is neither shifted nor dimmed in standby** (on purpose: it must be seen), and it is a fixed 3-row band with a saturated color: it is the worst case for burn-in on an old all-in-one VGA screen (CRT/LCD, nodo2). Proposal: in standby, the banner uses a shift (the `╱╱╱` pattern advances 1 cell every few seconds, "marquee"), a slow blink of the text (every 2 s) and reduces its height to 1 row after 5 min without acknowledgment; the saturated colors become `alert_soft` + `alert` text.
- Move the offset to a different pattern every hour (3x3 orbit), and randomize the order of the rotating pages.
- Dimmed standby with a 55% mix leaves `ink_dim` at 2.2:1; the date and the labels cannot be read from 3 m. See the `Standby`/`Night` levels in the themes proposal.
- `ui.scanlines` is `false` by default and that is correct for LCD; with the analog noise of VGA it may improve the feel but lowers legibility.

### 4.4 Action feedback

Today: the footer replaces the keys with a notice (`toast`) for a few seconds (`footer.rs:67-86`) with a `FALLO`/`PRECAUCIÓN` (CAUTION) lamp; assistant action is optimistic with rollback; `x` asks for confirmation. Missing: a **success** notice (OK in `nominal`), progress for long operations (asking the assistant already has a `Scanner`), and a log of the last N notices (key `!` or `n` to see the history; today a 3 s error is lost if nobody is looking at the screen).

## 5. Config view: UX design

### 5.1 How it is today
`config_view.rs`: a single 14-row form (12 options + GUARDAR + DESCARTAR (DISCARD)). Booleans `[ OFF │ ON ]`, lists `‹ valor ›` that rotate with ←/→, theme with a 6-color sample. `config_draft` is edited; `save_and_apply_config` (`app.rs:1081`) **always writes `config.yaml`** (it ignored `--config`; finding K8, already resolved: it now saves to the `--config` path, see `kiosk-runtime.en.md`), updates `config` and `screensaver_timeout` and leaves a one-line message. Only 12 fields out of ~40; nodes, assistant token, intervals, `ui.jp_echo`, `ui.scanlines`, `ui.paint_background`, `ui.color_mode` are not editable. There is no validation (values come from closed lists), no indication of what changed, nor of what requires a restart. They are not applied: theme/icons/borders are read from `config` per frame (the change is seen on return), but collectors, nodes, addons and the collectors' language are not.

Requirement: on saving, the app reloads with the complete new config, or there is a full-reload button (mechanism already implemented, see `kiosk-runtime.en.md`). What follows is the UX of that mechanism.

### 5.2 States the UI must show

| State | Condition | Presentation (header of the SYS.CFG plate) |
|---|---|---|
| Clean | draft == config | `SIN CAMBIOS` (NO CHANGES) in `ink_dim` |
| With changes | draft != config | `PRECAUCIÓN` lamp + `3 CAMBIOS SIN GUARDAR` (3 UNSAVED CHANGES); each changed field with `*` and the previous value dimmed: `TEMA  * ‹ nord › (era sec9)` (THEME * ‹ nord › (was sec9)) |
| Validation error | some field is invalid | `FALLO` + `2 ERRORES` (2 ERRORS); blocks GUARDAR; row marked and message below |
| Saving | write/reload in progress | `PROCESANDO` (PROCESSING) lamp + short `Scanner`; keys blocked |
| Applied | reload completed | `APLICADO  config v7 · 21:31:07` in `nominal`; the `*` disappear |
| Partially applied | saved but some fields ask for a restart | `GUARDADO · REINICIO PENDIENTE: puerto del agente` (SAVED · RESTART PENDING: agent port) in `caution` |
| Write/reload error | full disk, invalid YAML, reload rejected | `FALLO` + message; the draft is kept; nothing is lost |

The result message (`config_status_message`, today a `String` with a `✓/✗` prefix that the view inspects with `starts_with`, `config_view.rs:253`) becomes an enum `ConfigStatus { Clean, Dirty(usize), Invalid(Vec<FieldError>), Saving, Applied{version, at}, NeedsRestart(Vec<&str>), Failed(String) }`.

### 5.3 Sketch (120x40)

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

Rules:
1. **Sections** (INTERFAZ (INTERFACE), BRILLO (BRIGHTNESS), NODOS, ADDONS, ASISTENTE (ASSISTANT), AVANZADO (ADVANCED)) instead of a 14-row list; `Tab`/`Shift+Tab` switches section. At 80x24 one section is shown at a time.
2. **Each field declares an "apply policy"**:
   - `Live` (no label): applied instantly in the preview and on saving (theme, icons, borders, clock, `jp_echo`, `scanlines`).
   - `↻ al guardar` (on save): requires reloading collectors or internal state (brightness, nodes, addons, language, `color_mode`, intervals). The reload is done by the "apply full config" mechanism.
   - `⟳ requiere reinicio` (requires restart): changes the process cannot apply without restarting (agent port, `--config` path, `listen`). After saving, `REINICIO PENDIENTE` is shown and, if the kiosk runs under systemd, a `[ REINICIAR SENTINUX (R) ]` button with a double press.
3. **Live preview of theme/icons/borders**: when moving `←/→` on TEMA, the Config screen itself is painted with the candidate theme (the `draft` already has the value; `Theme::resolve(draft.theme)` in this view's render). `Esc` reverts. It does not touch the rest of the app until saved.
4. **Per-field validation** (function `validate(&AppConfig) -> Vec<FieldError>` in `config.rs`, not in the view): ranges (`brightness 0-100`, `standby <= active`), formats (node URL, port), existence of the theme (with a warning), non-empty tokens if the feature is enabled. The view paints the error on the row and blocks GUARDAR; `Enter` on GUARDAR with errors jumps to the first invalid field.
5. **Confirmations**: discarding with changes (`¿DESCARTAR 3 CAMBIOS? [Y]/[N]` (DISCARD 3 CHANGES?), `Esc` again discards), quitting the app with a dirty Config (`q` does not quit), and full reload with a double press (`Ctrl+R`, same as `x` on tasks). Saving does not ask for confirmation.
6. **Secret fields** (tokens): displayed masked `••••3f2a` (last 4), edited in a separate text field, never printed in the footer or in logs.
7. **Text/number editing** (port, nodes): field with a cursor, per-key validation, `Esc` cancels the field (not the screen). Nodes are edited in a list subscreen (add/delete/edit name, URL, token, `alert_on_disconnect`).
8. **After saving**: the UI shows `APLICADO` only when the reload mechanism confirms that the new config is in use (version incremented); until then `GUARDANDO` (SAVING). If the reload fails, the active `config` stays as it was and the reason is explained (invalid YAML, duplicate node...).
9. **Full reload (key)**: `Ctrl+R` from any view (also uppercase `R` on the Dashboard), with a double press and a footer notice: `R de nuevo para recargar toda la configuración` (R again to reload the whole configuration). During the reload: a screen with `Scanner` and `RECARGANDO…`, without going through a blank terminal; when finished, toast `APLICADO config v8`. Register the key in `help_rows()` and in the footer with a high rank.
10. The reload button also appears in Config as its own action (`RECARGA COMPLETA` (FULL RELOAD)) for whoever edits `config.yaml` by hand over SSH and wants the kiosk to re-read it without saving from the UI.

### 5.4 Form data model (recommended refactor)

Replace the `match idx { 0 => ..., 13 => ...}` in `adjust_config_item` and in the keys with:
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
A table `FIELDS: &[Field]` generates the rows, the navigation and the validation; adding a field is one line. It can be migrated field by field without changing the visible behavior.

## 6. "Wall" mode (distance reading, new view)

The nodo2 kiosk is looked at from afar. Proposal for a `WALL` tab/mode (key `w`, or as the kiosk's default view through `ui.default_view`), with two digit sizes (the current `big_clock` and a smaller 3x5 one) and no tables.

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
   │ DSK /almacen  │         │ DSK 43%       │        │               │
   │ ▰▰▰▰▰▰▰▰▱ 93%▲│         │ ▰▰▰▰▱▱▱▱▱     │        │               │
   └───────────────┘         └───────────────┘        └───────────────┘
 RED ↓ 12.4 MB/s ↑ 0.9 MB/s     TEMP 58°C     CONTENEDORES 6/6   PING 0014 ms
```
- Each node's **status lamp** paints the background of its tile with `*_soft` (dim green/dim amber/dim red): the state is recognized by a patch of color before reading.
- At most 3 numbers per tile; every critical number in big digits (3 rows high minimum).
- A single focus: the worst tile gets a `signal`/`alert` border and active corner brackets.
- Small texts (< 3 cells high) must not be necessary information.
- The critical banner is reduced to the global status line (1 row) with the plate.
- `nodes_view` is reused (it already has per-node cards), swapping the content for big digits and a heatmap; the work is in `widgets/` (digits in 2 sizes).

## 7. Render performance on a weak CPU (pointing out only)

Redrawing is 1-2 fps at rest and 4 fps with animation (250 ms tick); ratatui's diff limits the bytes per frame. Points to watch (nothing was measured; **[not verified]**: there are no CPU profiles on Atom/E1-1200):

| Point | Ref. | Estimated cost |
|---|---|---|
| `Theme::resolve` per frame (+ again for the critical banner, + one per theme sample in Config) | `ui/mod.rs:128,204`, `config_view.rs:143` | ~30 colors, `map_colors` + `mix`: microseconds, but avoidable with a cache |
| `I18n::new`, `Icons::from_style` per frame | `ui/mod.rs:152-154` | they rebuild structs with `&'static str`; cheap, probably no heap |
| `app.tabs()` rebuilds a `Vec<Tab>` several times per frame | `header.rs:105,149`, `app.rs:278` | small allocations per frame |
| `format!`/`String` per text cell in every card (`format!` appears ~190 times in `src/ui`) | all cards | tens of allocations per frame; with ratatui's diff only what changed is written, but the computation is repeated |
| `Span::styled(on.repeat(lit), ...)` per meter (`hud.rs`) | `SegmentMeter::line` | 2 `String` per meter; with 40 segments and 6 meters it is irrelevant |
| `Sparkline` with a `Vec<u64>` copied on every frame (`tail`, `tail_u64`) and `NET_HISTORY_LEN=900` | `network_card.rs:93`, `trends_card.rs:70` | copies up to ~`width` values x 4 series: fine |
| Proposed braille chart: resampling 900 samples per frame | proposal | compute once per second and cache the row of dots; not per frame |
| Full-screen background `ratatui::Block` + `Clear` per popup | `ui/mod.rs:132` | ratatui diffs; the first frame writes everything |
| `anim_frame()` with `chrono::Local::now()` in every `Ctx`/`legacy_ctx` | `ui/mod.rs:64` | `localtime` with TZ; compute once per frame and store it in `Ctx` |
| Scanlines walk the whole buffer every frame | `ui/mod.rs:219-236` | O(w*h) per frame, only if `ui.scanlines`; ok |

Conclusion: for the current UI there is no evident bottleneck in render; the risks are in what is proposed to be added (braille, heatmaps, resample cache) and in the loop (K1), which blocks the render. Measure with `perf`/`strace -c` on nodo1 before and after each phase.

## 8. Accessibility and i18n

| Topic | Finding | Proposal |
|---|---|---|
| Cell width | `truncate_cells`/`cell_width` already measure by grapheme with `unicode-width` (`hud.rs:21-47`) | Verify that NO cuts by `chars()` remain: `rg "chars\(\)\.take\|\.chars\(\)\.count" src/ui` |
| Width-2 emoji | `💾` in the disk icon (`widgets/icons.rs`) misaligns the right border in the dump | Replace "unicode" icons with width-1 glyphs (`◼`, `▣`, `⛁` depending on the font) or add a test that measures the width of all icons |
| Nerd Fonts on/off | `effective_icon_style` gives priority to `use_nerd_fonts` over `ui.icon_style` (`ui/mod.rs:57`): two options for the same thing; in Config `icon_style` and `use_nerd_fonts` are written together (`app.rs:975`) | Remove `use_nerd_fonts` from the UI (keep it only for read compatibility) |
| Kmscon without fallback fonts | PLAN_UI_DENNO: Japanese echoes disabled by default; correct | OK. Nerd icons with kmscon require an installed font on nodo1/nodo2 **[verify on nodo2]** |
| Text that does not fit | The footer truncates by priority, the header truncates names, the help overlay cuts with `…` | Add tests with long host names (>=32) and 80 columns in the header: `render_header` at 80x24 with 5 tabs already uses abbreviations (`NODO3` vs `NODO3 SERVER`) |
| i18n | `i18n.rs` with `Language::{Es,En}` enums and strings in `match`; some strings are in the render (`"ERROR"`, `"GUARDADO"/"SAVED"` in `config_view.rs:263`, `LAMP` words in `hud.rs`, `ALTO/LÍMITE` in `hud.rs:300`) | Move all strings to `I18n`; a test that checks that no visible string is outside `i18n.rs` (except codes such as `SYS.01`) |
| Dates/times | `LUNES, 9 DE NOVIEMBRE DE 2026` | Already translated; 24 h format |
| Contrast | see themes | `ink_dim` at 2.2:1 in standby; `neotokyo` signal/selection 3.66 |
| Color only | lamps and meters carry a word (DENNŌ rule) | Add a glyph per level; test the mono theme with `NO_COLOR=1` |
| Keyboard | everything is operable by keyboard (there is no mouse) | ok; document that there is no mouse |
| Small screen | `is_compact` (<100 cols or <28 rows) | No nodes or assistant in compact; add an indicator `+2 tarjetas ocultas · pestaña 04` (+2 hidden cards · tab 04) |

## 9. View addon integration (gallery)

According to contract v1 (architecture §7): `kind: view`, `key`, `command`; the core pauses keyboard and render, leaves raw mode and the alternate screen, launches the executable inheriting the TTY and waits, then restores and redraws. **[It must be prototyped under kmscon before fixing the design; what follows is the visible part.]**

### 9.1 Tab, key and indicators
- View addons appear in the header after the system tabs, with a "hands over the terminal" mark: `06 GALERÍA ⧉` (ASCII: `06 GALERIA [>]`). Choose it with its key (`g`) or with `Tab` + `Enter`: **it is not entered by merely moving focus** (avoids handing over the terminal by accident).
- In the footer: new chip `[G] GALERÍA`, high rank when the addon is active; in the help, an `ADDONS` section with its keys.
- If the addon is missing or `requires.bins` is not met: the tab is shown dimmed with `FALTA mpv` (mpv MISSING) and `Enter` explains what to install (it only shows the text, it does not install).
- Key conflict: the core reserves its own (`q ? c s + - j k p a x / 1-9 h l`); an addon with a reserved `key` is rejected on load with a visible notice in Config > ADDONS.

### 9.2 Transition screen (handing over the terminal)
Before leaving the alternate screen, a ~600 ms farewell frame (without blocking collectors):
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
On return (exit codes):
- `0`: clear the screen, force a full redraw, resume the keyboard (discard keys accumulated during the addon) and toast `VOLVISTE DE GALERÍA` (YOU RETURNED FROM GALERÍA).
- Non-zero or signal: `FALLO` toast with the code and the first lines of `stderr` (truncated); never leave the kiosk on a black screen.
- If the addon hangs: a safety timer (`max_runtime_sec` in the manifest, by default unlimited for interactive ones but with a "core-reserved" key combination that kills the addon, e.g. 3x quick `Esc`, intercepted by a TTY proxy **[to be designed]**).
- Criticals that arrive while the terminal is handed over cannot be drawn: on return the pending critical banner is shown and, if the addon is the photo gallery, offer `ui.addons.interrupt_on_critical`, which terminates the addon when a critical arrives **[product decision]**.
- Anti burn-in with an addon on screen: the responsibility passes to the addon (document it in `ADDONS_GUIDE.md`); the core keeps the `standby_timeout` and may terminate the addon for inactivity (`idle_kill_after`).

### 9.3 Status in the footer and header while an addon runs in the background
If embedded view addons are ever implemented (pty + emulator): a `⧉ GALERÍA ACTIVA` (GALERÍA ACTIVE) indicator in the header and the return key. **Not recommended for the first version** (more memory, a new dependency).

## 10. Implementation plan (small, independent steps)

Intended to be executed **after** integrating the core changes (config reload, non-blocking loop, per-collector timestamps). Each step leaves `cargo test --release` and `cargo clippy --release` green and compiles on Linux (build machine). Steps U1-U5 and T1-T3 change nothing visible or are strictly additive.

| Step | What | Files | Risk | Tests |
|---|---|---|---|---|
| U1 | Add `(170,48)` to `SIZES` and create a permanent `dump_all` (all tabs/modes/sizes); add a test that no "unicode" icon has a width != 1 | `src/ui/tests.rs`, `widgets/icons.rs` (if `💾` must change) | Low | the new ones |
| U2 | Footer: raise the `rank` of `c` and of reload; right status segment (nodes online, age of the last data). Help: new reload/quit rows | `components/footer.rs`, `i18n.rs` | Low | footer tests 80x24 |
| U3 | `SegmentMeter`: configurable maximum (default 40), `┊` threshold marks, level glyph (`▲`, `✕`; ASCII `!`, `X`) | `widgets/hud.rs` | Low | `hud.rs` tests + dumps |
| U4 | Global status line under the header and critical banner reducible to 1 row at 80x24; in standby, banner with shift and blink | `components/critical_banner.rs`, `views/dashboard_view.rs`, `ui/mod.rs` | Medium (changes content height; the `height_is_unchanged` height tests must be updated) | banner tests |
| U5 | Show swap, normalized load and all cores as mini-bars; `----` instead of zeros when there is no data | `components/system_card.rs`, `models/system.rs` (helper) | Low | system_card tests |
| U6 | Adaptive layout: lower `WIDE_MIN_WIDTH` to 160, `Fill` instead of percentages; cards that grow with the space (processes, disks on one row, containers) | `ui/mod.rs`, `views/dashboard_view.rs`, `nodes_view.rs`, cards | Medium | snapshots per size |
| U7 | NET+TLM merge, explicit scale, braille area chart (new `widgets/braille_chart.rs`) with cached resampling | `components/network_card.rs`, `trends_card.rs`, new widget | Medium | widget test, fixture with real history |
| U8 | Freshness per card: `Freshness` enum + `stale` style in weather/agenda/disks/network/addons; `hace N` text in the card header | `components/*_card.rs`, `models`, `app.rs` (reads core timestamps) | Medium (depends on the core's timestamps) | tests with fake time |
| U9 | Config: `ConfigStatus` enum + change mark (`*`), counter, confirmation on discard, sections; `FIELDS` table (section 5.4). **Requires the core's reload to be integrated** | `views/config_view.rs`, `app.rs` (extract `ConfigEditor`), `config.rs` (`validate`) | Medium-high | state and validation tests; golden of 3 sizes |
| U10 | Full reload key (UX: double press, `RECARGANDO…`, `APLICADO`) and `↻`/`⟳` label per field | `app.rs` (keys), `components/footer.rs`, `help_overlay.rs`, `config_view.rs` | Medium (coupled to the core's reload mechanism) | test: double press, state after failure |
| U11 | Wall view (`w`), big digits in 2 sizes, node mosaic | `views/wall_view.rs` (new), `widgets/big_digits.rs`, `app.rs` (Tab/ViewMode), `i18n.rs` | Medium | tests per size |
| U12 | Quit with confirmation (`ui.confirm_quit`), navigation for >9 tabs, `Space` no longer enters standby | `app.rs` (keys), `i18n.rs` | Low-medium (changes kiosk behavior; optional via config) | key tests |
| U13 | View addons: tab with a mark, footer chip, transition screen, restoration and exit toast | `app.rs`, `ui/components/addon_transition.rs` (new), `header.rs`, `footer.rs`, `main.rs` (suspend/restore) | High (touches terminal and loop) | transition frame tests; manual test on a kiosk such as `nodo2` |
| U14 | Removal of the `legacy_ctx` API (14 references) and of `Theme::get`; single `Ctx` | cards, `views/*`, tests | Medium (a lot of code, mechanical) | all |
| T1-T8 | See `ui-temas-propuesta.en.md` §6 (themes as data, claro, night) | `theme.rs` and adjacent | Low-medium | equivalence goldens |

Suggested order: U1 -> U2 -> U3 -> U5 -> U4 -> U6 -> U7 -> (T1-T3) -> U8 -> U9/U10 (after the reload mechanism) -> U11 -> U12 -> U13 -> T4-T8 -> U14.

## 11. Pending / doubts / ideas (pending for the project)

- The grid size on `nodo2` and its `TERM`/`COLORTERM` could not be verified (no permission to read `/dev/tty1`); kmscon is v10.0.4 (`kmscon --version`). Measure with a local session on the kiosk.
- The dump uses flat synthetic data: regenerate with real history (inject 900 samples with peaks) to review sparklines and braille.
- Pending product decision: units (`GB` vs `GiB`), bits vs bytes on the network, `Space` for standby, confirmation on quitting.
- `critical_banner` and `alerts_banner` overlap conceptually; unify.
- `Ctx::from_app` and the manual construction of `Ctx` in `ui/mod.rs:155-165` duplicate fields: use `Ctx::from_app` in `render`.
- `config_view.rs:253` detects a failure with `starts_with('✗')` or `contains("error")` (fragile in English/Spanish): resolved by the `ConfigStatus` enum.
- `app.rs:1082`: previously `save("config.yaml")` ignored `--config` (K8, already resolved in the core), but the UI should still show the real path in the message (`GUARDADO en /etc/sentinux/config.yaml`) (SAVED in /etc/sentinux/config.yaml).
- The wall mosaic and night mode depend on visual tests on a real VGA monitor such as `nodo2`'s.


## 12. Implementation status

The numbering U1 to U14 in this section corresponds to a later revision, which reorders the steps of the table in section 10.

| Id | Improvement | Status | Where |
|---|---|---|---|
| U1 | Global status line under the header (`● TODO NOMINAL` / `▲ N ATENCIÓN: peor alerta` / `✕ N CRÍTICO`, `k/n NODOS`) | done | `components/status_line.rs`, `header.rs` |
| U2 | Footer with priorities: `?`, `p`, `c` are never dropped; the secondary ones fall first | done | `components/footer.rs` (`rank`), `i18n.rs` |
| U3 | Meters scaled to the width / threshold marks | pending | `widgets/hud.rs` |
| U4 | `ui.confirm_quit` (default `true`): `q`/`Esc` ask for another `q`; `Esc` no longer quits directly | done | `app.rs`, `footer.rs` |
| U5 | Wall view (`w`): lamp + word, CPU, RAM and worst disk in big digits, 1 to 8+ nodes | done | `views/wall_view.rs` |
| U6 | `n` + initial jumps to a tab; `0` = tenth; with many tabs the header shows the active one and `3/12` | done | `app.rs`, `header.rs` |
| U7 | Level glyph in meters (`▲ ALTO`, `✕ LÍMITE`; ASCII `^`, `X`) | done | `widgets/hud.rs` |
| U8 | History of notices and actions (`L`/`F2`, 100 entries, time, active alerts on top) | done | `components/history_overlay.rs`, `app.rs` |
| U9 | Profile `ui.display: vga_ruidoso` (noisy VGA: simple borders, no rulers or echoes, `ink_dim` contrast) | done | `ui/mod.rs`, `widgets/hud.rs` |
| U10 | Age of the oldest data (`DATOS hace Ns`, in warning color if it arrives late) | done | `components/status_line.rs` |
| U11 | "Abriendo <addon>…" (Opening <addon>…) dialog before handing over the terminal | done | `app.rs` (`take_view_request`), `history_overlay.rs` |
| U12-U14 | NET+TLM merge, per-card freshness, removal of `legacy_ctx` | no changes in this phase | |

### 12.1 Final key table (dashboard)

| Key | Action |
|---|---|
| `Tab` / `Shift+Tab` / `←` `→` | next / previous tab |
| `1`-`9`, `0` | tab 1-9; `0` = the tenth |
| `n` + letter | jumps to the tab with that initial (circular; repeating advances among equals) |
| `w` | toggles the wall view |
| `L` / `F2` | history of notices (↑↓ scroll, another key closes) |
| `s` / `Space` | screensaver |
| `+` `-` | brightness |
| `p` / `/` | ask the assistant (any tab if enabled) |
| `c` | configuration |
| `?` / `F1` | help (also inside the questions dialog) |
| `q` / `Esc` | quit, with confirmation (`ui.confirm_quit`) |
| `Ctrl+R` x2 | full reload |
| Assistant: `↑↓ j k`, `Enter`/`a`/`x` | choose / confirm |
| Questions: `Alt+1`-`Alt+4`, `↑↓`, `Enter`, `Esc` | direct suggestion / choose / send / cancel |
| Config: `s` / `w` / `Ctrl+S` save, `R` re-reads, `L`/`F2` log, `Ctrl+R` x2 restarts | |

Resolved collisions: F1 is no longer suggestion 1 of the questions dialog (now `Alt+1..4`); in Config you can save with `w` or `Ctrl+S` in addition to `s` (which keeps working); `L`/`F2` open the same history in dashboard and Config.
