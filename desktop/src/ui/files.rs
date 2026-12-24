//! The file manager: captures and memory sticks on the left, what the
//! selected entry is and what can be done with it on the right.
use super::widgets::{self, button, eyebrow, toggle, Tone};
use super::{file_icon, truncate, truncate_left};
use crate::browser::human_bytes;
use crate::files::{parts, Ask, Files, Kind};
use crate::i18n::t as tr;
use crate::model::{Action, FilesCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use std::path::PathBuf;
use std::sync::Arc;

const LIST_W: f32 = 590.0;
/// Memory sticks offered at once.
const STICKS: usize = 3;

fn put(ui: &mut Ui, r: Rect, label: &str, tone: Tone, on: bool) -> bool {
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    u.add_enabled_ui(on, |u| button(u, label, tone, r.size()).clicked())
        .inner
}

pub fn show(ui: &mut Ui, area: Rect, st: &mut Files, busy: &[PathBuf]) -> Vec<Action> {
    let mut out = Vec::new();
    let left = Rect::from_min_size(area.min, vec2(LIST_W, area.height()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    list(ui, left, st, &mut out);
    let a = widgets::card(ui, right);
    if st.selected.is_some() {
        selected(ui, a, st, busy, &mut out);
    } else {
        nothing(ui, a, st, &mut out);
    }
    out.into_iter().map(Action::Files).collect()
}

fn list(ui: &mut Ui, a: Rect, st: &Files, out: &mut Vec<Cmd>) {
    let mut x = a.left();
    for (k, p) in st.places.iter().enumerate().take(1 + STICKS) {
        let (label, w) = match k {
            0 => (tr("Captures").to_owned(), 108.0),
            _ => (crate::tf!("Stick {}", truncate(&p.name, 9)), 112.0),
        };
        let r = Rect::from_min_size(pos2(x, a.top()), vec2(w, TOUCH));
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if toggle(&mut u, &label, st.at == k, r.size()).clicked() {
            out.push(Cmd::Place(k as u8));
        }
        x += w + 4.0;
    }
    let up = Rect::from_min_size(pos2(a.right() - 126.0, a.top()), vec2(126.0, TOUCH));
    if put(ui, up, tr("Up a folder"), Tone::Normal, st.can_go_up()) {
        out.push(Cmd::Up);
    }
    let y = a.top() + TOUCH + 8.0;
    let path = truncate_left(&st.dir.display().to_string(), 76);
    let p = ui.painter();
    p.text(pos2(a.left(), y), Align2::LEFT_TOP, path, body(13.0), MUTED);
    let foot = 26.0;
    let rows = Rect::from_min_max(pos2(a.left(), y + 22.0), pos2(a.right(), a.bottom() - foot));
    p.rect_filled(rows, 0, CARD);
    let space = st.place().and_then(|p| p.space);
    let space = match space {
        Some((free, total)) => {
            crate::tf!("{} free of {}", human_bytes(free), human_bytes(total))
        }
        None => tr("Free space not known").to_owned(),
    };
    let r = p.text(
        a.left_bottom(),
        Align2::LEFT_BOTTOM,
        &space,
        body(13.0),
        MUTED,
    );
    let count = if st.more > 0 {
        crate::tf!(
            "The newest {} are shown; {} more are not",
            st.items.len(),
            st.more
        )
    } else {
        crate::tf!("Entries: {}", st.items.len())
    };
    p.text(
        a.right_bottom(),
        Align2::RIGHT_BOTTOM,
        count,
        body(13.0),
        MUTED,
    );
    widgets::announce(ui, r, "free-space", &space);
    if let Some(e) = &st.error {
        widgets::paragraph(
            ui,
            rows.min + vec2(16.0, 16.0),
            rows.width() - 32.0,
            e,
            14.0,
            ORANGE,
        );
        return;
    }
    if st.items.is_empty() {
        let text = if st.in_captures() && !st.can_go_up() {
            tr("Nothing has been saved yet. Sessions, exports and saved events appear here.")
        } else {
            tr("This folder is empty.")
        };
        widgets::paragraph(
            ui,
            rows.min + vec2(16.0, 16.0),
            rows.width() - 32.0,
            text,
            14.0,
            MUTED,
        );
        return;
    }
    let mut u = ui.new_child(UiBuilder::new().max_rect(rows));
    u.spacing_mut().item_spacing.y = 0.0;
    let id = egui::Id::unique("files-marked");
    let marked = st
        .items
        .iter()
        .position(|i| Some(&i.path) == st.selected.as_ref());
    let before: Option<Option<usize>> = u.data(|d| d.get_temp(id));
    let scroll = egui::ScrollArea::vertical()
        .auto_shrink(false)
        .id_salt(&st.dir);
    scroll.show_rows(&mut u, TOUCH, st.items.len(), |ui, seen| {
        if let Some(k) = marked.filter(|_| before != Some(marked)) {
            // The dial can mark a row that is not on screen.
            let y = ui.min_rect().top() + (k as f32 - seen.start as f32) * TOUCH;
            let r = Rect::from_min_size(pos2(rows.left(), y), vec2(rows.width(), TOUCH));
            ui.scroll_to_rect(r, None);
        }
        for k in seen {
            let i = &st.items[k];
            let on = marked == Some(k);
            let size = vec2(ui.available_width(), TOUCH);
            let (r, resp) = ui.allocate_exact_size(size, Sense::click());
            let label = if i.dir {
                crate::tf!("Folder: {}", i.name)
            } else {
                crate::tf!("File: {}", i.name)
            };
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, on, label.clone())
            });
            if on || resp.hovered() {
                ui.painter()
                    .rect_filled(r, 0, if on { BORDER } else { PANEL });
            }
            if resp.has_focus() {
                let s = Stroke::new(2.0, TEXT);
                ui.painter()
                    .rect_stroke(r.shrink(1.0), 0, s, StrokeKind::Inside);
            }
            file_icon(ui, pos2(r.left() + 24.0, r.center().y), i.dir);
            let p = ui.painter();
            let date = i.modified.map(|s| crate::bench::utc(s)[..16].to_owned());
            let date = date.unwrap_or_default();
            p.text(
                r.right_center() - vec2(14.0, 0.0),
                Align2::RIGHT_CENTER,
                date,
                body(12.5),
                MUTED,
            );
            if !i.dir {
                let at = r.right_center() - vec2(136.0, 0.0);
                p.text(
                    at,
                    Align2::RIGHT_CENTER,
                    human_bytes(i.bytes),
                    body(12.5),
                    MUTED,
                );
            }
            let name = Rect::from_min_max(
                pos2(r.left() + 46.0, r.top()),
                pos2(r.right() - 212.0, r.bottom()),
            );
            let font = if on { strong(14.5) } else { body(14.5) };
            // The end of a name is what tells two captures apart.
            let mut text = i.name.clone();
            let mut n = text.chars().count();
            while p.layout_no_wrap(text.clone(), font.clone(), TEXT).size().x > name.width()
                && n > 4
            {
                n -= 1;
                text = truncate_left(&i.name, n);
            }
            p.text(name.left_center(), Align2::LEFT_CENTER, text, font, TEXT);
            if resp.clicked() {
                out.push(Cmd::Touch(k as u16));
            }
        }
    });
    u.data_mut(|d| d.insert_temp(id, Some(marked)));
}

fn nothing(ui: &mut Ui, a: Rect, st: &Files, out: &mut Vec<Cmd>) {
    eyebrow(ui, a.min, tr("NOTHING SELECTED"), MUTED);
    let text = tr("Touch a file or a folder to see what it is and what can be done with it. Touch a selected folder again to open it.");
    widgets::paragraph(ui, a.min + vec2(0.0, 26.0), a.width(), text, 14.0, TEXT);
    copying(ui, a, st, out);
}

fn selected(ui: &mut Ui, a: Rect, st: &mut Files, busy: &[PathBuf], out: &mut Vec<Cmd>) {
    let Some(i) = st.item().cloned() else { return };
    let Some(d) = st.detail.clone() else { return };
    let hardware = i.name.starts_with("hardware-");
    let kind = match &d.kind {
        Kind::Folder => tr("FOLDER"),
        Kind::Session(_) if hardware => tr("RECORDED SESSION · HARDWARE"),
        Kind::Session(_) => tr("RECORDED SESSION · SIMULATED"),
        Kind::SessionPart => tr("PART OF A SESSION"),
        Kind::Capture => tr("CAPTURE FOR REPLAY"),
        Kind::Table => tr("CSV TABLE"),
        Kind::Picture => tr("PICTURE"),
        Kind::Other => tr("FILE"),
    };
    eyebrow(ui, a.min, kind, MUTED);
    let mut y = a.top() + 20.0;
    y += widgets::paragraph_strong(ui, pos2(a.left(), y), a.width(), &i.name, 15.0, TEXT) + 4.0;
    let size = match (i.dir, st.measured) {
        (false, _) => human_bytes(i.bytes),
        (true, Some((files, bytes))) => crate::tf!("Files: {} · {}", files, human_bytes(bytes)),
        (true, None) => tr("counting…").to_owned(),
    };
    let r = ui.painter().text(
        pos2(a.left(), y),
        Align2::LEFT_TOP,
        &size,
        body(13.0),
        MUTED,
    );
    widgets::announce(ui, r, "file-size", &size);
    y += 24.0;

    // Actions stand at the bottom, always in the same place.
    let w = (a.width() - 6.0) / 2.0;
    let at = |col: f32, row: f32| {
        let y = a.bottom() - TOUCH - row * (TOUCH + 6.0);
        Rect::from_min_size(pos2(a.left() + col * (w + 6.0), y), vec2(w, TOUCH))
    };
    let mut top = copying(ui, a, st, out);
    let kept = st.kept(busy);
    let idle = st.job.is_none();
    if let Ask::Delete = st.ask {
        let text = crate::tf!("Delete this for good? {}. There is no way back.", size);
        let r = Rect::from_min_max(pos2(a.left(), at(0.0, 2.0).top()), at(1.0, 2.0).max);
        widgets::paragraph(ui, r.min, a.width(), &text, 14.0, ORANGE);
        if put(ui, at(0.0, 1.0), tr("Delete for good"), Tone::Primary, idle) {
            out.push(Cmd::ConfirmDelete);
        }
        if put(ui, at(1.0, 1.0), tr("Cancel"), Tone::Normal, true) {
            out.push(Cmd::Cancel);
        }
        top = r.top();
    } else if let Ask::Rename(text) = &mut st.ask {
        let (prefix, _, suffix) = parts(&i.name, i.dir);
        let r = at(0.0, 2.0);
        let p = ui.painter().clone();
        let left = p.text(
            r.left_center(),
            Align2::LEFT_CENTER,
            prefix,
            body(14.0),
            MUTED,
        );
        let end = p.text(
            pos2(a.right(), r.center().y),
            Align2::RIGHT_CENTER,
            suffix,
            body(14.0),
            MUTED,
        );
        let field = Rect::from_min_max(
            pos2(left.right() + 4.0, r.top()),
            pos2(end.left() - 4.0, r.bottom()),
        );
        let edit = egui::TextEdit::singleline(text)
            .font(body(14.5))
            .align(Align2::LEFT_CENTER);
        let e = ui.put(field, edit);
        widgets::name(&e, tr("New name"));
        let first = egui::Id::unique("files-renaming");
        if ui.data(|d| d.get_temp::<PathBuf>(first)) != Some(i.path.clone()) {
            ui.data_mut(|d| d.insert_temp(first, i.path.clone()));
            e.request_focus();
        }
        let enter = e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if put(ui, at(0.0, 1.0), tr("Save name"), Tone::Primary, true) || enter {
            out.push(Cmd::SaveName);
        }
        if put(ui, at(1.0, 1.0), tr("Cancel"), Tone::Normal, true) {
            out.push(Cmd::Cancel);
        }
        top = r.top();
    } else {
        ui.data_mut(|d| d.remove::<PathBuf>(egui::Id::unique("files-renaming")));
        let (first, second) = match &d.kind {
            Kind::Folder => (Some((tr("Open"), Cmd::Open)), None),
            Kind::Session(_) => (
                Some((tr("Play again"), Cmd::Play)),
                Some((tr("Open in Replay"), Cmd::Replay)),
            ),
            Kind::Capture => (Some((tr("Open in Replay"), Cmd::Replay)), None),
            _ => (None, None),
        };
        if idle {
            for (col, c) in [(0.0, first), (1.0, second)] {
                if let Some((label, c)) = c {
                    if put(ui, at(col, 2.0), label, Tone::Primary, true) {
                        out.push(c);
                    }
                    top = at(0.0, 2.0).top();
                }
            }
        }
        if let Some(why) = kept.filter(|_| idle) {
            let r = at(0.0, 1.0);
            widgets::paragraph(ui, r.min + vec2(0.0, 4.0), a.width(), why, 13.0, MUTED);
            top = top.min(r.top());
        } else if idle {
            if put(ui, at(0.0, 1.0), tr("Rename"), Tone::Normal, true) {
                out.push(Cmd::Rename);
            }
            if put(ui, at(1.0, 1.0), tr("Delete…"), Tone::Normal, true) {
                out.push(Cmd::Delete);
            }
            top = top.min(at(0.0, 1.0).top());
        }
    }

    // The first lines of the file, in what is left.
    let room = Rect::from_min_max(pos2(a.left(), y), pos2(a.right(), top - 10.0));
    if let Some(image) = &d.picture {
        let id = egui::Id::unique("files-picture");
        let known: Option<(PathBuf, egui::TextureHandle)> = ui.data(|d| d.get_temp(id));
        let texture = match known {
            Some((p, t)) if p == i.path => t,
            _ => {
                let how = egui::TextureOptions::LINEAR;
                let t = ui.ctx().load_texture("photo", Arc::clone(image), how);
                ui.data_mut(|d| d.insert_temp(id, (i.path.clone(), t.clone())));
                t
            }
        };
        let size = texture.resolution_vec2();
        let scale = (room.width() / size.x).min(room.height() / size.y).max(0.0);
        let r = Align2::CENTER_CENTER.align_size_within_rect(size * scale, room);
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter()
            .image(texture.id(), r, whole, egui::Color32::WHITE);
        widgets::announce(ui, r, "file-picture", tr("Picture"));
    }
    let p = ui.painter().with_clip_rect(room);
    for (k, l) in d.preview.iter().enumerate() {
        let y = room.top() + k as f32 * 17.0;
        if y + 17.0 > room.bottom() {
            break;
        }
        p.text(pos2(room.left(), y), Align2::LEFT_TOP, l, body(12.0), FAINT);
    }
}

/// The row with where to copy, or the job that runs. Returns its top.
fn copying(ui: &mut Ui, a: Rect, st: &Files, out: &mut Vec<Cmd>) -> f32 {
    let row = Rect::from_min_max(pos2(a.left(), a.bottom() - TOUCH), a.max);
    if let Some(j) = &st.job {
        let text = if j.copying {
            crate::tf!(
                "Copying {}: {} %",
                truncate(&j.name, 24),
                (j.part() * 100.0) as u32
            )
        } else {
            crate::tf!("Deleting {}", truncate(&j.name, 28))
        };
        let at = row.left_center() - vec2(0.0, 6.0);
        let r = ui
            .painter()
            .text(at, Align2::LEFT_CENTER, &text, body(13.0), TEXT);
        widgets::announce(ui, r, "file-job", &text);
        if j.copying {
            let bar = Rect::from_min_size(
                row.left_bottom() - vec2(0.0, 8.0),
                vec2(a.width() - 112.0, 4.0),
            );
            ui.painter().rect_filled(bar, 0, BORDER);
            let full = Rect::from_min_size(bar.min, vec2(bar.width() * j.part(), bar.height()));
            ui.painter().rect_filled(full, 0, MINT);
            let r = Rect::from_min_max(pos2(a.right() - 100.0, row.top()), row.max);
            if put(ui, r, tr("Stop copying"), Tone::Normal, true) {
                out.push(Cmd::Stop);
            }
        }
        return row.top();
    }
    let targets: Vec<usize> = (0..st.places.len().min(1 + STICKS))
        .filter(|k| *k != st.at && st.places[*k].writable)
        .collect();
    if targets.is_empty() {
        let text = tr("Plug in a memory stick to copy to it.");
        widgets::paragraph(ui, row.min + vec2(0.0, 14.0), a.width(), text, 13.0, FAINT);
        return row.top();
    }
    if st.copy_source().is_none() {
        return row.top();
    }
    let n = targets.len() as f32;
    let w = (a.width() - 6.0 * (n - 1.0)) / n;
    for (col, k) in targets.into_iter().enumerate() {
        let r = Rect::from_min_size(row.min + vec2(col as f32 * (w + 6.0), 0.0), vec2(w, TOUCH));
        let label = if k == 0 {
            tr("Copy to captures").to_owned()
        } else {
            crate::tf!("Copy to {}", truncate(&st.places[k].name, 40 / n as usize))
        };
        if put(ui, r, &label, Tone::Normal, true) {
            out.push(Cmd::CopyTo(k as u8));
        }
    }
    if st.selected.is_none() {
        let text = tr("Copy this whole folder:");
        let at = row.min - vec2(0.0, 8.0);
        ui.painter()
            .text(at, Align2::LEFT_BOTTOM, text, body(13.0), MUTED);
    }
    row.top()
}
