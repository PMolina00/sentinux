//! Themes as data: `ThemeDef` (what is written in YAML) and its conversion to
//! [`Theme`] with inheritance (`extends`) and derivation of omitted slots.

use super::{mix, Theme, BLACK_RGB};
use ratatui::style::Color;
use serde::{Deserialize, Deserializer};
use std::str::FromStr;

/// A theme color: `"#rrggbb"`, `"rrggbb"`, `[r, g, b]`, an ANSI name
/// (`white`, `darkgray`...), an index 0-255 or `reset` (the terminal's own).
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
            return Err(format!("invalid color: {s}"));
        }
        Color::from_str(&s.to_lowercase())
            .map(Self)
            .map_err(|_| format!("invalid color: {s}"))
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

/// Light or dark: decides which way contrast is adjusted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    #[default]
    Dark,
    Light,
}

macro_rules! color_table {
    ($($slot:ident),* $(,)?) => {
        /// Named color table: every slot is optional (inherited or derived).
        #[derive(Clone, Copy, Debug, Default, Deserialize)]
        #[serde(default)]
        pub struct ColorTable {
            $(pub $slot: Option<ThemeColor>,)*
        }

        impl ColorTable {
            /// `self` wins; anything missing comes from `base`.
            fn over(self, base: &ColorTable) -> ColorTable {
                ColorTable { $($slot: self.$slot.or(base.$slot),)* }
            }
        }

        /// Slot names (to warn about unknown keys).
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

/// A theme definition as written in YAML.
#[derive(Clone, Debug, Deserialize)]
pub struct ThemeDef {
    pub id: String,
    /// Theme that undeclared slots are inherited from. For user themes it
    /// defaults to `sec9`; built-in themes do not inherit.
    #[serde(default)]
    pub extends: Option<String>,
    #[serde(default)]
    pub scheme: Option<Scheme>,
    /// `false` = use the terminal background (bg/panel/panel2 = reset)
    #[serde(default)]
    pub paint_background: Option<bool>,
    #[serde(default)]
    pub colors: ColorTable,
    /// Chart series colors: CPU, RAM, RX, TX, disk, extra
    #[serde(default)]
    pub series: Option<Vec<ThemeColor>>,
    /// Low -> critical ramp (5 steps)
    #[serde(default)]
    pub ramp: Option<Vec<ThemeColor>>,
}

impl ThemeDef {
    /// Layers `self` over `base` (`extends` inheritance). If the child changes
    /// an accent without giving its soft variant, the soft one is re-derived
    /// from the new accent instead of inheriting the parent's.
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

    /// Builds the base theme (24-bit, not dimmed). `fallback` fills in missing
    /// required slots (sec9).
    pub fn build(&self, id: &'static str, fallback: &ColorTable) -> Theme {
        let c = self.colors;
        let req = |own: Option<ThemeColor>, fb: Option<ThemeColor>| {
            own.or(fb).map_or(Color::Reset, |x| x.0)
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
            own.map_or_else(|| mix(accent, reference, 0.82), |x| x.0)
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
            .map_or_else(|| mix(line_strong, panel_ref, 0.45), |x| x.0);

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
            on_caution: c.on_caution.map_or(on_signal, |x| x.0),
            alert,
            alert_soft: soft(c.alert_soft, alert),
            on_alert: c.on_alert.map_or(on_signal, |x| x.0),
            nominal,
            focus: c.focus.map_or(signal, |x| x.0),
            selection: c
                .selection
                .map_or_else(|| mix(signal, panel_ref, 0.78), |x| x.0),
            stale: c.stale.map_or(ink_dim, |x| x.0),
            series,
            ramp,
        }
    }
}

/// Unrecognized top-level and `colors` keys (a warning, not an error).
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
        assert!(p("weird-green").is_err());
        let v: Vec<ThemeColor> = serde_yaml::from_str("[[1, 2, 3], \"#ffffff\", 42]").unwrap();
        assert_eq!(v[0].0, Color::Rgb(1, 2, 3));
        assert_eq!(v[1].0, Color::Rgb(255, 255, 255));
        assert_eq!(v[2].0, Color::Indexed(42));
    }

    #[test]
    fn unknown_keys_are_reported() {
        let y: serde_yaml::Value =
            serde_yaml::from_str("id: x\nfoo: 1\ncolors:\n  ink: '#ffffff'\n  inky: '#000000'\n")
                .unwrap();
        assert_eq!(unknown_keys(&y), vec!["foo", "colors.inky"]);
    }
}
