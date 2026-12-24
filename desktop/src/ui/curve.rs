//! I–V curve: the current a part takes while the DC supply's voltage rises.
use super::widgets::{self, button, button_text, chip, eyebrow, paragraph, toggle, Tone};
use crate::curve::{CurveState, POINTS};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, CurveCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Shape as Line, Stroke, Ui, UiBuilder};
use mv_deck::curve::{Plan, Point, Shape, Trace};
use mv_deck::protocol::{capability, subsystem};
use mv_deck::sim::Load;

/// The TPS55289 holds its limit within ±2 mV, 40 mA at 50 mΩ, and the maker
/// says nothing about limits below 600 mA.
const ROUGH_UA: i32 = 100_000;

fn ohms(v: f64) -> String {
    if v >= 1_000.0 {
        format!("{:.2} kΩ", v / 1e3)
    } else if v >= 100.0 {
        format!("{v:.0} Ω")
    } else {
        format!("{v:.1} Ω")
    }
}

fn milliamps(ua: f64) -> String {
    if ua >= 100_000.0 {
        format!("{:.0} mA", ua / 1e3)
    } else {
        format!("{:.1} mA", ua / 1e3)
    }
}

/// What the curve looks like, in words.
pub fn describe(t: &Trace) -> String {
    match t.shape() {
        Shape::TooFew => tr("Too few points before the current limit. Start lower or allow more current.").into(),
        Shape::Open => tr("It takes hardly any current: nothing connected, the wrong way round, or a higher voltage is needed.").into(),
        Shape::Short => tr("The current limit was reached at the first voltage: a short circuit, or a part that needs more current.").into(),
        Shape::Resistor { ohm } => crate::tf!("Like a resistor of {}.", ohms(ohm)),
        Shape::Rising { from_ohm, to_ohm } => crate::tf!(
            "Its resistance rises from {} to {}, as in a lamp.",
            ohms(from_ohm),
            ohms(to_ohm)
        ),
        Shape::From { uv } => crate::tf!(
            "It starts to conduct near {} V, as a LED or a regulator does.",
            format!("{:.1}", uv / 1e6)
        ),
    }
}

/// A round upper end for an axis.
fn round_up(v: f64) -> f64 {
    let base = 10f64.powf(v.max(1e-9).log10().floor());
    let steps = [1.0, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0];
    steps
        .iter()
        .map(|s| s * base)
        .find(|s| *s >= v * 0.999)
        .unwrap_or(10.0 * base)
}

fn plot(ui: &Ui, r: Rect, plan: Plan, now: Option<&Trace>, kept: Option<&Trace>) {
    let p = ui.painter();
    let area = Rect::from_min_max(r.min + vec2(58.0, 6.0), r.max - vec2(14.0, 22.0));
    p.rect_filled(area, 0, BG);
    let all = || now.into_iter().chain(kept).flat_map(|t| &t.points);
    let most = all().map(|p| p.ua).fold(1_000.0, f64::max);
    let ends = kept.map_or((plan.from_uv, plan.to_uv), |k| {
        (
            k.plan.from_uv.min(plan.from_uv),
            k.plan.to_uv.max(plan.to_uv),
        )
    });
    let (v0, v1) = (f64::from(ends.0), f64::from(ends.1));
    let top = round_up(most * 1.05);
    let x = |uv: f64| area.left() + ((uv - v0) / (v1 - v0)).clamp(0.0, 1.0) as f32 * area.width();
    let y = |ua: f64| area.bottom() - (ua / top).clamp(0.0, 1.0) as f32 * area.height();
    let grid = Stroke::new(1.0, GRID);
    for k in 0..=4 {
        let part = f64::from(k) / 4.0;
        let at = y(top * part);
        p.hline(area.x_range(), at, grid);
        let label = milliamps(top * part);
        let at = pos2(area.left() - 6.0, at);
        p.text(at, Align2::RIGHT_CENTER, label, body(12.0), FAINT);
        let uv = v0 + (v1 - v0) * part;
        p.vline(x(uv), area.y_range(), grid);
        let align = [
            Align2::LEFT_TOP,
            Align2::CENTER_TOP,
            Align2::CENTER_TOP,
            Align2::CENTER_TOP,
            Align2::RIGHT_TOP,
        ][k as usize];
        let at = pos2(x(uv), area.bottom() + 4.0);
        let label = format!("{:.2} V", uv / 1e6);
        p.text(at, align, label, body(12.0), FAINT);
    }
    let draw = |points: &[Point], color: Color32, dots: bool| {
        let at: Vec<_> = points.iter().map(|p| pos2(x(p.uv), y(p.ua))).collect();
        if dots {
            for (a, q) in at.iter().zip(points) {
                let c = if q.limited { ORANGE } else { color };
                p.rect_filled(Rect::from_center_size(*a, vec2(5.0, 5.0)), 0, c);
            }
        }
        if at.len() > 1 {
            p.add(Line::line(at, Stroke::new(2.0, color)));
        }
    };
    if let Some(k) = kept {
        draw(&k.points, FAINT, false);
    }
    if let Some(t) = now {
        draw(&t.points, CYAN, true);
    }
}

pub fn show(ui: &mut Ui, area: Rect, link: &Live, st: &CurveState) -> Vec<Action> {
    let d = &link.devices;
    if !link.running() || !d.has(capability::DC_SUPPLY) {
        return widgets::missing(
            ui,
            area,
            tr("No DC supply connected"),
            tr("This sweeps the voltage of the DC supply and measures the current, so it needs a controller with one. The simulator has one, with a few imaginary parts to try."),
        );
    }
    if !d.state.contains_key(&subsystem::DC_SUPPLY) {
        let a = widgets::card(ui, area);
        let text = tr("Waiting for the controller to report its DC supply…");
        paragraph(ui, a.min, a.width(), text, 15.0, MUTED);
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut act = |c: Cmd| out.push(Action::Curve(c));
    let left = Rect::from_min_max(area.min, pos2(area.right() - 352.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);

    // The curve.
    let a = widgets::card(ui, left);
    eyebrow(ui, a.min, tr("CURRENT AGAINST VOLTAGE"), MUTED);
    let running = st.running.as_ref().map(|s| s.partial());
    let shown = running.or(st.trace.as_ref());
    let hardware = shown.map_or(link.source.is_hardware(), |t| t.hardware);
    let (tag, color) = if hardware {
        (tr("MEASURED"), MINT)
    } else {
        (tr("SIMULATED"), AMBER)
    };
    let at = pos2(a.right(), a.top() - 2.0);
    chip(ui, at, Align2::RIGHT_TOP, tag, color, false);
    let foot = a.bottom() - TOUCH - 74.0;
    let r = Rect::from_min_max(a.min + vec2(0.0, 28.0), pos2(a.right(), foot));
    let plan = shown.map_or(st.plan(), |t| t.plan);
    plot(ui, r, plan, shown, st.kept.as_ref());
    let y = foot + 10.0;
    let (text, color) = match (running, &st.message, shown) {
        (Some(t), _, _) => (
            crate::tf!("Measuring point {} of {}.", t.points.len() + 1, t.plan.points),
            MUTED,
        ),
        (_, Some(m), _) => (m.clone(), ORANGE),
        (_, _, Some(t)) => {
            let mut text = describe(t);
            if t.limited() && t.shape() != Shape::Short {
                text += " ";
                text += &crate::tf!(
                    "It ended at the limit of {}.",
                    milliamps(f64::from(t.plan.limit_ua))
                );
            }
            (text, TEXT)
        }
        _ => (
            tr("Connect the part to the DC output, plus to plus. Choose the voltages and the most current it may take, then measure.").to_owned(),
            MUTED,
        ),
    };
    paragraph(ui, pos2(a.left(), y), a.width(), &text, 15.0, color);
    widgets::announce(
        ui,
        Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), 40.0)),
        "curve-says",
        &text,
    );
    let third = vec2((a.width() - 16.0) / 3.0, TOUCH);
    let y = a.bottom() - TOUCH;
    let idle = running.is_none();
    for (k, (label, on, cmd)) in [
        (tr("Save CSV"), idle && st.trace.is_some(), Cmd::Save),
        (tr("Keep to compare"), idle && st.trace.is_some(), Cmd::Keep),
        (tr("Forget the kept one"), st.kept.is_some(), Cmd::Forget),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::from_min_size(pos2(a.left() + k as f32 * (third.x + 8.0), y), third);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = u.add_enabled_ui(on, |u| button(u, label, Tone::Normal, third));
        if b.inner.clicked() {
            act(cmd);
        }
    }

    // What to do.
    let a = widgets::card(ui, right);
    let mut y = a.top();
    eyebrow(ui, a.min, tr("SWEEP"), MUTED);
    y += 20.0;
    let key = vec2(84.0, TOUCH);
    let volts = |uv: i32| format!("{:.1} V", f64::from(uv) / 1e6);
    for (name, value, labels, cmds) in [
        (
            tr("From"),
            volts(st.from_uv),
            ["− 0.5 V", "+ 0.5 V"],
            [Cmd::From(-1), Cmd::From(1)],
        ),
        (
            tr("To"),
            volts(st.to_uv),
            ["− 0.5 V", "+ 0.5 V"],
            [Cmd::To(-1), Cmd::To(1)],
        ),
        (
            tr("At most"),
            milliamps(f64::from(st.plan().limit_ua)),
            [tr("Less"), tr("More")],
            [Cmd::Limit(-1), Cmd::Limit(1)],
        ),
    ] {
        let p = ui.painter();
        p.text(pos2(a.left(), y), Align2::LEFT_TOP, name, body(13.0), MUTED);
        let at = pos2(a.left(), y + 16.0);
        let r = p.text(at, Align2::LEFT_TOP, &value, display(24.0), TEXT);
        let spoken = format!("{name}: {value}");
        widgets::announce(ui, r, &format!("curve-{name}"), &spoken);
        for (k, (label, cmd)) in labels.into_iter().zip(cmds).enumerate() {
            let x = a.right() - (2 - k) as f32 * key.x - (1 - k) as f32 * 6.0;
            let r = Rect::from_min_size(pos2(x, y), key);
            let mut u = ui.new_child(UiBuilder::new().max_rect(r));
            let b = u.add_enabled_ui(idle, |u| button_text(u, label, 14.0, Tone::Normal, key));
            let n = if idle {
                widgets::presses(&u, &b.inner)
            } else {
                0
            };
            for _ in 0..n {
                act(cmd);
            }
        }
        y += TOUCH + 8.0;
    }
    let mut row = |ui: &mut Ui, y: &mut f32, title: &str, keys: &[(String, bool, Cmd)]| {
        eyebrow(ui, pos2(a.left(), *y), title, MUTED);
        *y += 18.0;
        let n = keys.len() as f32;
        let size = vec2((a.width() - 6.0 * (n - 1.0)) / n, TOUCH);
        for (k, (label, on, cmd)) in keys.iter().enumerate() {
            let x = a.left() + k as f32 * (size.x + 6.0);
            let r = Rect::from_min_size(pos2(x, *y), size);
            let mut u = ui.new_child(UiBuilder::new().max_rect(r));
            let b = u.add_enabled_ui(idle, |u| toggle(u, label, *on, size));
            if b.inner.clicked() {
                act(*cmd);
            }
        }
        *y += TOUCH + 10.0;
    };
    let points = POINTS.map(|n| (n.to_string(), st.points == n, Cmd::Points(n)));
    row(ui, &mut y, tr("POINTS"), &points);
    if !link.source.is_hardware() {
        let parts = [
            (tr("Resistor"), Load::Resistor),
            (tr("LED"), Load::Led),
            (tr("Lamp"), Load::Lamp),
        ]
        .map(|(n, l)| (n.to_owned(), st.load == l, Cmd::Load(l)));
        row(ui, &mut y, tr("IMAGINARY PART"), &parts);
    }
    let r = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH));
    let half = vec2((a.width() - 8.0) / 2.0, TOUCH);
    if !idle {
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if button(&mut u, tr("Stop, output off"), Tone::Primary, r.size()).clicked() {
            act(Cmd::Stop);
        }
        return out;
    }
    if let Some(why) = st.blocked(link) {
        paragraph(ui, r.min, a.width(), &why, 14.0, ORANGE);
        return out;
    }
    if st.armed() {
        for (k, (label, tone, cmd)) in [
            (tr("Confirm: measure"), Tone::Primary, Cmd::Start),
            (tr("Cancel"), Tone::Normal, Cmd::Stop),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::from_min_size(r.min + vec2(k as f32 * (half.x + 8.0), 0.0), half);
            let mut u = ui.new_child(UiBuilder::new().max_rect(r));
            if button(&mut u, label, tone, half).clicked() {
                act(cmd);
            }
        }
    } else {
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if button(&mut u, tr("Measure…"), Tone::Primary, r.size()).clicked() {
            act(Cmd::Arm);
        }
    }
    y += TOUCH + 8.0;
    paragraph(
        ui,
        pos2(a.left(), y),
        a.width(),
        tr("This switches the DC output on, and off again at the end."),
        13.0,
        MUTED,
    );
    if st.plan().limit_ua < ROUGH_UA {
        paragraph(
            ui,
            pos2(a.left(), y + 26.0),
            a.width(),
            tr("Below 100 mA the supply itself holds the limit only roughly. Put a resistor in series with a small part."),
            13.0,
            AMBER,
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_end_at_round_values() {
        for (v, end) in [
            (1_050.0, 1_500.0),
            (20_000.0, 20_000.0),
            (87_000.0, 100_000.0),
        ] {
            assert!((round_up(v) - end).abs() < 1.0, "{v}: {}", round_up(v));
        }
        assert_eq!(ohms(47.04), "47.0 Ω");
        assert_eq!(ohms(2_200.0), "2.20 kΩ");
        assert_eq!(milliamps(20_000.0), "20.0 mA");
    }
}
