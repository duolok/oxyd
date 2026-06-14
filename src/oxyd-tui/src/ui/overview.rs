use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, Paragraph},
    Frame,
};

use std::collections::VecDeque;

use oxyd_domain::models::SystemMetrics;
use crate::app::AppState;
use crate::history::MetricsHistory;
use super::widgets::{
    braille_chart, core_meter, dual_braille_chart, format_bytes, format_duration, format_rate,
    gradient_bar, gradient_color, level_color,
};

const PANEL_BORDER: Color = Color::Rgb(70, 70, 85);
const LABEL: Color = Color::Rgb(130, 200, 230);
const DIM: Color = Color::Rgb(120, 120, 140);

pub fn render(f: &mut Frame, area: Rect, metrics: &SystemMetrics, app: &AppState) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),  // system info bar
            Constraint::Length(13), // cpu
            Constraint::Length(11), // memory + network
            Constraint::Min(7),     // disk + processes
        ])
        .split(area);

    render_system_bar(f, rows[0], metrics);
    render_cpu(f, rows[1], metrics, app.metrics_history.as_ref());

    let mid = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(rows[2]);
    render_memory(f, mid[0], metrics, app.metrics_history.as_ref());
    render_network(f, mid[1], metrics, app.metrics_history.as_ref());

    let bottom = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
        .split(rows[3]);
    render_disks(f, bottom[0], metrics);
    render_processes(f, bottom[1], metrics);
}

fn panel(title: &str, accent: Color) -> Block<'_> {
    Block::default()
        .borders(Borders::ALL)
        .title(Span::styled(
            format!(" {} ", title),
            Style::default().fg(accent).add_modifier(Modifier::BOLD),
        ))
        .border_style(Style::default().fg(PANEL_BORDER))
}

fn pct_points(
    history: Option<&MetricsHistory>,
    pick: impl Fn(&MetricsHistory) -> &VecDeque<f32>,
) -> Vec<(f64, f64)> {
    match history {
        Some(h) => pick(h)
            .iter()
            .enumerate()
            .map(|(i, &v)| (i as f64, v as f64))
            .collect(),
        None => Vec::new(),
    }
}

/// Per-tick deltas of a cumulative counter -> approximate throughput series.
fn rate_points(
    history: Option<&MetricsHistory>,
    pick: impl Fn(&MetricsHistory) -> &VecDeque<u64>,
) -> Vec<(f64, f64)> {
    let Some(h) = history else {
        return Vec::new();
    };
    let d = pick(h);
    d.iter()
        .zip(d.iter().skip(1))
        .enumerate()
        .map(|(i, (a, b))| (i as f64, b.saturating_sub(*a) as f64))
        .collect()
}

fn render_system_bar(f: &mut Frame, area: Rect, metrics: &SystemMetrics) {
    let info = &metrics.system_info;
    let sep = || Span::styled("  │  ", Style::default().fg(PANEL_BORDER));

    let line = Line::from(vec![
        Span::styled(
            &info.hostname,
            Style::default()
                .fg(Color::Rgb(120, 220, 160))
                .add_modifier(Modifier::BOLD),
        ),
        sep(),
        Span::styled("OS ", Style::default().fg(LABEL)),
        Span::raw(&info.os_version),
        sep(),
        Span::styled("Arch ", Style::default().fg(LABEL)),
        Span::raw(&info.architecture),
        sep(),
        Span::styled("Up ", Style::default().fg(LABEL)),
        Span::raw(format_duration(info.uptime_seconds)),
    ]);

    let p = Paragraph::new(line).block(panel("System", Color::Rgb(120, 220, 160)));
    f.render_widget(p, area);
}

fn render_cpu(f: &mut Frame, area: Rect, metrics: &SystemMetrics, history: Option<&MetricsHistory>) {
    let cpu = &metrics.cpu;

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
        .split(area);

    // Left: heat-colored history graph.
    let points = pct_points(history, |h| &h.cpu_usage);
    let line_color = gradient_color(cpu.overall_usage_percent / 100.0);
    let title = format!("CPU  {:.1}%", cpu.overall_usage_percent);
    let chart = braille_chart(&points, &title, 100.0, line_color);
    f.render_widget(chart, cols[0]);

    // Right: summary header + per-core meter grid.
    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(4), Constraint::Min(0)])
        .split(cols[1]);

    let header_block = panel("Load", Color::Rgb(120, 180, 240));
    let inner = header_block.inner(right[0]);
    f.render_widget(header_block, right[0]);

    let avg_freq = if cpu.cores.is_empty() {
        0.0
    } else {
        cpu.cores.iter().map(|c| c.frequency_mhz).sum::<f64>() / cpu.cores.len() as f64
    };
    let header = Paragraph::new(vec![
        Line::from(gradient_bar(
            cpu.overall_usage_percent,
            inner.width.saturating_sub(2) as usize,
        )),
        Line::from(vec![
            Span::styled("avg ", Style::default().fg(LABEL)),
            Span::raw(format!("{:.0} MHz", avg_freq)),
            Span::styled("   load ", Style::default().fg(LABEL)),
            Span::raw(format!(
                "{:.2} {:.2} {:.2}",
                cpu.load_average.one_minute,
                cpu.load_average.five_minutes,
                cpu.load_average.fifteen_minutes
            )),
        ]),
    ]);
    f.render_widget(header, inner);

    render_core_grid(f, right[1], &cpu.cores);
}

fn render_core_grid(f: &mut Frame, area: Rect, cores: &[oxyd_domain::models::CpuCore]) {
    let block = panel("Cores", Color::Rgb(120, 180, 240));
    let inner = block.inner(area);
    f.render_widget(block, area);

    if cores.is_empty() || inner.width < 8 || inner.height == 0 {
        return;
    }

    // Choose a column count that keeps each meter readable, then reflow.
    let col_count = ((inner.width / 22).max(1)).min(4) as usize;
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(vec![Constraint::Ratio(1, col_count as u32); col_count])
        .split(inner);

    let rows_per_col = inner.height as usize;
    for (ci, col_area) in columns.iter().enumerate() {
        // -12 (not -11) leaves a one-cell gap between adjacent columns.
        let bar_width = (col_area.width as usize).saturating_sub(12).clamp(4, 24);
        let lines: Vec<Line> = cores
            .iter()
            .enumerate()
            .filter(|(idx, _)| idx % col_count == ci)
            .take(rows_per_col)
            .map(|(idx, core)| Line::from(core_meter(idx, core.usage_percent, bar_width)))
            .collect();
        f.render_widget(Paragraph::new(lines), *col_area);
    }
}

fn render_memory(
    f: &mut Frame,
    area: Rect,
    metrics: &SystemMetrics,
    history: Option<&MetricsHistory>,
) {
    let mem = &metrics.memory;

    let block = panel("Memory", Color::Rgb(150, 130, 240));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // ram gauge
            Constraint::Length(1), // swap gauge
            Constraint::Length(1), // figures
            Constraint::Min(0),    // graph
        ])
        .split(inner);

    let ram_gauge = Gauge::default()
        .gauge_style(
            Style::default()
                .fg(level_color(mem.usage_percent))
                .bg(Color::Rgb(40, 40, 50)),
        )
        .ratio((mem.usage_percent as f64 / 100.0).clamp(0.0, 1.0))
        .label(format!(
            "RAM {} / {}  {:.0}%",
            format_bytes(mem.used_bytes),
            format_bytes(mem.total_bytes),
            mem.usage_percent
        ));
    f.render_widget(ram_gauge, parts[0]);

    let swap_gauge = Gauge::default()
        .gauge_style(
            Style::default()
                .fg(level_color(mem.swap_usage_percent))
                .bg(Color::Rgb(40, 40, 50)),
        )
        .ratio((mem.swap_usage_percent as f64 / 100.0).clamp(0.0, 1.0))
        .label(format!(
            "SWP {} / {}  {:.0}%",
            format_bytes(mem.swap_used_bytes),
            format_bytes(mem.swap_total_bytes),
            mem.swap_usage_percent
        ));
    f.render_widget(swap_gauge, parts[1]);

    let figures = Line::from(vec![
        Span::styled("avail ", Style::default().fg(LABEL)),
        Span::raw(format_bytes(mem.available_bytes)),
        Span::styled("   free ", Style::default().fg(LABEL)),
        Span::raw(format_bytes(mem.free_bytes)),
    ]);
    f.render_widget(Paragraph::new(figures), parts[2]);

    if parts[3].height > 0 {
        let points = pct_points(history, |h| &h.memory_usage);
        let chart = braille_chart(&points, "Usage %", 100.0, Color::Rgb(150, 130, 240));
        f.render_widget(chart, parts[3]);
    }
}

fn render_network(
    f: &mut Frame,
    area: Rect,
    _metrics: &SystemMetrics,
    history: Option<&MetricsHistory>,
) {
    let rx = rate_points(history, |h| &h.network_rx);
    let tx = rate_points(history, |h| &h.network_tx);

    let cur_rx = rx.last().map(|p| p.1 as u64).unwrap_or(0);
    let cur_tx = tx.last().map(|p| p.1 as u64).unwrap_or(0);
    let y_max = rx.iter().chain(tx.iter()).map(|p| p.1).fold(1.0_f64, f64::max);

    let rx_color = Color::Rgb(80, 220, 160);
    let tx_color = Color::Rgb(240, 150, 90);

    let title = format!(
        "Network   ↓ {}   ↑ {}",
        format_rate(cur_rx),
        format_rate(cur_tx)
    );

    let chart = dual_braille_chart(&rx, rx_color, &tx, tx_color, &title, y_max);
    f.render_widget(chart, area);
}

fn render_disks(f: &mut Frame, area: Rect, metrics: &SystemMetrics) {
    let block = panel("Disks", Color::Rgb(240, 200, 120));
    let inner = block.inner(area);
    f.render_widget(block, area);

    if metrics.disks.is_empty() || inner.height == 0 {
        let p = Paragraph::new(Span::styled(
            "no disks reported",
            Style::default().fg(DIM),
        ));
        f.render_widget(p, inner);
        return;
    }

    let bar_width = (inner.width as usize).saturating_sub(34).clamp(6, 30);
    let lines: Vec<Line> = metrics
        .disks
        .iter()
        .take(inner.height as usize)
        .map(|d| {
            let info = &d.info;
            let mut spans = vec![Span::styled(
                format!("{:<14} ", truncate(&info.mount_point, 14)),
                Style::default().fg(Color::White),
            )];
            spans.extend(gradient_bar(info.usage_percent, bar_width));
            spans.push(Span::styled(
                format!(
                    " {:>3.0}%  {}/{}",
                    info.usage_percent,
                    format_bytes(info.used_bytes),
                    format_bytes(info.total_bytes)
                ),
                Style::default().fg(gradient_color(info.usage_percent / 100.0)),
            ));
            Line::from(spans)
        })
        .collect();

    f.render_widget(Paragraph::new(lines), inner);
}

fn render_processes(f: &mut Frame, area: Rect, metrics: &SystemMetrics) {
    let procs = &metrics.processes;
    let block = panel("Processes", Color::Rgb(230, 120, 180));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let total = procs.total_count.max(1) as f32;
    let bar_w = (inner.width as usize).saturating_sub(22).clamp(6, 28);

    let row = |label: &str, count: usize, color: Color| -> Line<'static> {
        let frac = count as f32 / total;
        let filled = (frac * bar_w as f32).round() as usize;
        let filled = filled.min(bar_w);
        let mut spans = vec![Span::styled(
            format!("{:<9}", label),
            Style::default().fg(color),
        )];
        spans.push(Span::styled("█".repeat(filled), Style::default().fg(color)));
        spans.push(Span::styled(
            "░".repeat(bar_w.saturating_sub(filled)),
            Style::default().fg(Color::Rgb(60, 60, 70)),
        ));
        spans.push(Span::styled(
            format!(" {:>5}", count),
            Style::default().fg(Color::White),
        ));
        Line::from(spans)
    };

    let lines = vec![
        Line::from(vec![
            Span::styled("Total ", Style::default().fg(LABEL)),
            Span::styled(
                format!("{}", procs.total_count),
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        row("Running", procs.running_count, Color::Rgb(80, 220, 120)),
        row("Sleeping", procs.sleeping_count, Color::Rgb(240, 200, 90)),
        row("Stopped", procs.stopped_count, Color::Rgb(200, 120, 240)),
        row("Zombie", procs.zombie_count, Color::Rgb(230, 90, 90)),
    ];

    f.render_widget(Paragraph::new(lines), inner);
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let kept: String = s.chars().rev().take(max.saturating_sub(1)).collect();
        let kept: String = kept.chars().rev().collect();
        format!("…{}", kept)
    }
}
