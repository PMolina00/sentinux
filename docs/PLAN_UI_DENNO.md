# Plan: redesigning the Sentinux UI with the DENNŌ system

**English** | [Español](PLAN_UI_DENNO.es.md)

This document is a development note for anyone contributing to the interface. It describes the design plan that was followed for the visual redesign included in version 0.3.0 (essentially complete); it serves as a reference for the decisions and for the terminal's constraints. The examples use a fleet of four example hosts: `nodo1` (main kiosk with a physical panel), `nodo2` (second kiosk), `nodo3` and `nodo4` (agent-only servers).

Source: the DENNŌ design system (tokens for 5 themes, principles and components). DENNŌ is designed for web/GTK; here it is translated into terminal cells.

## 1. Terminal constraints (they decide the translation)

| DENNŌ (web) | TUI limit | Translation in Sentinux |
|---|---|---|
| 6 typefaces (display, pixel, stencil, jp…) | A single monospaced font | Hierarchy through UPPERCASE, BOLD, color and block digits (`big_clock`) for `readout`/`title-card` |
| Japanese echoes (`label-jp`) | A kiosk with kmscon 10 and JetBrainsMono Nerd Font (like `nodo1`'s) **has no kanji/kana** and kmscon has no fallback fonts → empty squares would be shown | `ui.jp_echo: false` by default; with `true` they are shown in `ink-dim`. Width measured in cells (they are 2 cells wide) |
| `glow` (text-shadow) | Does not exist | `signal` in BOLD; nothing else |
| `.dn-crt` scanlines | Can be imitated by painting alternate rows one step darker | `ui.scanlines: false` by default (it lowers legibility on a small LCD) |
| Corner brackets, `tick` ruler, beveled plate | Box-drawing | Border in `line`, corners `┏━ ━┓ ┗━ ━┛` in `line-strong` (`signal` if active), ruler `┄┄┊┄┄┄┊` under the header, `╱` bevel at the plate's corners |
| Painted `bg`/`panel`/`panel-2` background | Today `bg: Reset` (the terminal's background) | `bg` is painted, cards in `panel`, wells (processes, answers) in `panel-2`. `ui.paint_background: true` |
| 24-bit hex color | kmscon 10 supports 24 bits; plain Linux consoles / old SSH clients do not | `ui.color_mode: auto|truecolor|256|16`; a non-empty `NO_COLOR` forces `monochrome` before detection |

## 2. Resource cost

Today: render every 250 ms, <15 MB RAM. What is new:
- Painting backgrounds and corner brackets: more cells change only in the first frame; ratatui's diff does not resend identical cells. Negligible CPU cost.
- Animations (1 Hz lamp, 16-step scanner, cursor): **only while something is in progress** (assistant question waiting, node reconnecting). They use the existing 250 ms tick; no timer is added.
- Theme table: static, `const`. Width measurement with `unicode-width`/`unicode-segmentation` (already in `Cargo.lock` via ratatui): binary +0 to ~50 KB.
- Accepted: somewhat more bytes per frame over SSH (background colors). Still to be measured: RSS before and after on a real kiosk.

## 3. Tokens → `Theme`

`Theme` gets the DENNŌ semantic slots:
`bg panel panel2 line line_strong tick ink ink_muted ink_dim signal signal_soft on_signal data data_soft caution caution_soft on_caution alert alert_soft on_alert nominal focus selection`.

- Five new themes with the exact hex values from `tokens.json`: `sec9` (default), `neotokyo`, `wired` (light), `bebop`, `valkyrie`.
- The old themes (`mocha`, `nord`, `cyberpunk`, `monochrome`) are kept, mapped to the new slots, so as not to break configs.
- Old fields (`fg primary secondary success warning danger muted card_border card_title`) remain as **methods** that return the new slot, so components can be migrated one at a time.
- Screensaver dimming: computed by mixing each color toward `bg` (not fixed bluish colors as today).
- Usage rules (from DENNŌ's README): `signal` = what is local and active; `data` = references and what is remote; `caution` = attention/confirmation; `alert` = failure/critical; `nominal` = fine. Every state carries a word, never color alone.

## 4. DENNŌ components → Sentinux widgets (`src/ui/widgets/hud.rs`)

| DENNŌ | TUI widget | Where it is used |
|---|---|---|
| `Frame` (label + echo + code + ruler, `active`) | `HudFrame` | All cards. Actual code per card: `SYS.01` CPU/RAM, `STO` disks, `NET` network, `TLM` trends, `NOD` nodes, `ADD` addons, `WX` weather, `CAL` agenda, `AST` assistant |
| `SegmentMeter` (thresholds 0.75 / 0.9 + word ALTO / LÍMITE) | `SegmentMeter` with `▰▱` (ASCII: `#-`) | CPU, RAM, disks, VRAM/addons with a percentage |
| `StatusLamp` (EN LÍNEA (online), ACTIVO (active), PROCESANDO (processing), PRECAUCIÓN (caution), FALLO (failure), EN ESPERA (standby)) | `StatusLamp` `●` + fixed word, optional `blink` | Remote nodes, services, addons, assistant health |
| `Readout` (figure with leading zeros, separate unit) | `Readout` | Ping `0014 ms`, temperature, RX/TX speeds, uptime |
| `HazardBanner` (stripe + CAUTION / WARNING plate) | `HazardBanner` with a `╱╱╱` stripe in `caution`/`alert` and an inverted plate | `critical_banner`, `alerts_banner`, confirmation of assistant actions |
| `StatusBar` (lamps + readouts, no actions) | Status row | Footer: node/feed lamps + readouts; the key bar stays separate |
| `ModeSwitch` (numbered positions) | Tabs `01 LOCAL │ 02 NODO1 │ …` | Header |
| `TitleCard` (big number + condensed title) | Block number + title in UPPERCASE | Screensaver (date as `SESSION`), assistant header |
| `Thinking` (lamp + word + 16-step scanner + time) | `Scanner` | "Preguntar a OpenClaw" (Ask OpenClaw) modal while waiting |
| `Message` (AI in `signal`, operator in `ink`) | Role styles | Question modal history |
| `TaskRow` (priority ladder, ATRASADA (overdue) / VENCE HOY (due today) / MAÑANA (tomorrow)) | Task row | Assistant tab |
| two-cell OFF/ON `Switch` | `[OFF│ ON]` | Configuration editor |
| `kbd` | Inverted `[Q]` key chip | Key bar and help |

Text: a `truncate_cells(s, max_cells)` utility that cuts by grapheme and measures cells. It replaces
the cuts by `chars()` (SNX-002/003 are fine with accents but overflow with CJK/emoji).

## 5. Work phases

The work was split into phases with disjoint files, so that phases B and C could advance two at a time in parallel. `src/ui/tests.rs` is adjusted only once, at integration (phase D).

| Phase | Scope | Files | Depends on |
|---|---|---|---|
| A | Foundation | `ui/theme.rs`, `ui/widgets/hud.rs` (new), `ui/widgets/mod.rs`, `ui/mod.rs` (Ctx), `config.rs` (new `ui.*` fields), `config.yaml` | — |
| B1 | Chrome | `components/header.rs`, `footer.rs`, `help_overlay.rs`, `critical_banner.rs`, `alerts_banner.rs` | A |
| B2 | Cards | `components/system_card.rs`, `storage_card.rs`, `network_card.rs`, `trends_card.rs`, `remote_nodes_card.rs`, `addons_card.rs`, `weather_card.rs`, `calendar_card.rs` | A |
| C1 | Views | `views/dashboard_view.rs`, `nodes_view.rs`, `remote_node_view.rs` | B2 |
| C2 | Assistant | `views/assistant_view.rs`, `components/ask_modal.rs` (+ pasting with bracketed paste: a pasted line break does not send) | B1 |
| C3 | Ambient | `views/standby_view.rs`, `widgets/big_clock.rs`, `views/config_view.rs` | B1 |
| D | Integration | `ui/tests.rs`, CHANGELOG, README | all |


## 6. Verification

- `cargo test`, `cargo clippy --all-targets -- -D warnings`.
- Layout tests with `TestBackend` at 80x24, 120x40 and 227x54 for the 5 themes + `monochrome`.
- Text dump of each view for visual review.
- Text cases: process names with accents, CJK and emoji; `NO_COLOR=1`; `color_mode: 16`.
- Pending before installing on a real kiosk: musl build on the build machine, test on a real kmscon and RSS measurement before and after.

## 7. Out of scope

- Changing the logic of agents, collectors or the API.
- DENNŌ's SVG logo/icons (there are no images in the terminal); the Nerd/ASCII icons are kept.
- Command palette, model selector, LOCAL/CLOUD perimeter: these belong to the AI app, not to a monitor.
