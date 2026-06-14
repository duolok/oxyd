use ratatui::{
    style::{Color, Style},
    symbols::Marker,
    text::Span,
    widgets::{Axis, Block, Borders, Chart, Dataset, GraphType, Sparkline},
};

/// Interpolate a green -> yellow -> red gradient for a fraction in [0, 1].
/// Used to give bars and graphs the btop-style "heat" coloring.
pub fn gradient_color(frac: f32) -> Color {
    let frac = frac.clamp(0.0, 1.0);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;

    let (r, g, b) = if frac < 0.5 {
        let t = frac / 0.5;
        (
            lerp(46.0, 241.0, t),
            lerp(204.0, 196.0, t),
            lerp(113.0, 15.0, t),
        )
    } else {
        let t = (frac - 0.5) / 0.5;
        (
            lerp(241.0, 231.0, t),
            lerp(196.0, 76.0, t),
            lerp(15.0, 60.0, t),
        )
    };

    Color::Rgb(r as u8, g as u8, b as u8)
}

/// A solid color bucketed by load level (for legends / single-color accents).
pub fn level_color(percentage: f32) -> Color {
    match percentage {
        p if p < 50.0 => Color::Rgb(46, 204, 113),
        p if p < 80.0 => Color::Rgb(241, 196, 15),
        _ => Color::Rgb(231, 76, 60),
    }
}

/// A horizontal bar whose filled cells are individually colored along the
/// gradient, so the bar itself reads as a green->red heat scale.
pub fn gradient_bar(percentage: f32, width: usize) -> Vec<Span<'static>> {
    let pct = percentage.clamp(0.0, 100.0);
    let filled = ((pct / 100.0) * width as f32).round() as usize;
    let filled = filled.min(width);

    let mut spans = Vec::with_capacity(width);
    for i in 0..width {
        if i < filled {
            let frac = if width > 1 {
                i as f32 / (width - 1) as f32
            } else {
                0.0
            };
            spans.push(Span::styled("█", Style::default().fg(gradient_color(frac))));
        } else {
            spans.push(Span::styled("░", Style::default().fg(Color::Rgb(60, 60, 70))));
        }
    }
    spans
}

/// A compact per-core meter line: `C12 ▕███████░░░░▏ 64%`
pub fn core_meter(id: usize, percentage: f32, bar_width: usize) -> Vec<Span<'static>> {
    let mut spans = vec![Span::styled(
        format!("C{:<2} ", id),
        Style::default().fg(Color::Rgb(120, 120, 140)),
    )];
    spans.push(Span::styled("▕", Style::default().fg(Color::Rgb(60, 60, 70))));
    spans.extend(gradient_bar(percentage, bar_width));
    spans.push(Span::styled("▏", Style::default().fg(Color::Rgb(60, 60, 70))));
    spans.push(Span::styled(
        format!(" {:>3.0}%", percentage),
        Style::default().fg(gradient_color(percentage / 100.0)),
    ));
    spans
}

pub fn create_gauge_bar(percentage: f32, width: usize) -> Vec<Span<'static>> {
    gradient_bar(percentage, width)
}

/// A braille line chart for a single 0..y_max series, with a heat-colored line.
pub fn braille_chart<'a>(
    points: &'a [(f64, f64)],
    title: &'a str,
    y_max: f64,
    line_color: Color,
) -> Chart<'a> {
    let x_max = points.len().saturating_sub(1).max(1) as f64;

    let dataset = Dataset::default()
        .marker(Marker::Braille)
        .graph_type(GraphType::Line)
        .style(Style::default().fg(line_color))
        .data(points);

    Chart::new(vec![dataset])
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(title)
                .border_style(Style::default().fg(Color::Rgb(70, 70, 85))),
        )
        .x_axis(Axis::default().bounds([0.0, x_max]))
        .y_axis(
            Axis::default()
                .bounds([0.0, y_max])
                .labels(vec![Span::raw("0"), Span::raw(format!("{:.0}", y_max))])
                .style(Style::default().fg(Color::Rgb(90, 90, 110))),
        )
}

/// A braille chart with two series sharing one Y scale (e.g. net rx/tx).
pub fn dual_braille_chart<'a>(
    first: &'a [(f64, f64)],
    first_color: Color,
    second: &'a [(f64, f64)],
    second_color: Color,
    title: &'a str,
    y_max: f64,
) -> Chart<'a> {
    let x_max = first.len().max(second.len()).saturating_sub(1).max(1) as f64;

    let datasets = vec![
        Dataset::default()
            .marker(Marker::Braille)
            .graph_type(GraphType::Line)
            .style(Style::default().fg(first_color))
            .data(first),
        Dataset::default()
            .marker(Marker::Braille)
            .graph_type(GraphType::Line)
            .style(Style::default().fg(second_color))
            .data(second),
    ];

    Chart::new(datasets)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(title)
                .border_style(Style::default().fg(Color::Rgb(70, 70, 85))),
        )
        .x_axis(Axis::default().bounds([0.0, x_max]))
        .y_axis(
            Axis::default()
                .bounds([0.0, y_max.max(1.0)])
                .style(Style::default().fg(Color::Rgb(90, 90, 110))),
        )
}

#[allow(dead_code)]
pub fn create_sparkline<'a>(data: &'a [u64], title: &'a str, color: Color) -> Sparkline<'a> {
    Sparkline::default()
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(title)
                .style(Style::default().fg(color)),
        )
        .data(data)
        .style(Style::default().fg(color))
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit_index = 0;

    while size >= 1024.0 && unit_index < UNITS.len() - 1 {
        size /= 1024.0;
        unit_index += 1;
    }

    format!("{:.2} {}", size, UNITS[unit_index])
}

/// Bytes-per-second, abbreviated (for network/disk throughput readouts).
pub fn format_rate(bytes_per_sec: u64) -> String {
    format!("{}/s", format_bytes(bytes_per_sec))
}

pub fn format_duration(seconds: u64) -> String {
    let days = seconds / 86400;
    let hours = (seconds % 86400) / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;

    if days > 0 {
        format!("{}d {}h {}m", days, hours, minutes)
    } else if hours > 0 {
        format!("{}h {}m {}s", hours, minutes, secs)
    } else if minutes > 0 {
        format!("{}m {}s", minutes, secs)
    } else {
        format!("{}s", secs)
    }
}
