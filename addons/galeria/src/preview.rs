//! Vista previa con chafa (opcional) y duracion con ffprobe (opcional).

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use std::path::Path;
use std::process::{Command, Stdio};

/// Ejecuta `chafa --format=symbols --size=WxH <ruta>` y devuelve su salida ANSI.
pub fn chafa(path: &Path, w: u16, h: u16) -> Result<String, String> {
    let out = Command::new("chafa")
        .arg("--format=symbols")
        .arg(format!("--size={w}x{h}"))
        .arg("--animate=off")
        .arg("--")
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("chafa: {e}"))?;
    if !out.status.success() {
        return Err("chafa no pudo procesar el archivo".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Duracion en segundos con ffprobe, si existe.
pub fn ffprobe_duration(path: &Path) -> Option<String> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
            "--",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let secs: f64 = s.trim().parse().ok()?;
    let t = secs.round() as u64;
    Some(if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, (t / 60) % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    })
}

/// Lo que importa de la pista de video para decidir si se vera bien.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoInfo {
    pub codec: String,
    pub width: u32,
    pub height: u32,
}

/// Codec y tamano de la primera pista de video con ffprobe, si existe.
pub fn ffprobe_video(path: &Path) -> Option<VideoInfo> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name,width,height",
            "-of",
            "default=noprint_wrappers=1",
            "--",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    parse_video_info(&String::from_utf8_lossy(&out.stdout))
}

/// Parsea la salida `clave=valor` de ffprobe (en cualquier orden).
pub fn parse_video_info(text: &str) -> Option<VideoInfo> {
    let (mut codec, mut width, mut height) = (None, None, None);
    for line in text.lines() {
        match line.trim().split_once('=') {
            Some(("codec_name", v)) => codec = Some(v.trim().to_lowercase()),
            Some(("width", v)) => width = v.trim().parse().ok(),
            Some(("height", v)) => height = v.trim().parse().ok(),
            _ => {}
        }
    }
    Some(VideoInfo {
        codec: codec.filter(|c| !c.is_empty())?,
        width: width.unwrap_or(0),
        height: height?,
    })
}

/// Aviso "puede verse a tirones" segun la config; `None` si todo bien o si los avisos
/// estan apagados (`sw_decode_max_height` sin definir).
pub fn playback_warning(cfg: &crate::config::Config, v: &VideoInfo) -> Option<String> {
    let max = cfg.sw_decode_max_height?;
    let heavy_codec = cfg.warn_codecs.contains(&v.codec);
    if v.height <= max && !heavy_codec {
        return None;
    }
    let why = if v.height > max {
        format!("{}p > {max}p", v.height)
    } else {
        format!("codec {}", v.codec)
    };
    Some(format!(
        "{} {}x{} ({why}): puede verse a tirones en este equipo",
        v.codec.to_uppercase(),
        v.width,
        v.height
    ))
}

fn ansi16(n: u32, bright: bool) -> Color {
    match (n, bright) {
        (0, false) => Color::Black,
        (1, false) => Color::Red,
        (2, false) => Color::Green,
        (3, false) => Color::Yellow,
        (4, false) => Color::Blue,
        (5, false) => Color::Magenta,
        (6, false) => Color::Cyan,
        (7, false) => Color::Gray,
        (0, true) => Color::DarkGray,
        (1, true) => Color::LightRed,
        (2, true) => Color::LightGreen,
        (3, true) => Color::LightYellow,
        (4, true) => Color::LightBlue,
        (5, true) => Color::LightMagenta,
        (6, true) => Color::LightCyan,
        _ => Color::White,
    }
}

fn apply_sgr(style: &mut Style, params: &[u32]) {
    let mut i = 0;
    while i < params.len() {
        match params[i] {
            0 => *style = Style::default(),
            1 => *style = style.add_modifier(Modifier::BOLD),
            7 => *style = style.add_modifier(Modifier::REVERSED),
            n @ 30..=37 => *style = style.fg(ansi16(n - 30, false)),
            n @ 90..=97 => *style = style.fg(ansi16(n - 90, true)),
            n @ 40..=47 => *style = style.bg(ansi16(n - 40, false)),
            n @ 100..=107 => *style = style.bg(ansi16(n - 100, true)),
            39 => style.fg = None,
            49 => style.bg = None,
            n @ (38 | 48) => {
                let color = match params.get(i + 1) {
                    Some(5) => {
                        let c = params.get(i + 2).copied().unwrap_or(0) as u8;
                        i += 2;
                        Some(Color::Indexed(c))
                    }
                    Some(2) => {
                        let g = |k: usize| params.get(i + k).copied().unwrap_or(0) as u8;
                        let c = Color::Rgb(g(2), g(3), g(4));
                        i += 4;
                        Some(c)
                    }
                    _ => None,
                };
                if let Some(c) = color {
                    *style = if n == 38 { style.fg(c) } else { style.bg(c) };
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// Convierte salida ANSI (solo SGR; el resto de CSI se descarta) en lineas de ratatui.
pub fn ansi_to_lines(s: &str) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut buf = String::new();
    let mut style = Style::default();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => {
                if chars.peek() == Some(&'[') {
                    chars.next();
                    let mut params = String::new();
                    let mut fin = ' ';
                    for d in chars.by_ref() {
                        if d.is_ascii_alphabetic() {
                            fin = d;
                            break;
                        }
                        params.push(d);
                    }
                    if fin == 'm' {
                        if !buf.is_empty() {
                            spans.push(Span::styled(std::mem::take(&mut buf), style));
                        }
                        let ps: Vec<u32> = if params.is_empty() {
                            vec![0]
                        } else {
                            params
                                .split([';', ':'])
                                .map(|p| p.parse().unwrap_or(0))
                                .collect()
                        };
                        apply_sgr(&mut style, &ps);
                    }
                }
            }
            '\n' => {
                if !buf.is_empty() {
                    spans.push(Span::styled(std::mem::take(&mut buf), style));
                }
                lines.push(Line::from(std::mem::take(&mut spans)));
            }
            '\r' => {}
            c if c.is_control() => {}
            c => buf.push(c),
        }
    }
    if !buf.is_empty() {
        spans.push(Span::styled(buf, style));
    }
    if !spans.is_empty() {
        lines.push(Line::from(spans));
    }
    lines
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn parsea_sgr_basico() {
        let l = ansi_to_lines("\x1b[31mhola\x1b[0m x\n\x1b[38;2;1;2;3;48;5;9mab\x1b[0m\n");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].spans[0].content, "hola");
        assert_eq!(l[0].spans[0].style.fg, Some(Color::Red));
        assert_eq!(l[0].spans[1].content, " x");
        assert_eq!(l[1].spans[0].style.fg, Some(Color::Rgb(1, 2, 3)));
        assert_eq!(l[1].spans[0].style.bg, Some(Color::Indexed(9)));
    }

    #[test]
    fn descarta_otras_secuencias() {
        let l = ansi_to_lines("\x1b[?25lab\x1b[2Kc\r\n");
        assert_eq!(l.len(), 1);
        let t: String = l[0].spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(t, "abc");
    }

    fn vi(codec: &str, h: u32) -> VideoInfo {
        VideoInfo {
            codec: codec.into(),
            width: h * 16 / 9,
            height: h,
        }
    }

    #[test]
    fn ffprobe_clave_valor_en_cualquier_orden() {
        let v = parse_video_info("codec_name=hevc\nwidth=1920\nheight=1080\n").unwrap();
        assert_eq!(
            v,
            VideoInfo {
                codec: "hevc".into(),
                width: 1920,
                height: 1080
            }
        );
        let v = parse_video_info("height=720\r\nwidth=1280\r\ncodec_name=H264\r\n").unwrap();
        assert_eq!((v.codec.as_str(), v.height), ("h264", 720));
        assert_eq!(parse_video_info(""), None);
        assert_eq!(parse_video_info("codec_name=h264\n"), None);
        assert_eq!(parse_video_info("codec_name=\nheight=10\n"), None);
    }

    #[test]
    fn aviso_apagado_por_defecto() {
        let c = crate::config::Config::default();
        assert_eq!(playback_warning(&c, &vi("hevc", 2160)), None);
    }

    #[test]
    fn aviso_por_altura_o_por_codec() {
        let mut c = crate::config::Config::default();
        c.sw_decode_max_height = Some(720);
        assert_eq!(playback_warning(&c, &vi("h264", 720)), None);
        assert_eq!(playback_warning(&c, &vi("h264", 480)), None);
        let w = playback_warning(&c, &vi("h264", 1080)).unwrap();
        assert!(w.contains("H264") && w.contains("1080p > 720p"), "{w}");
        assert!(w.ends_with("puede verse a tirones en este equipo"));
        // codec pesado aunque quepa en la altura
        let w = playback_warning(&c, &vi("hevc", 480)).unwrap();
        assert!(w.contains("codec hevc"), "{w}");
        assert!(playback_warning(&c, &vi("vp9", 360)).is_some());
        assert!(playback_warning(&c, &vi("av1", 360)).is_some());
        // lista de codecs vacia: solo cuenta la altura
        c.warn_codecs.clear();
        assert_eq!(playback_warning(&c, &vi("hevc", 480)), None);
        assert!(playback_warning(&c, &vi("hevc", 1080)).is_some());
    }
}
