# Propuesta: sistema de temas de Sentinux

[English](ui-temas-propuesta.md) | **Español**

Nota de desarrollo dirigida a quien contribuya a la interfaz. Es una **propuesta de diseño** del sistema de temas, escrita a partir de un análisis del código anterior (cuando los temas vivían en un único `src/ui/theme.rs` de unas 800 líneas). Parte de ella ya está implementada: hoy los temas viven en `src/ui/theme/` (`def.rs`, `registry.rs`, `contrast_rules.rs` y los temas incorporados en `builtin.yaml`, entre ellos `claro`) y la configuración tiene claves `ui.night_*`. Por eso las secciones "Cómo está hoy" y las referencias de archivo y línea describen el estado previo y pueden no coincidir con el código actual; los pasos T1 a T8 de la sección 6 conservan su valor como plan y no se ha verificado aquí cuáles están completos. Los ejemplos usan una flota de hosts de ejemplo: `nodo1` es el kiosk principal y `nodo2` el segundo kiosk (pantalla VGA).

El análisis se hizo solo sobre el diseño; no modificó código.
Los valores de contraste de este documento se calcularon con la misma fórmula WCAG 2.x que usa
`theme::contrast_ratio` (script Python de verificación descrito al final; los números de los temas
actuales son medidos, los de las paletas nuevas son propuestas verificadas).

## 1. Cómo está hoy (hallazgos)

| Hecho | Dónde |
|---|---|
| 9 temas: `sec9` (defecto), `neotokyo`, `wired`, `bebop`, `valkyrie` (DENNŌ, hex en `const [u32; 23]`), `mocha`, `nord`, `cyberpunk` (viejos, vía `Theme::legacy`) y `monochrome` | `theme.rs:10-20`, `:100-111`, `:365-466` |
| `Theme` es un struct `Copy` de 23 slots semánticos + 9 campos "compat" (`fg primary secondary success warning danger muted card_border card_title`) duplicados de los nuevos | `theme.rs:76-125`, `sync_compat` `:473` |
| Tablas por posición (`[u32; 23]`): el orden se documenta en un comentario; un slot mal puesto no lo detecta el compilador | `theme.rs:129-152` |
| Los temas viejos no pintan fondo (`bg/panel/panel2 = Reset`) y derivan los "soft" mezclando 82% a negro | `theme.rs:340-370` |
| Degradación de color en tiempo de ejecución: `ColorMode` {TrueColor, Ansi256, Ansi16, Mono}; `detect` lee `ui.color_mode`, `NO_COLOR`, `COLORTERM`, `TERM` (una sola vez, `OnceLock`). `TERM=linux` -> 16 colores; si nada indica lo contrario -> TrueColor | `theme.rs:25-90` |
| Conversión RGB -> 256 / 16 por distancia euclídea en RGB (no perceptual) | `theme.rs:241-300` |
| Atenuado de standby: cada slot de texto/acento se mezcla 55% hacia `bg` | `apply_dim`, `theme.rs:520-545` |
| `Theme::resolve` se ejecuta en CADA frame (`ui/mod.rs:128`) y otra vez para el banner crítico (`:204`) y para cada muestra del editor (`config_view.rs:143`) | ver sección 7 |
| Selección de tema en Config: `THEME_NAMES` circular (`app.rs:988`); nombre desconocido cae a `sec9` en silencio | `app.rs:985-996` |
| Colores hardcodeados fuera de `theme.rs`: **3 ocurrencias** de `Color::` en `src/ui` (sin contar tests): `ui/mod.rs:229-230` (scanlines: `Rgb(0,0,0)` y patrón `Rgb(..)`) y `standby_view.rs:1036` (`Color::Reset` en un test). Prácticamente cero: la migración a slots está hecha. | `grep -rn "Color::" src/ui` |
| Quedan usos de `Theme::get("sec9", ..)` fuera de `theme.rs` en wrappers "legacy" y tests (`header.rs:294`, `system_card.rs:353`, `standby_view.rs:957/1050`, `config_view.rs:472`, `hud.rs:949`) y 14 referencias a `legacy_ctx` (API antigua con `&Theme, &Icons, &I18n, BorderType` sueltos) | ver sección 7 de `ui-ux.es.md` |
| Umbrales de color hardcodeados en tarjetas (no son colores pero deciden el color): 0,75/0,9 (`hud.rs:282`, `system_card.rs:205`), temperatura CPU 75/85 (`system_card.rs:197`), disco 50/60 (`storage_card.rs:108`), obsoleto 30 s (`nodes_view.rs:20`) | |
| No hay temas de usuario: todo es `match` por nombre en el binario | `theme.rs:365` |

Fortalezas a conservar: tokens ya semánticos (`signal/data/caution/alert/nominal`), regla "todo estado
lleva palabra, nunca solo color", degradación automática, test de contraste AA para la tinta, tests
de resolución en todos los modos.

### 1.1 Contraste medido de los temas DENNŌ actuales (WCAG, en truecolor)

| Par | sec9 | neotokyo | wired | bebop | valkyrie |
|---|---|---|---|---|---|
| ink / bg | 16,8 | 17,5 | 13,2 | 15,9 | 16,7 |
| ink_muted / panel | 9,4 | 9,9 | 8,5 | 8,9 | 8,8 |
| ink_dim / panel | 6,2 | 6,1 | 6,0 | 5,7 | 5,9 |
| ink_dim / panel2 | 6,8 | 6,5 | **4,51** | 6,2 | 6,4 |
| signal / panel | 12,9 | 5,3 | 7,8 | 9,4 | 15,8 |
| caution / panel | 10,6 | 13,4 | 6,9 | 14,3 | 10,4 |
| alert / panel | **4,88** | 7,4 | 6,3 | 6,1 | 5,8 |
| tick / panel (segmentos apagados) | 2,0 | 1,5 | 2,4 | 1,7 | 1,5 |
| line_strong / bg (bordes) | 4,3 | 4,1 | 3,8 | 4,1 | 4,4 |
| signal / selection (fila elegida) | 7,1 | **3,66** | 5,2 | 6,0 | 7,9 |

Hallazgos:
- Todos pasan AA (4,5) para texto de tres niveles, salvo `wired` `ink_dim/panel2` que queda en el límite (4,51). Hoy el test solo cubre `ink*`, no acentos.
- `neotokyo` `signal` sobre `selection` es 3,66: texto rojo en negrita sobre la fila elegida del editor/listas; no llega a AA (para texto grande/negrita 3:1 sí).
- Los segmentos apagados (`tick`) están a 1,5-2,4: es decoración deliberada, pero a distancia el "vacío" del medidor casi no se ve en `neotokyo`/`valkyrie`. Subir a >= 2,2 ayuda a leer la escala.
- **Standby**: con `apply_dim` al 55% la tinta cae a 4,0 (`ink`), 2,9 (`ink_muted`) y 2,2 (`ink_dim`) sobre `bg` en `sec9`. Es el efecto buscado (bajar brillo + burn-in) pero la fecha/etiquetas secundarias del standby a 2-3 m con VGA ruidoso se pierden. Ver `night` abajo.
- Daltonismo (simulación Machado, deuteranopía, sobre `sec9`): `signal` (verde) y `caution` (ámbar) tienen contraste de luminancia 1,07:1 entre sí y `caution`/`alert` 1,94. El medidor `▰▰▰` verde/ámbar/rojo se distingue casi solo por la palabra ALTO/LÍMITE. Las palabras ya están (regla DENNŌ), pero el color solo no ayuda. En `wired` (claro) la tríada colapsa más: 1,2-1,5.

## 2. Diseño objetivo

### 2.1 Principios
1. **Temas como datos**, no como código: un `ThemeDef` (nombres de token -> color) que se puede construir desde `const` embebidas o desde YAML de usuario.
2. **Tokens con nombre** (campos de struct, no posiciones de array). Un slot faltante en un tema de usuario se completa desde el tema base (`extends`) o se deriva.
3. **Derivación en un solo lugar**: `soft`, `tick`, `selection`, versión "dim" y "night" salen de funciones puras sobre los tokens base, no de tablas aparte.
4. **Degradación explícita**: truecolor -> 256 -> 16 -> mono con conversión perceptual (CIELAB/ΔE) y un chequeo de contraste *después* de convertir.
5. **Resolver una sola vez** (al cargar config o cambiar tema/modo), no por frame.
6. **Compatibilidad**: los 9 nombres actuales siguen existiendo con los mismos hex; `theme: nombre` en `config.yaml` sigue funcionando; un nombre inválido avisa (no solo cae a `sec9`).

### 2.2 Tabla de tokens

Se mantienen los 23 slots actuales (mismos nombres, para no tocar las ~190 llamadas) y se agregan los marcados con (+).

| Grupo | Token | Uso | Regla de contraste (min, sobre) |
|---|---|---|---|
| Superficies | `bg` | fondo de pantalla | - |
| | `panel` | interior de tarjetas | - |
| | `panel2` | pozos (procesos, respuestas), popups | - |
| Líneas | `line` | borde fino | decorativo (>= 1,3) |
| | `line_strong` | esquineros, regla | >= 3,0 sobre `bg` |
| | `tick` | segmento apagado, marcas de regla | >= 2,0 sobre `panel` |
| Texto | `ink` | valor principal | >= 7 sobre `bg`/`panel` |
| | `ink_muted` | texto secundario | >= 4,5 sobre las 3 superficies |
| | `ink_dim` | etiquetas / rótulos | >= 4,5 sobre las 3 superficies |
| Acento | `signal`, `signal_soft`, `on_signal` | local, activo, foco; fondo suave; texto sobre acento | `signal` >= 4,5 sobre `panel` y `selection`; `on_signal` >= 4,5 sobre `signal` |
| | `data`, `data_soft` | remoto, referencias | >= 4,5 sobre `panel` |
| Estado | `nominal` | bien | >= 4,5 sobre `panel` |
| | `caution`, `caution_soft`, `on_caution` | atención | >= 4,5 sobre `panel`; `on_caution` >= 4,5 sobre `caution` |
| | `alert`, `alert_soft`, `on_alert` | fallo | >= 4,5 sobre `panel`; `on_alert` >= 4,5 sobre `alert` |
| Interacción | `focus` | marco/cursor de foco | >= 4,5 sobre `panel` |
| | `selection` | fondo de fila elegida | `ink` y `signal` >= 4,5 sobre él |
| Series (+) | `series[0..5]` | colores de series de gráficos (CPU, RAM, RX, TX, disco, extra) | cada una >= 3,0 sobre `panel` y entre sí luminancia distinta (ver 4.2) |
| Estado (+) | `stale` | dato obsoleto/desconectado (hoy `ink_dim`+itálica) | >= 3,0 sobre `panel` (se ve, pero apagado) |
| Escala (+) | `ramp[0..4]` | rampa secuencial para heatmaps/barras de carga (bajo -> crítico) | monótona en luminancia (ver 4.2) |

Los campos "compat" (`fg primary secondary success warning danger muted card_border card_title`) se
eliminan en el paso 3 del plan, después de migrar sus usos (hoy casi no se usan fuera de `theme.rs`:
verificar con `grep` en el paso).

### 2.3 Structs Rust propuestos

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

`Theme` sigue siendo `Copy` y de campos públicos: el cambio es invisible para tarjetas y vistas. Los
helpers existentes (`signal_style`, `frame_style`, `chip_style`, `stale_style`...) pasan sin cambios.
El `&'static str` de `id` se cambia por índice si hace falta `Copy` (o `Arc<str>`; el kiosk solo
compara ids en el editor).

### 2.4 Formato YAML de tema de usuario

Ubicación (alta prioridad de búsqueda, la primera que exista): `ui.themes_dir` en `config.yaml`, o
`<dir de config.yaml>/themes/*.yaml`. El nombre del tema es `id`. Un archivo inválido NO tumba la app:
se ignora y queda un aviso en `ThemeRegistry::warnings` (visible en Config y en el log).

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

Reglas de carga:
1. Se parsea con `serde_yaml` (ya es dependencia). `deny_unknown_fields` desactivado: una clave desconocida es aviso, no error (compatibilidad hacia adelante).
2. Colores aceptados: `"#rrggbb"`, `"rrggbb"`, `[r,g,b]`, `reset`. Todo lo demás -> aviso y se usa el valor heredado.
3. **Validación de contraste al cargar** (misma tabla de 2.2): los pares que no llegan al mínimo generan un aviso `warnings` ("ink_dim/panel2 = 3,8 < 4,5") pero el tema se carga igual. Con `ui.enforce_contrast: true` los tokens de texto se ajustan automáticamente (ver 2.5).
4. Si `config.theme` no existe: fallback a `sec9` + aviso visible una vez (toast en Config/primer frame), no silencioso.
5. Los 9 temas actuales se embeben como `include_str!` de YAML o, más barato, como `const` Rust construyendo el mismo `ThemeDef` (sin parseo en arranque).

### 2.5 Derivaciones (funciones puras, una sola vez por `resolve`)

```
soft(c)       = mix(c, bg, 0.82)            // dark;  light: mix(c, bg, 0.80)
tick          = ya definido, o mix(line_strong, panel, 0.45)
selection     = ya definido, o mix(signal, panel, 0.78)
stale         = ya definido, o mix(ink_dim, panel, 0.25)
night         = ver sección 5
dim (standby) = mix(slot, bg, 0.55)  // hoy; propuesta: 0.40 para ink/ink_muted (ver 5)
ensure_contrast(fg, bg, min) -> fg'   // si cr < min: mover fg hacia blanco (dark) o negro (light) en pasos de 4% en Lab-L hasta cumplir; si no llega, deja el original y avisa
```

### 2.6 Profundidad de color: 16 / 256 / truecolor y kmscon

Estado conocido: en `nodo2`, `kmscon` es la versión **v10.0.4** (`kmscon --version`).
El tamaño en celdas y el `TERM` del kiosk **no se pudieron medir** (sin permisos para leer `/dev/tty1` ni el entorno del proceso kmscon). Supuestos (pendientes de verificar):
- kmscon 10 anuncia y dibuja truecolor (SGR 38;2). En el plan DENNŌ ya se asumió así y se probó en `nodo1`; sin `COLORTERM=truecolor` en el servicio la autodetección actual devuelve TrueColor por el `_ => TrueColor` final de `detect_with` salvo `TERM=linux` (16) o `*256color` (256).
- El kiosk de nodo2 (1366x768, VGA) corre con la fuente del sistema de kmscon; ~170x48 celdas es una estimación (1366/8 = 170, 768/16 = 48).
- **Recomendación**: fijar en `sentinux.service` `Environment=COLORTERM=truecolor` y `TERM=xterm-256color` para el kiosk, y `ui.color_mode: truecolor` en el config.yaml de los kioscos (valor explícito gana sobre autodetección). Mantener `auto` para SSH.

Mejoras de degradación:
1. Conversión 256/16 por distancia en CIELAB en lugar de RGB euclídeo (evita que ámbar y verde caigan en el mismo índice). Costo: una conversión por slot al resolver (~30 colores), cero por frame.
2. En 16 colores, mapa fijo semántico (no por distancia): `signal`->LightGreen/Cyan, `data`->LightBlue... para que los acentos sigan siendo distinguibles; definible en el YAML (`ansi16: { signal: lightgreen, ... }`).
3. Test: tras `resolve` en 16/256, `alert`, `caution`, `nominal` y `signal` deben ser 4 índices distintos; y los pares de texto mantienen >= 3:1 (en 16 colores la tabla real depende del esquema de la terminal, por eso solo se afirma distinción de índices).
4. `Mono`: ya correcto (BOLD/REVERSED). Añadir test de que cada estado tiene palabra y glifo distinto.

## 3. Paletas propuestas

### 3.1 `claro` (seguro para daltonismo; tema nuevo)
Tríada de estado sin depender de rojo/verde: azul (nominal/signal) -> amarillo (precaución) -> naranja-rojo (fallo), más una luminancia creciente y glifos distintos en los medidores (ver `ui-ux.es.md` sección 3.3). Basada en la paleta Okabe-Ito.

| Token | Valor | Contraste medido |
|---|---|---|
| bg | `#0b0f14` | |
| panel | `#121923` | |
| panel2 | `#070a0e` | |
| line | `#222e3b` | |
| line_strong | `#5f7085` | 3,79 sobre bg (>= 3) |
| tick | `#34414f` | ~2,0 sobre panel |
| ink | `#e8eef5` | 16,45 sobre bg |
| ink_muted | `#aab6c4` | 8,58 sobre panel |
| ink_dim | `#8593a3` | 6,33 sobre panel2 |
| signal | `#56b4e9` | 7,65 sobre panel |
| on_signal | `#06121c` | > 7 sobre signal |
| data | `#cc79a7` | 5,77 sobre panel |
| nominal | `#9ad8f5` | 11,37 sobre panel |
| caution | `#f0e442` | 13,36 sobre panel |
| alert | `#ff7a45` | 6,83 sobre panel |
| focus | `#ffffff` | |
| selection | `#1c3550` | ink >= 9 |
| series | `#56b4e9 #e69f00 #cc79a7 #009e73 #f0e442 #d55e00` | (Okabe-Ito completa) |

Separación bajo simulación de deuteranopía (Machado): `signal` -> `#87a4e8` (azul), `caution` -> `#fce34e` (amarillo), `alert` -> `#bfac42` (ocre). Contraste de luminancia signal/caution = 1,91, caution/alert = 1,77. Es mejor que `sec9` (1,07 y 1,94) en el par crítico verde/ámbar, pero alert/caution sigue siendo corto: por eso el diseño obliga a palabra + glifo (`▲`/`!`) y no solo color. **No se afirma que sea "completamente seguro"**: faltan pruebas con protanopía/tritanopía y con una persona daltónica real.

### 3.2 `night` (modo noche, derivado, no es un tema aparte)
Ver sección 5. Paleta ámbar de referencia (para `sec9`-like), medida:

| Token | Valor | Contraste |
|---|---|---|
| bg | `#080400` | |
| panel | `#120a02` | |
| ink | `#e8a35a` | 9,55 sobre bg |
| ink_muted | `#c08040` | 5,98 sobre panel |
| ink_dim | `#a06a30` | 4,54 sobre panel2 |
| signal | `#ff9a3c` | 9,29 sobre panel |
| caution | `#ffc040` | 12,02 sobre panel |
| alert | `#ff5a3c` | 6,34 sobre panel |
| nominal | `#d9a066` | 8,57 sobre panel |
| line_strong | `#7a4a1c` | 2,75 (decorativo; bordes tenues a propósito) |

Por qué ámbar/rojo: sin canal azul-verde dominante, la pantalla emite menos luz de 450-550 nm, que es la que más molesta en una habitación a oscuras y la que más afecta el sueño. El `alert` rojo-naranja y el `caution` amarillo se siguen diferenciando por luminancia (12,0 vs 6,3) y por palabra.

### 3.3 Retoques a los temas actuales (propuestos, bajo riesgo)
Cada cambio es un ajuste de 1 hex; no se aplican sin confirmación del usuario porque son decisión estética.
| Tema | Token | Hoy | Propuesta | Motivo |
|---|---|---|---|---|
| wired | ink_dim | `#625846` | `#5a5040` (mas oscuro) | ink_dim/panel2 de 4,51 a >= 5 |
| neotokyo | selection | `#5a1520` | `#3a0e15` | signal/selection de 3,66 a ~5 |
| neotokyo, valkyrie | tick | `#4c2a29` / `#3a4d10`? | subir ~10% de luminosidad | tick/panel >= 2,0 |
| sec9 | alert | `#f43f2f` | `#ff5a48` | alert/panel de 4,88 a ~6 (más margen AA) |

(Valores exactos a calcular con la herramienta de verificación del paso 2 del plan; los marcados con `?` están sin calcular.)

## 4. Gráficos: colores de series y rampa

### 4.1 Series
Hoy las series se pintan con `signal` (CPU, RAM) y `data` (RX, TX) a mano (`trends_card.rs:29-62`). Propuesta: `theme.series[i]` con asignación estable por métrica (CPU=0, RAM=1, RX=2, TX=3, disco=4, extra=5), de modo que un mismo color signifique siempre lo mismo en toda la app (tarjeta, tendencias, nodos).

### 4.2 Reglas de diseño de series y rampa
- Cada serie >= 3,0 sobre `panel` (gráficos son "componentes UI", WCAG 1.4.11 pide 3:1).
- Pares adyacentes en la leyenda distinguibles también por luminancia (diferencia >= 1,5:1) para que sobrevivan a daltonismo y a monocromo.
- `ramp[0..4]` (bajo, normal, alto, límite, crítico): luminancia no decreciente salvo el último que puede subir en saturación; sirve para heatmaps y barras de umbral. En `claro`: `#1b4f72 #56b4e9 #f0e442 #ff7a45 #ff2d55` (a verificar con el script).
- En terminales de 16 colores `series` y `ramp` se mapean a índices fijos por semántica (no por distancia).

## 5. Modo noche y atenuación

Hoy: `apply_dim` (standby) = mezcla 55% hacia `bg`, igual para todo. Problemas medidos: `ink_dim` baja a 2,2:1 (sec9). Y el brillo de la pantalla ya se baja por hardware (`brightnessctl`) en standby; el atenuado de color es adicional.

Propuesta: tres niveles en `DimLevel`:
| Nivel | Cuándo | Transformación |
|---|---|---|
| `None` | uso normal | - |
| `Standby` | salvapantallas ambiental (hoy) | `ink`, `ink_muted` al 40% hacia `bg` (en vez de 55%); acentos 50%; `ink_dim`/`line` al 55% (decorativos). Resultado esperado `ink` >= 5:1 |
| `Night` | horario nocturno (nuevo, `ui.night_mode`) | se mapea todo a la rampa ámbar de 3.2 conservando la luminancia relativa de cada slot (L de Lab del original, matiz ámbar fijo) y se aplica `ensure_contrast(…, 4.5)` a los tokens de texto |

Configuración propuesta:
```yaml
ui:
  night_mode: auto        # off | on | auto (por horario)
  night_from: "22:30"
  night_to: "07:00"
  night_brightness_percent: 15   # lo usa BrightnessManager de un kiosk como `nodo2`
```
Alcance: el modo noche cambia colores (UI) y *pide* el brillo (hardware) al gestor de brillo; si la pantalla (como la VGA de `nodo2`) no expone backlight, queda solo el cambio de paleta. El cambio entre `None`/`Night` debe hacerse con transición de un frame (sin parpadeo): se resuelve el tema del siguiente nivel en el tick y se redibuja entero.

## 6. API y migración por pasos (sin romper nada)

| Paso | Cambio | Archivos | Riesgo | Tests |
|---|---|---|---|---|
| T1 | Extraer pruebas de contraste a una tabla de reglas (`CONTRAST_RULES`) y ampliar el test a acentos y `selection`; sin cambiar hex. Solo falla/avisa lo ya medido en 1.1 (marcar como `known_failures` hasta el paso T6) | `theme.rs` (tests) | Bajo | `cargo test theme` |
| T2 | Introducir `Rgb`, `ColorTable`, `ThemeDef`; convertir las 5 tablas `const [u32;23]` a `ThemeDef` (misma información, nombrada). `Theme::denno/legacy` pasan a construir desde `ThemeDef`. Test de equivalencia: para los 9 temas y 4 modos, el `Theme` resultante es idéntico campo a campo al de antes (golden) | `theme.rs` | Medio: es el paso con más líneas, pero el golden lo cubre | golden de 9 x 4 temas |
| T3 | Añadir `stale`, `series`, `ramp`. Usarlos en `trends_card`, `network_card`, `nodes_view` en lugar de `signal/data` a mano. Quitar los campos compat y migrar sus (pocos) usos | `theme.rs`, `trends_card.rs`, `network_card.rs`, `nodes_view.rs` | Bajo | tests de tarjetas existentes |
| T4 | `ThemeRegistry` con caché `(id, dim, mode, night)`; `ui/mod.rs:128` y `:204` leen del registro. `App` guarda el registro (o `ui` lo guarda en `Ctx`) | `theme.rs`, `ui/mod.rs`, `app.rs` (campo nuevo) | Medio (toca estado de App; coordinar con los cambios de recarga de configuración en `App`) | `resolve` cacheado == `resolve` directo |
| T5 | Cargador YAML de usuario (`themes/*.yaml`), validación de contraste con avisos, selector de Config que lista `registry.names()`, fallback con aviso | `theme.rs`, `config.rs` (`ui.themes_dir`), `config_view.rs`, `app.rs:985` | Medio | tests: YAML válido, inválido, parcial con `extends`, color mal escrito, nombre inexistente |
| T6 | Paleta `claro` + ajustes 3.3 + `DimLevel::Standby` revisado; quitar `known_failures` | `theme.rs` | Bajo | contraste de todos los temas pasa sin excepciones |
| T7 | Conversión a 256/16 en CIELAB + mapa 16 semántico + test de índices distintos | `theme.rs` | Bajo | tests de modos |
| T8 | `Night` + config `ui.night_*`; hook con `BrightnessManager` | `theme.rs`, `config.rs`, `app.rs`, `ui/mod.rs` | Medio | resolver en night; transición |

Cada paso deja el árbol compilando y los tests verdes. T1-T3 no cambian ninguna salida visible; T5 es
el primero con config nueva (todo `#[serde(default)]`, un `config.yaml` viejo carga igual).

## 7. Verificación de contraste (cómo reproducir)

Fórmula (idéntica a `theme::contrast_ratio`): luminancia relativa WCAG con sRGB lineal (`0.2126R+0.7152G+0.0722B`), ratio `(L1+0,05)/(L2+0,05)`.
Para daltonismo: matriz de Machado et al. 2009 (severidad 1,0) aplicada en RGB lineal para deuteranopía; se compara el contraste de luminancia de los pares `signal/caution`, `caution/alert`, `signal/alert`. Es un modelo aproximado; no sustituye una prueba con personas.

Propuesta de test Rust permanente (paso T1/T6): recorrer `ThemeRegistry` y comprobar cada fila de la tabla 2.2 con
`contrast_ratio`, con mensaje `tema/par = valor`. Hoy solo se prueban los tres niveles de tinta sobre tres superficies.

## 8. Pendiente / no verificado (pendientes del proyecto)
- Tamaño real de las celdas en `nodo2` y variables `TERM`/`COLORTERM` del kiosk: confirmar con `stty size` desde la propia sesión del kiosk.
- Renderizado de `▰▱` y de `╱` en la fuente real de kmscon de `nodo2` (ya funciona en `nodo1` según el plan DENNŌ).
- Percepción real de `claro` y `night` en una pantalla VGA como la de `nodo2`: probar en sitio.
- No se evaluó el impacto de memoria de la caché de temas (esperado: < 20 KB).
