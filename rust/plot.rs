//! Write SVG directly to a stream. Only parsed numbers and fixed labels
//! enter the markup, so a report carries no file names or other private
//! text.
use crate::Window;
use std::io::{self, Write};

/// The published chart. `demo` selects the SYNTHETIC DATA label.
pub fn render(out: impl Write, w: &Window, demo: bool) -> io::Result<()> {
    render_labeled(out, w, if demo { Label::Synthetic } else { Label::Csv })
}

/// What the corner label says about the data's origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    Synthetic,
    Csv,
    Recorded,
}

impl Label {
    fn text(self) -> &'static str {
        match self {
            Self::Synthetic => "SYNTHETIC DATA",
            Self::Csv => "CSV INPUT",
            Self::Recorded => "RECORDED",
        }
    }
}

pub fn render_labeled(mut out: impl Write, w: &Window, label: Label) -> io::Result<()> {
    // Window::read guarantees two strictly ordered timestamps.
    let first = w.iter().next().unwrap().ms;
    let last = w.iter().last().unwrap().ms;
    let min = w.iter().map(|s| s.mv).min().unwrap();
    let max = w.iter().map(|s| s.mv).max().unwrap();
    let span = f64::from((max - min).max(100));
    let center = (f64::from(min) + f64::from(max)) / 2.0;
    let x = |ms| 142.0 + 998.0 * f64::from(ms - first) / f64::from(last - first);
    let y = |mv| 236.0 - 148.0 * (f64::from(mv) - center) / span;
    let kind = label.text();
    let count = w.iter().count();
    let missed = w.missed();
    let low = f64::from(min) / 1000.0;
    writeln!(
        out,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="498" viewBox="0 0 1200 498" role="img">
<title>MV-DECK ZERO replay. {kind}. {missed} missed messages. Minimum voltage {low:.3} V.</title>
<rect width="1200" height="498" rx="20" fill="#0b2228"/>
<g font-family="DejaVu Sans, sans-serif" fill="#f3f5e9">
<path stroke="#60e1c2" stroke-width="4" fill="none" d="M40 53h10l5 -15 8 30 7 -22 5 7h10"/>
<text x="104" y="61" font-size="26" font-weight="bold">Signal replay</text>
<text x="1155" y="59" font-size="18" text-anchor="end" fill="#ffb57d" letter-spacing="2">{kind}</text>
<path d="M42 89H1158" stroke="#38545a"/>
<text x="42" y="129" font-size="19" fill="#61e2c2">Supply voltage</text>
<text x="1156" y="129" font-size="20" text-anchor="end">Minimum   {low:.3} V</text>
<text x="42" y="368" font-size="19" fill="#c6d6d6">Expected messages</text>
<text x="1156" y="368" font-size="20" text-anchor="end" fill="#ffb57d">{missed} missed</text>"##
    )?;
    for tick in 0..=4 {
        let v = center + span * (0.5 - f64::from(tick) * 0.25);
        let row = 162 + tick * 37;
        writeln!(
            out,
            r##"<path d="M142 {row}H1140" stroke="#244149"/>
<text x="116" y="{}" fill="#b3c9cb" font-size="16" text-anchor="end">{:.3} V</text>"##,
            row + 6,
            v / 1000.0
        )?;
    }
    let spacing = w
        .iter()
        .zip(w.iter().skip(1))
        .map(|(a, b)| x(b.ms) - x(a.ms))
        .fold(38.0, f64::min);
    let width = (spacing * 0.68).max(0.7);
    for s in w.iter() {
        let pos = x(s.ms);
        let color = if s.received { "#61e2c2" } else { "#ff8850" };
        if !s.received {
            writeln!(
                out,
                r##"<rect x="{:.2}" y="148" width="{spacing:.2}" height="179" fill="#ff884d" opacity=".14"/>"##,
                pos - spacing / 2.0
            )?;
        }
        let status = if s.received { "received" } else { "missed" };
        writeln!(
            out,
            r##"<rect x="{:.2}" y="390" width="{width:.2}" height="25" rx="2" fill="{color}"><title>{} ms · {} mV · {status}</title></rect>"##,
            pos - width / 2.0,
            s.ms,
            s.mv
        )?;
    }
    write!(
        out,
        r##"<polyline fill="none" stroke="#61e2c2" stroke-linejoin="round" stroke-width="4" points=""##
    )?;
    for s in w.iter() {
        write!(out, "{:.2},{:.2} ", x(s.ms), y(s.mv))?;
    }
    writeln!(out, r#""/>"#)?;
    for s in w.iter() {
        let color = if s.received { "#61e2c2" } else { "#ff8850" };
        writeln!(
            out,
            r##"<circle cx="{:.2}" cy="{:.2}" r="4" fill="{color}"><title>{} ms · {} mV</title></circle>"##,
            x(s.ms),
            y(s.mv),
            s.ms,
            s.mv
        )?;
    }
    writeln!(
        out,
        r##"<g fill="#b3c9cb" font-size="17">
<text x="43" y="462">{first} ms</text>
<text x="600" y="462" text-anchor="middle">{count} of {} samples shown</text>
<text x="1157" y="462" text-anchor="end">{last} ms</text>
</g></g></svg>"##,
        w.seen()
    )
}
