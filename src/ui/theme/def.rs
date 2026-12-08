//! Temas como datos: `ThemeDef` (lo que se escribe en YAML) y su conversión a
//! [`Theme`] con herencia (`extends`) y derivación de los slots omitidos.

use super::{mix, Theme, BLACK_RGB};
use ratatui::style::Color;
use serde::{Deserialize, Deserializer};
use std::str::FromStr;

/// Un color de tema: `"#rrggbb"`, `"rrggbb"`, `[r, g, b]`, un nombre ANSI
/// (`white`, `darkgray`...), un índice 0-255 o `reset` (el del terminal).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeColor(pub Color);

impl ThemeColor {
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        let hexpart = s.strip_prefix('#').unwrap_or(s);
        if hexpart.len() == 6 && hexpart.chars().all(|c| c.is_ascii_hexdigit()) {
            let v = u32::from_str_radix(hexpart, 16).map_err(|e| e.to_string())?;
            return Ok(Self(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)));
        }
        if s.starts_with('#') {
            return Err(format!("color inválido: {s}"));
        }
        Color::from_str(&s.to_lowercase())
            .map(Self)
            .map_err(|_| format!("color inválido: {s}"))
    }
}

impl<'de> Deserialize<'de> for ThemeColor {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Index(u8),
            Rgb([u8; 3]),
        }
        match Raw::deserialize(d)? {
            Raw::Text(s) => ThemeColor::parse(&s).map_err(serde::de::Error::custom),
            Raw::Index(i) => Ok(ThemeColor(Color::Indexed(i))),
            Raw::Rgb([r, g, b]) => Ok(ThemeColor(Color::Rgb(r, g, b))),
        }
    }
}

/// Claro u oscuro: decide hacia dónde se ajusta el contraste.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    #[default]
    Dark,
    Light,
}

macro_rules! color_table {
    ($($slot:ident),* $(,)?) => {
        /// Tabla de colores con nombre: cada slot es opcional (se hereda o se deriva).
        #[derive(Clone, Copy, Debug, Default, Deserialize)]
        #[serde(default)]
        pub struct ColorTable {
            $(pub $slot: Option<ThemeColor>,)*
        }

        impl ColorTable {
            /// `self` gana; lo que falte viene de `base`.
            fn over(self, base: &ColorTable) -> ColorTable {
                ColorTable { $($slot: self.$slot.or(base.$slot),)* }
            }
        }

        /// Nombres de los slots (para avisar de claves desconocidas).
        pub const SLOT_NAMES: &[&str] = &[$(stringify!($slot)),*];
    };
}

color_table!(
    bg,
    panel,
    panel2,
    line,
    line_strong,
    tick,
    ink,
    ink_muted,
    ink_dim,
    signal,
    signal_soft,
    on_signal,
    data,
    data_soft,
    caution,
    caution_soft,
    on_caution,
    alert,
    alert_soft,
    on_alert,
    nominal,
    focus,
    selection,
    stale,
);

/// Definición de un tema tal como se escribe en YAML.
#[derive(Clone, Debug, Deserialize)]
pub struct ThemeDef {
    pub id: String,
    /// Tema del que se heredan los slots no declarados. En temas de usuario,
    /// `sec9` si se omite; los incluidos no heredan.
    #[serde(default)]
    pub extends: Option<String>,
    #[serde(default)]
    pub scheme: Option<Scheme>,
    /// `false` = usar el fondo del terminal (bg/panel/panel2 = reset)
    #[serde(default)]
    pub paint_background: Option<bool>,
    #[serde(default)]
    pub colors: ColorTable,
    /// Colores de series de gráficos: CPU, RAM, RX, TX, disco, extra
    #[serde(default)]
    pub series: Option<Vec<ThemeColor>>,
    /// Rampa bajo -> crítico (5 pasos)
    #[serde(default)]
    pub ramp: Option<Vec<ThemeColor>>,
}

impl ThemeDef {
    /// Mezcla `self` sobre `base` (herencia de `extends`). Si el hijo cambia
    /// un acento sin dar su versión suave, la suave se vuelve a derivar del
    /// acento nuevo en lugar de heredar la del padre.
    pub fn over(&self, base: &ThemeDef) -> ThemeDef {
        let c = &self.colors;
        let mut b = base.colors;
        if c.signal.is_some() {
            if c.signal_soft.is_none() {
                b.signal_soft = None;
            }
            if c.selection.is_none() {
                b.selection = None;
            }
            if c.focus.is_none() {
                b.focus = None;
            }
        }
        if c.data.is_some() && c.data_soft.is_none() {
            b.data_soft = None;
        }
        if c.caution.is_some() && c.caution_soft.is_none() {
            b.caution_soft = None;
        }
        if c.alert.is_some() && c.alert_soft.is_none() {
            b.alert_soft = None;
        }
        if c.ink_dim.is_some() && c.stale.is_none() {
            b.stale = None;
        }
        ThemeDef {
            id: self.id.clone(),
            extends: None,
            scheme: self.scheme.or(base.scheme),
            paint_background: self.paint_background.or(base.paint_background),
            colors: c.over(&b),
            series: self.series.clone().or_else(|| base.series.clone()),
            ramp: self.ramp.clone().or_else(|| base.ramp.clone()),
        }
    }

    pub fn scheme(&self) -> Scheme {
        self.scheme.unwrap_or_default()
    }

    /// Construye el tema base (24 bits, sin atenuar). `fallback` completa los
    /// slots obligatorios que falten (sec9).
    pub fn build(&self, id: &'static str, fallback: &ColorTable) -> Theme {
        let c = self.colors;
        let req = |own: Option<ThemeColor>, fb: Option<ThemeColor>| {
            own.or(fb).map(|x| x.0).unwrap_or(Color::Reset)
        };
        let paint = self.paint_background.unwrap_or(true);
        let surface = |own: Option<ThemeColor>, fb: Option<ThemeColor>| {
            if paint {
                req(own, fb)
            } else {
                Color::Reset
            }
        };
        let bg = surface(c.bg, fallback.bg);
        let panel = surface(c.panel, fallback.panel);
        let panel2 = surface(c.panel2, fallback.panel2);
        let reference = match bg {
            rgb @ Color::Rgb(..) => rgb,
            _ => BLACK_RGB,
        };
        let panel_ref = match panel {
            rgb @ Color::Rgb(..) => rgb,
            _ => reference,
        };
        let soft = |own: Option<ThemeColor>, accent: Color| {
            own.map(|x| x.0)
                .unwrap_or_else(|| mix(accent, reference, 0.82))
        };

        let line = req(c.line, fallback.line);
        let line_strong = req(c.line_strong, fallback.line_strong);
        let ink = req(c.ink, fallback.ink);
        let ink_muted = req(c.ink_muted, fallback.ink_muted);
        let ink_dim = req(c.ink_dim, fallback.ink_dim);
        let signal = req(c.signal, fallback.signal);
        let data = req(c.data, fallback.data);
        let caution = req(c.caution, fallback.caution);
        let alert = req(c.alert, fallback.alert);
        let nominal = req(c.nominal, fallback.nominal);
        let on_signal = req(c.on_signal, fallback.on_signal);
        let tick = c
            .tick
            .map(|x| x.0)
            .unwrap_or_else(|| mix(line_strong, panel_ref, 0.45));

        let series_default = [signal, signal, data, data, nominal, caution];
        let ramp_default = [nominal, signal, caution, alert, alert];
        let mut series = series_default;
        if let Some(s) = &self.series {
            for (dst, src) in series.iter_mut().zip(s) {
                *dst = src.0;
            }
        }
        let mut ramp = ramp_default;
        if let Some(r) = &self.ramp {
            for (dst, src) in ramp.iter_mut().zip(r) {
                *dst = src.0;
            }
        }

        Theme {
            id,
            is_dimmed: false,
            is_night: false,
            bg,
            panel,
            panel2,
            line,
            line_strong,
            tick,
            ink,
            ink_muted,
            ink_dim,
            signal,
            signal_soft: soft(c.signal_soft, signal),
            on_signal,
            data,
            data_soft: soft(c.data_soft, data),
            caution,
            caution_soft: soft(c.caution_soft, caution),
            on_caution: c.on_caution.map(|x| x.0).unwrap_or(on_signal),
            alert,
            alert_soft: soft(c.alert_soft, alert),
            on_alert: c.on_alert.map(|x| x.0).unwrap_or(on_signal),
            nominal,
            focus: c.focus.map(|x| x.0).unwrap_or(signal),
            selection: c
                .selection
                .map(|x| x.0)
                .unwrap_or_else(|| mix(signal, panel_ref, 0.78)),
            stale: c.stale.map(|x| x.0).unwrap_or(ink_dim),
            series,
            ramp,
        }
    }
}

/// Claves de primer nivel y de `colors` que no se reconocen (aviso, no error).
pub fn unknown_keys(yaml: &serde_yaml::Value) -> Vec<String> {
    const TOP: &[&str] = &[
        "id",
        "extends",
        "scheme",
        "paint_background",
        "colors",
        "series",
        "ramp",
    ];
    let mut out = Vec::new();
    let Some(map) = yaml.as_mapping() else {
        return out;
    };
    for (k, v) in map {
        let Some(k) = k.as_str() else { continue };
        if !TOP.contains(&k) {
            out.push(k.to_string());
        }
        if k == "colors" {
            if let Some(cm) = v.as_mapping() {
                for ck in cm.keys().filter_map(|k| k.as_str()) {
                    if !SLOT_NAMES.contains(&ck) {
                        out.push(format!("colors.{ck}"));
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_formats() {
        let p = |s| ThemeColor::parse(s).map(|c| c.0);
        assert_eq!(p("#0a1b2c"), Ok(Color::Rgb(10, 27, 44)));
        assert_eq!(p("0A1B2C"), Ok(Color::Rgb(10, 27, 44)));
        assert_eq!(p("reset"), Ok(Color::Reset));
        assert_eq!(p("White"), Ok(Color::White));
        assert_eq!(p("darkgray"), Ok(Color::DarkGray));
        assert!(p("#12345").is_err());
        assert!(p("verde-raro").is_err());
        let v: Vec<ThemeColor> = serde_yaml::from_str("[[1, 2, 3], \"#ffffff\", 42]").unwrap();
        assert_eq!(v[0].0, Color::Rgb(1, 2, 3));
        assert_eq!(v[1].0, Color::Rgb(255, 255, 255));
        assert_eq!(v[2].0, Color::Indexed(42));
    }

    #[test]
    fn unknown_keys_are_reported() {
        let y: serde_yaml::Value =
            serde_yaml::from_str("id: x\nfoo: 1\ncolors:\n  ink: '#ffffff'\n  tinta: '#000000'\n")
                .unwrap();
        assert_eq!(unknown_keys(&y), vec!["foo", "colors.tinta"]);
    }
}
