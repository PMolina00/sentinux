# Plan: rediseño de la UI de Sentinux con el sistema DENNŌ

[English](PLAN_UI_DENNO.en.md) | **Español**

Este documento es una nota de desarrollo dirigida a quien contribuya a la interfaz. Describe el plan de diseño que se siguió para el rediseño visual incluido en la versión 0.3.0 (ya realizado en lo esencial); sirve como referencia de las decisiones y de las restricciones de la terminal. Los ejemplos usan una flota de cuatro hosts de ejemplo: `nodo1` (kiosk principal con panel físico), `nodo2` (segundo kiosk), `nodo3` y `nodo4` (servidores solo con agente).

Fuente: el sistema de diseño DENNŌ (tokens de 5 temas, principios y componentes). DENNŌ está pensado para web/GTK; aquí se traduce a celdas de terminal.

## 1. Restricciones de la terminal (deciden la traducción)

| DENNŌ (web) | Límite en TUI | Traducción en Sentinux |
|---|---|---|
| 6 tipografías (display, pixel, stencil, jp…) | Una sola fuente monoespaciada | Jerarquía por MAYÚSCULAS, BOLD, color y dígitos de bloque (`big_clock`) para `readout`/`title-card` |
| Ecos japoneses (`label-jp`) | Un kiosk con kmscon 10 y JetBrainsMono Nerd Font (como el de `nodo1`) **no tiene kanji/kana** y kmscon no tiene fuentes de reserva → se verían cuadrados vacíos | `ui.jp_echo: false` por defecto; con `true` se muestran en `ink-dim`. Ancho medido en celdas (son de 2 celdas) |
| `glow` (text-shadow) | No existe | `signal` en BOLD; nada más |
| Scanlines `.dn-crt` | Se puede imitar pintando filas alternas un paso más oscuras | `ui.scanlines: false` por defecto (baja la legibilidad en LCD chico) |
| Esquineros, regla `tick`, chapa chaflanada | Box-drawing | Borde en `line`, esquinas `┏━ ━┓ ┗━ ━┛` en `line-strong` (`signal` si está activo), regla `┄┄┊┄┄┄┊` bajo la cabecera, chaflán `╱` en las esquinas de la chapa |
| Fondo pintado `bg`/`panel`/`panel-2` | Hoy `bg: Reset` (fondo del terminal) | Se pinta `bg`, tarjetas en `panel`, pozos (procesos, respuestas) en `panel-2`. `ui.paint_background: true` |
| Color hex de 24 bits | kmscon 10 soporta 24 bits; consolas Linux puras / SSH viejos no | `ui.color_mode: auto|truecolor|256|16`; `NO_COLOR` no vacío fuerza `monochrome` antes de detectar |

## 2. Costo de recursos

Hoy: render cada 250 ms, <15 MB RAM. Lo nuevo:
- Pintar fondos y esquineros: más celdas cambian solo en el primer frame; el diff de ratatui no reenvía celdas iguales. Costo de CPU despreciable.
- Animaciones (lámpara 1 Hz, escáner de 16 pasos, cursor): **solo mientras algo está en curso** (pregunta al asistente esperando, nodo reconectando). Usan el tick de 250 ms existente; no se agrega ningún timer.
- Tabla de temas: estática, `const`. Medición de ancho con `unicode-width`/`unicode-segmentation` (ya están en `Cargo.lock` vía ratatui): binario +0 a ~50 KB.
- Aceptado: algo más de bytes por frame en SSH (colores de fondo). Pendiente de medir: RSS antes y después en un kiosk real.

## 3. Tokens → `Theme`

`Theme` pasa a tener los slots semánticos de DENNŌ:
`bg panel panel2 line line_strong tick ink ink_muted ink_dim signal signal_soft on_signal data data_soft caution caution_soft on_caution alert alert_soft on_alert nominal focus selection`.

- Cinco temas nuevos con los hex exactos de `tokens.json`: `sec9` (por defecto), `neotokyo`, `wired` (claro), `bebop`, `valkyrie`.
- Los temas viejos (`mocha`, `nord`, `cyberpunk`, `monochrome`) se mantienen, mapeados a los slots nuevos, para no romper configs.
- Campos viejos (`fg primary secondary success warning danger muted card_border card_title`) quedan como **métodos** que devuelven el slot nuevo, para migrar componentes de a uno.
- Atenuado del salvapantallas: se calcula mezclando cada color hacia `bg` (no colores fijos azulados como hoy).
- Reglas de uso (del README de DENNŌ): `signal` = lo local y lo activo; `data` = referencias y lo remoto; `caution` = atención/confirmación; `alert` = fallo/crítico; `nominal` = bien. Todo estado lleva palabra, nunca solo color.

## 4. Componentes DENNŌ → widgets de Sentinux (`src/ui/widgets/hud.rs`)

| DENNŌ | Widget TUI | Dónde se usa |
|---|---|---|
| `Frame` (label + eco + code + regla, `active`) | `HudFrame` | Todas las tarjetas. Código real por tarjeta: `SYS.01` CPU/RAM, `STO` discos, `NET` red, `TLM` tendencias, `NOD` nodos, `ADD` addons, `WX` clima, `CAL` agenda, `AST` asistente |
| `SegmentMeter` (umbrales 0.75 / 0.9 + palabra ALTO / LÍMITE) | `SegmentMeter` con `▰▱` (ASCII: `#-`) | CPU, RAM, discos, VRAM/addons con porcentaje |
| `StatusLamp` (EN LÍNEA, ACTIVO, PROCESANDO, PRECAUCIÓN, FALLO, EN ESPERA) | `StatusLamp` `●` + palabra fija, `blink` opcional | Nodos remotos, servicios, addons, salud del asistente |
| `Readout` (cifra con ceros, unidad aparte) | `Readout` | Ping `0014 ms`, temperatura, velocidades RX/TX, uptime |
| `HazardBanner` (franja + chapa CAUTION / WARNING) | `HazardBanner` con franja `╱╱╱` en `caution`/`alert` y chapa invertida | `critical_banner`, `alerts_banner`, confirmación de acciones del asistente |
| `StatusBar` (lámparas + lecturas, sin acciones) | Fila de estado | Pie: lámparas de nodos/feed + lecturas; la barra de teclas queda aparte |
| `ModeSwitch` (posiciones numeradas) | Pestañas `01 LOCAL │ 02 NODO1 │ …` | Cabecera |
| `TitleCard` (número grande + título condensado) | Número de bloque + título en MAYÚSCULAS | Salvapantallas (fecha como `SESSION`), cabecera del asistente |
| `Thinking` (lámpara + palabra + escáner de 16 pasos + tiempo) | `Scanner` | Modal "Preguntar a OpenClaw" mientras espera |
| `Message` (IA en `signal`, operador en `ink`) | Estilos de rol | Historial del modal de preguntas |
| `TaskRow` (escalera de prioridad, ATRASADA / VENCE HOY / MAÑANA) | Fila de tarea | Pestaña Asistente |
| `Switch` OFF/ON de dos celdas | `[OFF│ ON]` | Editor de configuración |
| `kbd` | Chip de tecla `[Q]` invertido | Barra de teclas y ayuda |

Texto: utilidad `truncate_cells(s, max_cells)` que corta por grafema y mide celdas. Reemplaza
los recortes por `chars()` (SNX-002/003 quedan bien con acentos pero desbordan con CJK/emoji).

## 5. Fases del trabajo

El trabajo se dividió en fases con archivos disjuntos, de modo que las fases B y C pudieran avanzar de a dos en paralelo. `src/ui/tests.rs` se ajusta una sola vez, al integrar (fase D).

| Fase | Alcance | Archivos | Depende de |
|---|---|---|---|
| A | Fundación | `ui/theme.rs`, `ui/widgets/hud.rs` (nuevo), `ui/widgets/mod.rs`, `ui/mod.rs` (Ctx), `config.rs` (campos `ui.*` nuevos), `config.yaml` | — |
| B1 | Cromo | `components/header.rs`, `footer.rs`, `help_overlay.rs`, `critical_banner.rs`, `alerts_banner.rs` | A |
| B2 | Tarjetas | `components/system_card.rs`, `storage_card.rs`, `network_card.rs`, `trends_card.rs`, `remote_nodes_card.rs`, `addons_card.rs`, `weather_card.rs`, `calendar_card.rs` | A |
| C1 | Vistas | `views/dashboard_view.rs`, `nodes_view.rs`, `remote_node_view.rs` | B2 |
| C2 | Asistente | `views/assistant_view.rs`, `components/ask_modal.rs` (+ pegado con bracketed paste: un salto de línea pegado no envía) | B1 |
| C3 | Ambiente | `views/standby_view.rs`, `widgets/big_clock.rs`, `views/config_view.rs` | B1 |
| D | Integración | `ui/tests.rs`, CHANGELOG, README | todo |


## 6. Verificación

- `cargo test`, `cargo clippy --all-targets -- -D warnings`.
- Tests de layout con `TestBackend` en 80x24, 120x40 y 227x54 para los 5 temas + `monochrome`.
- Volcado a texto de cada vista para revisar a ojo.
- Casos de texto: nombres de proceso con acentos, CJK y emoji; `NO_COLOR=1`; `color_mode: 16`.
- Pendiente antes de instalar en un kiosk real: build musl en la máquina de build, prueba en kmscon real y medición de RSS antes y después.

## 7. Fuera de alcance

- Cambiar la lógica de agentes, recolectores o API.
- Logo/íconos SVG de DENNŌ (no hay imágenes en la terminal); se mantienen los íconos Nerd/ASCII.
- Paleta de comandos, selector de modelo, perímetro LOCAL/NUBE: son de la app de IA, no de un monitor.
