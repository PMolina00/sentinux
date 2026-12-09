use super::system_card::{gap, legacy_ctx, wants_ruler};
use crate::i18n::I18n;
use crate::models::WeatherData;
use crate::ui::theme::Theme;
use crate::ui::widgets::{HudFrame, Icons, Readout};
use crate::ui::Ctx;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{BorderType, Paragraph};
use ratatui::Frame;

pub fn render_weather_card(
    f: &mut Frame,
    area: Rect,
    weather: &WeatherData,
    theme: &Theme,
    icons: &Icons,
    i18n: &I18n,
    border_type: BorderType,
) {
    let ctx = legacy_ctx(theme, icons, i18n, border_type);
    render_weather_card_ctx(f, area, weather, &ctx);
}

/// Attribution required by the CC BY 4.0 licence of the Open-Meteo data.
pub const ATTRIBUTION: &str = "Weather data: Open-Meteo.com (CC BY 4.0)";

/// Current weather and forecast in a `WX` `HudFrame`: data in `ink`, days in `ink_dim`.
pub fn render_weather_card_ctx(f: &mut Frame, area: Rect, weather: &WeatherData, ctx: &Ctx) {
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let icons = ctx.icons;
    // With data (weather enabled) the source is credited, since Open-Meteo data is
    // CC BY 4.0. It gets its own line if there is room, otherwise it goes in the label.
    let has_data = !weather.daily_forecast.is_empty() || !weather.last_updated_str.is_empty();
    let roomy = area.height >= 6;
    let mut label = if weather.city_name.is_empty() {
        i18n.hud_label_weather().to_string()
    } else {
        format!("{} · {}", i18n.hud_label_weather(), weather.city_name)
    };
    if has_data && !roomy {
        label.push_str(" · Open-Meteo");
    }
    let inner = HudFrame::new(&label)
        .jp("天気")
        .code("WX")
        .ruler(wants_ruler(area))
        .render_frame(f, area, ctx);
    if inner.height < 3 || inner.width == 0 {
        return;
    }

    let credit = has_data && roomy && inner.height >= 4;
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),                 // Current weather
            Constraint::Min(1),                    // Weekly forecast
            Constraint::Length(u16::from(credit)), // Attribution
        ])
        .split(inner);
    if credit {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                ATTRIBUTION,
                Style::default().fg(t.ink_dim),
            ))),
            chunks[2],
        );
    }

    // 1. Current weather
    let ink = Style::default().fg(t.ink);
    let mut line1 = vec![Span::styled(
        icons.weather_icon(weather.weather_code),
        Style::default().fg(t.signal).add_modifier(Modifier::BOLD),
    )];
    line1.extend(
        Readout::new("", format!("{:.1}", weather.current_temp))
            .unit("°C")
            .spans(ctx),
    );
    line1.push(gap());
    line1.extend(
        Readout::new(
            i18n.label_feels_like(),
            format!("{:.1}", weather.apparent_temp),
        )
        .unit("°C")
        .spans(ctx),
    );
    line1.push(gap());
    line1.push(Span::styled(
        i18n.weather_condition(weather.weather_code),
        ink,
    ));

    let mut line2 = Readout::new(i18n.label_humidity(), weather.humidity_percent.to_string())
        .unit("%")
        .spans(ctx);
    line2.push(gap());
    line2.extend(
        Readout::new(i18n.label_wind(), format!("{:.1}", weather.wind_speed_kmh))
            .unit("km/h")
            .spans(ctx),
    );

    f.render_widget(
        Paragraph::new(vec![Line::from(line1), Line::from(line2)]),
        chunks[0],
    );

    // 2. Weekly forecast
    if !weather.daily_forecast.is_empty() && chunks[1].height >= 1 {
        let forecast_count = weather.daily_forecast.len().min(5);
        let day_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints(vec![
                Constraint::Ratio(1, forecast_count as u32);
                forecast_count
            ])
            .split(chunks[1]);

        for (day, chunk) in weather.daily_forecast.iter().zip(day_chunks.iter()) {
            let day_name = i18n.format_day_short(&day.day_name);
            let day_line1 = Line::from(vec![
                Span::styled(format!("{} ", day_name.to_uppercase()), t.label_style()),
                Span::styled(icons.weather_icon(day.weather_code), ink),
            ]);
            let day_line2 = Line::from(vec![
                Span::styled(
                    format!("{:.0}°", day.temp_min),
                    Style::default().fg(t.ink_muted),
                ),
                Span::styled("/", Style::default().fg(t.ink_dim)),
                Span::styled(
                    format!("{:.0}°", day.temp_max),
                    ink.add_modifier(Modifier::BOLD),
                ),
            ]);
            f.render_widget(Paragraph::new(vec![day_line1, day_line2]), *chunk);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::DailyForecast;
    use crate::ui::components::system_card::tests::{render_buf, screen, Fx, TINY};

    fn weather() -> WeatherData {
        WeatherData {
            city_name: "Greenwich".into(),
            last_updated_str: "12:00".into(),
            current_temp: 21.5,
            apparent_temp: 20.1,
            humidity_percent: 55,
            wind_speed_kmh: 12.0,
            weather_code: 0,
            daily_forecast: (0..7)
                .map(|i| DailyForecast {
                    day_name: "Mon".into(),
                    date_str: String::new(),
                    temp_min: 10.0 + i as f32,
                    temp_max: 20.0 + i as f32,
                    weather_code: 3,
                    condition_text: String::new(),
                    icon: String::new(),
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn readouts_and_forecast() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let w = weather();
        let buf = render_buf(70, 8, |f| render_weather_card_ctx(f, f.area(), &w, &ctx));
        let s = screen(&buf);
        assert!(s.contains("CLIMA · GREENWICH") && s.contains("WX") && s.contains("天気"));
        assert!(s.contains("21.5 °C") && s.contains("SENSACIÓN 20.1 °C"));
        assert!(s.contains("HUMEDAD 55 %") && s.contains("VIENTO 12.0 km/h"));
        assert!(s.contains("Despejado"));
        assert!(s.contains("10°/20°") && s.contains("14°/24°") && !s.contains("15°/25°"));
        assert!(
            s.contains(ATTRIBUTION),
            "Open-Meteo attribution missing: {s}"
        );
    }

    #[test]
    fn attribution_only_with_data_and_in_label_when_small() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        // No data (weather disabled): no attribution
        let empty = WeatherData::default();
        let s = screen(&render_buf(70, 8, |f| {
            render_weather_card_ctx(f, f.area(), &empty, &ctx)
        }));
        assert!(!s.contains("Open-Meteo"), "{s}");
        // Short card: the source goes in the label
        let w = weather();
        let s = screen(&render_buf(70, 5, |f| {
            render_weather_card_ctx(f, f.area(), &w, &ctx)
        }));
        assert!(s.to_uppercase().contains("OPEN-METEO"), "{s}");
    }

    #[test]
    fn tiny_and_empty() {
        let fx = Fx::new();
        let ctx = fx.ctx(true);
        let w = weather();
        let empty = WeatherData::default();
        for (wd, h) in TINY {
            render_buf(wd.max(1), h.max(1), |f| {
                render_weather_card_ctx(f, Rect::new(0, 0, wd, h), &w, &ctx);
                render_weather_card_ctx(f, Rect::new(0, 0, wd, h), &empty, &ctx);
            });
        }
    }
}
