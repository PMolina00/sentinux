# Proposal: Sentinux theme system

**English** | [Español](ui-temas-propuesta.md)

Development note for anyone contributing to the interface. It is a **design proposal** for the theme system, written from an analysis of the previous code (when themes lived in a single `src/ui/theme.rs` of about 800 lines). Part of it is already implemented: today the themes live in `src/ui/theme/` (`def.rs`, `registry.rs`, `contrast_rules.rs` and the built-in themes in `builtin.yaml`, among them `claro`) and the configuration has `ui.night_*` keys. For that reason the "Cómo está hoy" ("How it is today") sections and the file and line references describe the previous state and may not match the current code; steps T1 to T8 in section 6 keep their value as a plan, and it has not been verified here which of them are complete. The examples use a fleet of example hosts: `nodo1` is the main kiosk and `nodo2` the second kiosk (VGA screen).

The analysis was done on the design only; it did not modify code.
The contrast values in this document were computed with the same WCAG 2.x formula used by
`theme::contrast_ratio` (verification Python script described at the end; the numbers for the current
themes are measured, those for the new palettes are verified proposals).

## 1. How it is today (findings)

| Fact | Where |
|---|---|
| 9 themes: `sec9` (default), `neotokyo`, `wired`, `bebop`, `valkyrie` (DENNŌ, hex in `const [u32; 23]`), `mocha`, `nord`, `cyberpunk` (old ones, via `Theme::legacy`) and `monochrome` | `theme.rs:10-20`, `:100-111`, `:365-466` |
| `Theme` is a `Copy` struct with 23 semantic slots + 9 "compat" fields (`fg primary secondary success warning danger muted card_border card_title`) duplicating the new ones | `theme.rs:76-125`, `sync_compat` `:473` |
| Tables by position (`[u32; 23]`): the order is documented in a comment; a misplaced slot is not detected by the compiler | `theme.rs:129-152` |
| The old themes do not paint a background (`bg/panel/panel2 = Reset`) and derive the "soft" colors by mixing 82% toward black | `theme.rs:340-370` |
| Color degradation at run time: `ColorMode` {TrueColor, Ansi256, Ansi16, Mono}; `detect` reads `ui.color_mode`, `NO_COLOR`, `COLORTERM`, `TERM` (only once, `OnceLock`). `TERM=linux` -> 16 colors; if nothing indicates otherwise -> TrueColor | `theme.rs:25-90` |
| RGB -> 256 / 16 conversion by Euclidean distance in RGB (not perceptual) | `theme.rs:241-300` |
| Standby dimming: each text/accent slot is mixed 55% toward `bg` | `apply_dim`, `theme.rs:520-545` |
| `Theme::resolve` runs on EVERY frame (`ui/mod.rs:128`) and again for the critical banner (`:204`) and for each editor sample (`config_view.rs:143`) | see section 7 |
| Theme selection in Config: circular `THEME_NAMES` (`app.rs:988`); an unknown name silently falls back to `sec9` | `app.rs:985-996` |
| Hardcoded colors outside `theme.rs`: **3 occurrences** of `Color::` in `src/ui` (not counting tests): `ui/mod.rs:229-230` (scanlines: `Rgb(0,0,0)` and `Rgb(..)` pattern) and `standby_view.rs:1036` (`Color::Reset` in a test). Practically zero: the migration to slots is done. | `grep -rn "Color::" src/ui` |
| There are still uses of `Theme::get("sec9", ..)` outside `theme.rs` in "legacy" wrappers and tests (`header.rs:294`, `system_card.rs:353`, `standby_view.rs:957/1050`, `config_view.rs:472`, `hud.rs:949`) and 14 references to `legacy_ctx` (old API with loose `&Theme, &Icons, &I18n, BorderType`) | see section 7 of `ui-ux.en.md` |
| Hardcoded color thresholds in cards (they are not colors but they decide the color): 0.75/0.9 (`hud.rs:282`, `system_card.rs:205`), CPU temperature 75/85 (`system_card.rs:197`), disk 50/60 (`storage_card.rs:108`), stale 30 s (`nodes_view.rs:20`) | |
| There are no user themes: everything is a `match` by name in the binary | `theme.rs:365` |

Strengths to keep: already-semantic tokens (`signal/data/caution/alert/nominal`), the rule "every state
carries a word, never color alone", automatic degradation, AA contrast test for the ink, resolution
tests in all modes.

### 1.1 Measured contrast of the current DENNŌ themes (WCAG, in truecolor)

| Pair | sec9 | neotokyo | wired | bebop | valkyrie |
|---|---|---|---|---|---|
| ink / bg | 16.8 | 17.5 | 13.2 | 15.9 | 16.7 |
| ink_muted / panel | 9.4 | 9.9 | 8.5 | 8.9 | 8.8 |
| ink_dim / panel | 6.2 | 6.1 | 6.0 | 5.7 | 5.9 |
| ink_dim / panel2 | 6.8 | 6.5 | **4.51** | 6.2 | 6.4 |
| signal / panel | 12.9 | 5.3 | 7.8 | 9.4 | 15.8 |
| caution / panel | 10.6 | 13.4 | 6.9 | 14.3 | 10.4 |
| alert / panel | **4.88** | 7.4 | 6.3 | 6.1 | 5.8 |
| tick / panel (unlit segments) | 2.0 | 1.5 | 2.4 | 1.7 | 1.5 |
| line_strong / bg (borders) | 4.3 | 4.1 | 3.8 | 4.1 | 4.4 |
| signal / selection (chosen row) | 7.1 | **3.66** | 5.2 | 6.0 | 7.9 |

Findings:
- All pass AA (4.5) for three-level text, except `wired` `ink_dim/panel2`, which sits at the limit (4.51). Today the test only covers `ink*`, not accents.
- `neotokyo` `signal` over `selection` is 3.66: bold red text on the chosen row of the editor/lists; it does not reach AA (for large/bold text 3:1 does).
- The unlit segments (`tick`) are at 1.5-2.4: this is deliberate decoration, but from a distance the meter's "empty" part is barely visible in `neotokyo`/`valkyrie`. Raising it to >= 2.2 helps to read the scale.
- **Standby**: with `apply_dim` at 55% the ink drops to 4.0 (`ink`), 2.9 (`ink_muted`) and 2.2 (`ink_dim`) over `bg` in `sec9`. This is the intended effect (lower brightness + burn-in) but the date/secondary labels of the standby screen at 2-3 m with a noisy VGA get lost. See `night` below.
- Color blindness (Machado simulation, deuteranopia, on `sec9`): `signal` (green) and `caution` (amber) have a luminance contrast of 1.07:1 between each other and `caution`/`alert` 1.94. The green/amber/red `▰▰▰` meter is distinguished almost only by the word ALTO/LÍMITE (HIGH/LIMIT). The words are already there (DENNŌ rule), but color alone does not help. In `wired` (light) the triad collapses further: 1.2-1.5.

## 2. Target design

### 2.1 Principles
1. **Themes as data**, not as code: a `ThemeDef` (token names -> color) that can be built from embedded `const`s or from user YAML.
2. **Named tokens** (struct fields, not array positions). A missing slot in a user theme is filled from the base theme (`extends`) or derived.
3. **Derivation in a single place**: `soft`, `tick`, `selection`, the "dim" and "night" versions come from pure functions over the base tokens, not from separate tables.
4. **Explicit degradation**: truecolor -> 256 -> 16 -> mono with perceptual conversion (CIELAB/ΔE) and a contrast check *after* converting.
5. **Resolve only once** (when loading config or changing theme/mode), not per frame.
6. **Compatibility**: the 9 current names keep existing with the same hex values; `theme: name` in `config.yaml` keeps working; an invalid name warns (it does not just fall back to `sec9`).

### 2.2 Token table

The 23 current slots are kept (same names, so the ~190 calls are not touched) and those marked with (+) are added.

| Group | Token | Use | Contrast rule (min, over) |
|---|---|---|---|
| Surfaces | `bg` | screen background | - |
| | `panel` | card interior | - |
| | `panel2` | wells (processes, answers), popups | - |
| Lines | `line` | thin border | decorative (>= 1.3) |
| | `line_strong` | corner brackets, ruler | >= 3.0 over `bg` |
| | `tick` | unlit segment, ruler marks | >= 2.0 over `panel` |
| Text | `ink` | main value | >= 7 over `bg`/`panel` |
| | `ink_muted` | secondary text | >= 4.5 over the 3 surfaces |
| | `ink_dim` | labels / captions | >= 4.5 over the 3 surfaces |
| Accent | `signal`, `signal_soft`, `on_signal` | local, active, focus; soft background; text over accent | `signal` >= 4.5 over `panel` and `selection`; `on_signal` >= 4.5 over `signal` |
| | `data`, `data_soft` | remote, references | >= 4.5 over `panel` |
| State | `nominal` | fine | >= 4.5 over `panel` |
| | `caution`, `caution_soft`, `on_caution` | attention | >= 4.5 over `panel`; `on_caution` >= 4.5 over `caution` |
| | `alert`, `alert_soft`, `on_alert` | failure | >= 4.5 over `panel`; `on_alert` >= 4.5 over `alert` |
| Interaction | `focus` | focus frame/cursor | >= 4.5 over `panel` |
| | `selection` | chosen row background | `ink` and `signal` >= 4.5 over it |
| Series (+) | `series[0..5]` | chart series colors (CPU, RAM, RX, TX, disk, extra) | each >= 3.0 over `panel` and with distinct luminance from one another (see 4.2) |
| State (+) | `stale` | stale/disconnected data (today `ink_dim`+italic) | >= 3.0 over `panel` (visible, but muted) |
| Scale (+) | `ramp[0..4]` | sequential ramp for heatmaps/load bars (low -> critical) | monotonic in luminance (see 4.2) |

The "compat" fields (`fg primary secondary success warning danger muted card_border card_title`) are
removed in step 3 of the plan, after migrating their uses (today they are barely used outside `theme.rs`:
verify with `grep` in that step).

### 2.3 Proposed Rust structs

```rust
// src/ui/theme/def.rs  (datos, serializable)
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThemeDef {
    pub id: String,
    /// Tema base del que se heredan los slots no declarados (por defecto "sec9")
    #[serde(default)] pub extends: Option<String>,
    /// "dark" | "light": decide la dirección de mix para soft/dim
    #[serde(default = "dark")] pub scheme: Scheme,
    /// false = usa el fondo del terminal (temas viejos: bg/panel/panel2 = Reset)
    #[serde(default = "yes")] pub paint_background: bool,
    #[serde(default)] pub colors: ColorTable,       // todos Option<Rgb>
    #[serde(default)] pub series: Option<[Rgb; 6]>,
    #[serde(default)] pub ramp:   Option<[Rgb; 5]>,
    #[serde(default)] pub night:  Option<NightDef>, // override del modo noche
}

/// Color "#rrggbb" o "rrggbb" o [r,g,b]; también acepta "reset" para Color::Reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct ColorTable {
    pub bg: Option<Rgb>, pub panel: Option<Rgb>, pub panel2: Option<Rgb>,
    pub line: Option<Rgb>, pub line_strong: Option<Rgb>, pub tick: Option<Rgb>,
    pub ink: Option<Rgb>, pub ink_muted: Option<Rgb>, pub ink_dim: Option<Rgb>,
    pub signal: Option<Rgb>, pub signal_soft: Option<Rgb>, pub on_signal: Option<Rgb>,
    pub data: Option<Rgb>,   pub data_soft: Option<Rgb>,
    pub caution: Option<Rgb>, pub caution_soft: Option<Rgb>, pub on_caution: Option<Rgb>,
    pub alert: Option<Rgb>,   pub alert_soft: Option<Rgb>,   pub on_alert: Option<Rgb>,
    pub nominal: Option<Rgb>, pub focus: Option<Rgb>, pub selection: Option<Rgb>,
    pub stale: Option<Rgb>,
}
```

```rust
// src/ui/theme/mod.rs  (lo que consumen las vistas; mismo nombre de campos que hoy)
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub id: &'static str,       // o u16 índice en el registro, para seguir siendo Copy
    pub is_dimmed: bool,
    pub bg: Color, pub panel: Color, pub panel2: Color,
    /* ... mismos 23 slots ... */
    pub stale: Color,
    pub series: [Color; 6],
    pub ramp: [Color; 5],
}

pub struct ThemeRegistry {
    defs: Vec<ThemeDef>,                 // embebidos + usuario
    resolved: HashMap<ThemeKey, Theme>,  // caché por (id, dim, mode, night)
    pub warnings: Vec<String>,           // errores de carga mostrables en Config
}

#[derive(Hash, Eq, PartialEq, Clone, Copy)]
pub struct ThemeKey { id: u16, dim: DimLevel, mode: ColorMode, night: bool }

impl ThemeRegistry {
    pub fn load(user_dir: Option<&Path>) -> Self;          // embebidos + ~/.config/sentinux/themes/*.yaml
    pub fn names(&self) -> impl Iterator<Item = &str>;     // para el selector de Config
    pub fn resolve(&mut self, key: ThemeKey) -> &Theme;    // caché
}

pub enum DimLevel { None, Standby /* 55% */, Night /* ver 5 */ }
```

`Theme` stays `Copy` with public fields: the change is invisible to cards and views. The existing
helpers (`signal_style`, `frame_style`, `chip_style`, `stale_style`...) carry over unchanged.
The `&'static str` of `id` is changed to an index if `Copy` is needed (or `Arc<str>`; the kiosk only
compares ids in the editor).

### 2.4 YAML format of a user theme

Location (high search priority, the first one that exists): `ui.themes_dir` in `config.yaml`, or
`<config.yaml's dir>/themes/*.yaml`. The theme's name is `id`. An invalid file does NOT bring the app down:
it is ignored and a warning is left in `ThemeRegistry::warnings` (visible in Config and in the log).

```yaml
# themes/ambar-pared.yaml
id: ambar-pared
extends: sec9            # lo que no se declare viene de sec9
scheme: dark
paint_background: true
colors:
  bg:        "#0b0805"
  panel:     "#140f09"
  panel2:    "#060403"
  ink:       "#f2e3c9"
  ink_muted: "#c9b48e"
  ink_dim:   "#a8946f"
  signal:    "#ffb347"
  on_signal: "#1a1000"
  data:      "#7fd0f5"
  caution:   "#ffe066"
  alert:     "#ff6b4a"
  nominal:   "#9be37a"
series: ["#ffb347", "#7fd0f5", "#9be37a", "#ff8fb1", "#c9a7ff", "#e8e8e8"]
```

Loading rules:
1. It is parsed with `serde_yaml` (already a dependency). `deny_unknown_fields` is disabled: an unknown key is a warning, not an error (forward compatibility).
2. Accepted colors: `"#rrggbb"`, `"rrggbb"`, `[r,g,b]`, `reset`. Anything else -> warning and the inherited value is used.
3. **Contrast validation on load** (same table as 2.2): pairs that do not reach the minimum generate a `warnings` entry ("ink_dim/panel2 = 3.8 < 4.5") but the theme is loaded anyway. With `ui.enforce_contrast: true` the text tokens are adjusted automatically (see 2.5).
4. If `config.theme` does not exist: fallback to `sec9` + a visible warning once (toast in Config/first frame), not silent.
5. The 9 current themes are embedded as YAML via `include_str!` or, cheaper, as Rust `const`s building the same `ThemeDef` (no parsing at startup).

### 2.5 Derivations (pure functions, once per `resolve`)

```
soft(c)       = mix(c, bg, 0.82)            // dark;  light: mix(c, bg, 0.80)
tick          = ya definido, o mix(line_strong, panel, 0.45)
selection     = ya definido, o mix(signal, panel, 0.78)
stale         = ya definido, o mix(ink_dim, panel, 0.25)
night         = ver sección 5
dim (standby) = mix(slot, bg, 0.55)  // hoy; propuesta: 0.40 para ink/ink_muted (ver 5)
ensure_contrast(fg, bg, min) -> fg'   // si cr < min: mover fg hacia blanco (dark) o negro (light) en pasos de 4% en Lab-L hasta cumplir; si no llega, deja el original y avisa
```

### 2.6 Color depth: 16 / 256 / truecolor and kmscon

Known state: on `nodo2`, `kmscon` is version **v10.0.4** (`kmscon --version`).
The size in cells and the kiosk's `TERM` **could not be measured** (no permission to read `/dev/tty1` or the kmscon process's environment). Assumptions (pending verification):
- kmscon 10 advertises and draws truecolor (SGR 38;2). The DENNŌ plan already assumed this and it was tested on `nodo1`; without `COLORTERM=truecolor` in the service, the current autodetection returns TrueColor through the final `_ => TrueColor` of `detect_with` except for `TERM=linux` (16) or `*256color` (256).
- The nodo2 kiosk (1366x768, VGA) runs with kmscon's system font; ~170x48 cells is an estimate (1366/8 = 170, 768/16 = 48).
- **Recommendation**: set `Environment=COLORTERM=truecolor` and `TERM=xterm-256color` in `sentinux.service` for the kiosk, and `ui.color_mode: truecolor` in the kiosks' config.yaml (an explicit value wins over autodetection). Keep `auto` for SSH.

Degradation improvements:
1. 256/16 conversion by distance in CIELAB instead of Euclidean RGB (prevents amber and green from landing on the same index). Cost: one conversion per slot when resolving (~30 colors), zero per frame.
2. In 16 colors, a fixed semantic map (not by distance): `signal`->LightGreen/Cyan, `data`->LightBlue... so the accents remain distinguishable; definable in the YAML (`ansi16: { signal: lightgreen, ... }`).
3. Test: after `resolve` in 16/256, `alert`, `caution`, `nominal` and `signal` must be 4 distinct indices; and the text pairs keep >= 3:1 (in 16 colors the real table depends on the terminal's color scheme, which is why only index distinctness is asserted).
4. `Mono`: already correct (BOLD/REVERSED). Add a test that each state has a distinct word and glyph.

## 3. Proposed palettes

### 3.1 `claro` (color-blind safe; new theme)
A state triad that does not depend on red/green: blue (nominal/signal) -> yellow (caution) -> orange-red (failure), plus increasing luminance and distinct glyphs in the meters (see `ui-ux.en.md` section 3.3). Based on the Okabe-Ito palette.

| Token | Value | Measured contrast |
|---|---|---|
| bg | `#0b0f14` | |
| panel | `#121923` | |
| panel2 | `#070a0e` | |
| line | `#222e3b` | |
| line_strong | `#5f7085` | 3.79 over bg (>= 3) |
| tick | `#34414f` | ~2.0 over panel |
| ink | `#e8eef5` | 16.45 over bg |
| ink_muted | `#aab6c4` | 8.58 over panel |
| ink_dim | `#8593a3` | 6.33 over panel2 |
| signal | `#56b4e9` | 7.65 over panel |
| on_signal | `#06121c` | > 7 over signal |
| data | `#cc79a7` | 5.77 over panel |
| nominal | `#9ad8f5` | 11.37 over panel |
| caution | `#f0e442` | 13.36 over panel |
| alert | `#ff7a45` | 6.83 over panel |
| focus | `#ffffff` | |
| selection | `#1c3550` | ink >= 9 |
| series | `#56b4e9 #e69f00 #cc79a7 #009e73 #f0e442 #d55e00` | (full Okabe-Ito) |

Separation under deuteranopia simulation (Machado): `signal` -> `#87a4e8` (blue), `caution` -> `#fce34e` (yellow), `alert` -> `#bfac42` (ochre). Luminance contrast signal/caution = 1.91, caution/alert = 1.77. This is better than `sec9` (1.07 and 1.94) in the critical green/amber pair, but alert/caution is still short: that is why the design requires a word + glyph (`▲`/`!`) and not color alone. **It is not claimed to be "completely safe"**: tests with protanopia/tritanopia and with a real color-blind person are missing.

### 3.2 `night` (night mode, derived, not a separate theme)
See section 5. Reference amber palette (for `sec9`-like), measured:

| Token | Value | Contrast |
|---|---|---|
| bg | `#080400` | |
| panel | `#120a02` | |
| ink | `#e8a35a` | 9.55 over bg |
| ink_muted | `#c08040` | 5.98 over panel |
| ink_dim | `#a06a30` | 4.54 over panel2 |
| signal | `#ff9a3c` | 9.29 over panel |
| caution | `#ffc040` | 12.02 over panel |
| alert | `#ff5a3c` | 6.34 over panel |
| nominal | `#d9a066` | 8.57 over panel |
| line_strong | `#7a4a1c` | 2.75 (decorative; borders deliberately faint) |

Why amber/red: with no dominant blue-green channel, the screen emits less light at 450-550 nm, which is the light that bothers most in a dark room and that most affects sleep. The red-orange `alert` and the yellow `caution` are still told apart by luminance (12.0 vs 6.3) and by word.

### 3.3 Touch-ups to the current themes (proposed, low risk)
Each change is a 1-hex adjustment; they are not applied without the user's confirmation because they are an aesthetic decision.
| Theme | Token | Today | Proposal | Reason |
|---|---|---|---|---|
| wired | ink_dim | `#625846` | `#5a5040` (darker) | ink_dim/panel2 from 4.51 to >= 5 |
| neotokyo | selection | `#5a1520` | `#3a0e15` | signal/selection from 3.66 to ~5 |
| neotokyo, valkyrie | tick | `#4c2a29` / `#3a4d10`? | raise lightness by ~10% | tick/panel >= 2.0 |
| sec9 | alert | `#f43f2f` | `#ff5a48` | alert/panel from 4.88 to ~6 (more AA margin) |

(Exact values to be computed with the verification tool from step 2 of the plan; those marked with `?` have not been computed.)

## 4. Charts: series colors and ramp

### 4.1 Series
Today the series are painted by hand with `signal` (CPU, RAM) and `data` (RX, TX) (`trends_card.rs:29-62`). Proposal: `theme.series[i]` with a stable assignment per metric (CPU=0, RAM=1, RX=2, TX=3, disk=4, extra=5), so that the same color always means the same thing across the app (card, trends, nodes).

### 4.2 Design rules for series and ramp
- Each series >= 3.0 over `panel` (charts are "UI components", WCAG 1.4.11 asks for 3:1).
- Adjacent pairs in the legend must also be distinguishable by luminance (difference >= 1.5:1) so that they survive color blindness and monochrome.
- `ramp[0..4]` (low, normal, high, limit, critical): non-decreasing luminance except the last one, which may go up in saturation; it serves heatmaps and threshold bars. In `claro`: `#1b4f72 #56b4e9 #f0e442 #ff7a45 #ff2d55` (to be verified with the script).
- On 16-color terminals `series` and `ramp` are mapped to fixed indices by semantics (not by distance).

## 5. Night mode and dimming

Today: `apply_dim` (standby) = 55% mix toward `bg`, the same for everything. Measured problems: `ink_dim` drops to 2.2:1 (sec9). And the screen brightness is already lowered by hardware (`brightnessctl`) in standby; the color dimming is additional.

Proposal: three levels in `DimLevel`:
| Level | When | Transformation |
|---|---|---|
| `None` | normal use | - |
| `Standby` | ambient screensaver (today) | `ink`, `ink_muted` at 40% toward `bg` (instead of 55%); accents 50%; `ink_dim`/`line` at 55% (decorative). Expected result `ink` >= 5:1 |
| `Night` | night hours (new, `ui.night_mode`) | everything is mapped to the amber ramp of 3.2 preserving each slot's relative luminance (Lab L of the original, fixed amber hue) and `ensure_contrast(…, 4.5)` is applied to the text tokens |

Proposed configuration:
```yaml
ui:
  night_mode: auto        # off | on | auto (por horario)
  night_from: "22:30"
  night_to: "07:00"
  night_brightness_percent: 15   # lo usa BrightnessManager de un kiosk como `nodo2`
```
Scope: night mode changes colors (UI) and *requests* the brightness (hardware) from the brightness manager; if the screen (like `nodo2`'s VGA) does not expose a backlight, only the palette change remains. The switch between `None`/`Night` must be done with a one-frame transition (no flicker): the next level's theme is resolved on the tick and the whole screen is redrawn.

## 6. API and migration in steps (without breaking anything)

| Step | Change | Files | Risk | Tests |
|---|---|---|---|---|
| T1 | Extract contrast checks into a rules table (`CONTRAST_RULES`) and extend the test to accents and `selection`; without changing hex values. It only fails/warns on what was already measured in 1.1 (mark as `known_failures` until step T6) | `theme.rs` (tests) | Low | `cargo test theme` |
| T2 | Introduce `Rgb`, `ColorTable`, `ThemeDef`; convert the 5 `const [u32;23]` tables to `ThemeDef` (same information, named). `Theme::denno/legacy` now build from `ThemeDef`. Equivalence test: for the 9 themes and 4 modes, the resulting `Theme` is field-for-field identical to the previous one (golden) | `theme.rs` | Medium: it is the step with the most lines, but the golden covers it | golden of 9 x 4 themes |
| T3 | Add `stale`, `series`, `ramp`. Use them in `trends_card`, `network_card`, `nodes_view` instead of `signal/data` by hand. Remove the compat fields and migrate their (few) uses | `theme.rs`, `trends_card.rs`, `network_card.rs`, `nodes_view.rs` | Low | existing card tests |
| T4 | `ThemeRegistry` with a `(id, dim, mode, night)` cache; `ui/mod.rs:128` and `:204` read from the registry. `App` keeps the registry (or `ui` keeps it in `Ctx`) | `theme.rs`, `ui/mod.rs`, `app.rs` (new field) | Medium (touches App state; coordinate with the config reload changes in `App`) | cached `resolve` == direct `resolve` |
| T5 | User YAML loader (`themes/*.yaml`), contrast validation with warnings, Config selector that lists `registry.names()`, fallback with a warning | `theme.rs`, `config.rs` (`ui.themes_dir`), `config_view.rs`, `app.rs:985` | Medium | tests: valid YAML, invalid, partial with `extends`, misspelled color, nonexistent name |
| T6 | `claro` palette + 3.3 adjustments + revised `DimLevel::Standby`; remove `known_failures` | `theme.rs` | Low | contrast of all themes passes with no exceptions |
| T7 | Conversion to 256/16 in CIELAB + semantic 16-color map + distinct-index test | `theme.rs` | Low | mode tests |
| T8 | `Night` + `ui.night_*` config; hook with `BrightnessManager` | `theme.rs`, `config.rs`, `app.rs`, `ui/mod.rs` | Medium | resolve in night; transition |

Each step leaves the tree compiling and the tests green. T1-T3 do not change any visible output; T5 is
the first with new config (everything `#[serde(default)]`, an old `config.yaml` loads the same).

## 7. Contrast verification (how to reproduce)

Formula (identical to `theme::contrast_ratio`): WCAG relative luminance with linear sRGB (`0.2126R+0.7152G+0.0722B`), ratio `(L1+0.05)/(L2+0.05)`.
For color blindness: the Machado et al. 2009 matrix (severity 1.0) applied in linear RGB for deuteranopia; the luminance contrast of the pairs `signal/caution`, `caution/alert`, `signal/alert` is compared. It is an approximate model; it does not replace a test with people.

Proposed permanent Rust test (step T1/T6): walk `ThemeRegistry` and check each row of table 2.2 with
`contrast_ratio`, with the message `theme/pair = value`. Today only the three ink levels over three surfaces are tested.

## 8. Pending / not verified (pending for the project)
- Real cell size on `nodo2` and the kiosk's `TERM`/`COLORTERM` variables: confirm with `stty size` from the kiosk's own session.
- Rendering of `▰▱` and `╱` in `nodo2`'s real kmscon font (it already works on `nodo1` according to the DENNŌ plan).
- Real perception of `claro` and `night` on a VGA screen like `nodo2`'s: test on site.
- The memory impact of the theme cache was not evaluated (expected: < 20 KB).
