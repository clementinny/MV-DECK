//! UI tests at the handheld's exact 1024 x 600 logical size, without a GPU.
use crate::model::{Action, Capture, LoadError, SourceKind, View};
use crate::theme;
use crate::ui::Shell;
use egui::{vec2, Key, Rect};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

const SCREEN: Rect = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1024.0, 600.0));

fn harness() -> Harness<'static, Shell> {
    let ctx = egui::Context::default();
    let shell = Shell::new(&ctx, None, false);
    let mut h = Harness::builder()
        .with_size(vec2(1024.0, 600.0))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, shell: &mut Shell| shell.frame(ui), shell);
    h.run_steps(3);
    h
}

fn on_screen(h: &Harness<'_, Shell>, label: &str) -> Rect {
    let r = h.get_by_label(label).rect();
    assert!(
        SCREEN.contains_rect(r),
        "{label} at {r:?} is outside 1024x600"
    );
    r
}

fn click_at(h: &mut Harness<'_, Shell>, pos: egui::Pos2) {
    h.hover_at(pos);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(1);
    }
    h.run_steps(1);
}

#[test]
fn dashboard_shows_demo_fault_and_route_to_replay() {
    let mut h = harness();
    assert_eq!(h.state().app.view, View::Dashboard);
    on_screen(&h, "MV-DECK ZERO");
    h.get_by_label_contains("DEMO");
    let cta = on_screen(&h, "Investigate in Replay  →");
    assert!(cta.height() >= 44.0);
    for label in [
        "Open CSV…",
        "Load demo",
        "Dashboard",
        "Replay",
        "Sources",
        "Full screen",
    ] {
        assert!(
            on_screen(&h, label).height() >= 44.0,
            "{label} below touch size"
        );
    }
    h.get_by_label("Investigate in Replay  →").click();
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Replay);
}

#[test]
fn replay_controls_fit_and_respond() {
    let mut h = harness();
    h.state_mut().app.apply(Action::Show(View::Replay));
    h.run_steps(2);
    for label in [
        "Replay from start",
        "Step back",
        "Play",
        "Step forward",
        "Next miss",
        "−",
        "+",
        "Dial ×1",
        "Replay chart",
        "Timeline",
    ] {
        let r = on_screen(&h, label);
        assert!(r.height() >= 44.0, "{label} is {r:?}");
    }
    assert_eq!(h.state().app.selected().ms, 1400);
    h.get_by_label("Replay from start").click();
    h.run_steps(2);
    assert_eq!(h.state().app.playback.cursor, 0);
    h.get_by_label("Next miss").click();
    h.run_steps(2);
    assert_eq!(h.state().app.selected().ms, 1400);
    // Click the right end of the chart to seek near the end.
    let chart = h.get_by_label("Replay chart").rect();
    click_at(&mut h, chart.right_center() - vec2(2.0, 0.0));
    assert_eq!(h.state().app.selected().ms, 3000);
    click_at(&mut h, chart.left_center() + vec2(2.0, 0.0));
    assert_eq!(h.state().app.selected().ms, 0);
    h.get_by_label_contains("Selected report at 0 ms, 3.300 V, received");
}

#[test]
fn keyboard_drives_replay_without_a_mouse() {
    let mut h = harness();
    h.key_press(Key::Num2);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Replay);
    h.key_press(Key::Home);
    h.run_steps(1);
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowRight);
    h.run_steps(1);
    assert_eq!(h.state().app.playback.cursor, 2);
    h.key_press(Key::CloseBracket);
    h.run_steps(1);
    assert_eq!(h.state().app.playback.cursor, 3);
    h.key_press(Key::N);
    h.run_steps(1);
    assert_eq!(h.state().app.selected().ms, 1400);
    h.key_press(Key::Space);
    h.run_steps(1);
    assert!(h.state().app.playback.playing);
    h.key_press(Key::Escape);
    h.run_steps(1);
    assert!(!h.state().app.playback.playing);
    h.key_press(Key::Escape);
    h.run_steps(1);
    assert_eq!(h.state().app.view, View::Dashboard);
}

#[test]
fn tab_reaches_controls_and_enter_presses_them() {
    let mut h = harness();
    h.state_mut().app.apply(Action::Show(View::Replay));
    h.run_steps(2);
    let mut reached = false;
    for _ in 0..20 {
        h.key_press(Key::Tab);
        h.run_steps(1);
        if h.get_by_label("Next miss").is_focused() {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab never focused Next miss");
    h.state_mut().app.apply(Action::SeekStart);
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(
        h.state().app.selected().ms,
        1400,
        "Enter pressed the focused button"
    );
    assert!(
        !h.state().app.playback.playing,
        "Enter must not also toggle playback"
    );
    // Escape releases focus; instrument keys work again.
    h.key_press(Key::Escape);
    h.run_steps(1);
    h.key_press(Key::ArrowRight);
    h.run_steps(1);
    assert_eq!(h.state().app.selected().ms, 1500);
}

#[test]
fn failed_load_shows_line_number_and_keeps_demo() {
    let mut h = harness();
    let g = h.state_mut().app.begin_load("bad.csv".into());
    let err = Capture::read(
        SourceKind::Imported("bad.csv".into()),
        &b"ms,mv,received\n0,3300,1\n0,3300,1\n"[..],
        |_| true,
    )
    .unwrap_err();
    h.state_mut()
        .app
        .finish_load(g, Err::<Capture, LoadError>(err));
    h.run_steps(2);
    h.get_by_label_contains("bad.csv: line 3: timestamps must increase");
    h.get_by_label_contains("DEMO");
    on_screen(&h, "Dismiss").height();
    h.get_by_label("Dismiss").click();
    h.run_steps(2);
    assert!(h.state().app.error.is_none());
}

#[test]
fn every_view_renders_at_target_size() {
    let mut h = harness();
    for v in View::ALL {
        h.state_mut().app.apply(Action::Show(v));
        h.run_steps(2);
    }
    h.state_mut().app.apply(Action::OpenBrowser);
    h.run_steps(2);
    on_screen(&h, "Cancel");
    on_screen(&h, "Up a folder");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().app.browser_open);
    h.key_press(Key::H);
    h.run_steps(2);
    on_screen(&h, "Close");
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().app.help_open);
}

#[test]
fn tab_cycle_reaches_every_replay_control() {
    let mut h = harness();
    h.state_mut().app.apply(Action::Show(View::Replay));
    h.run_steps(2);
    let wanted = [
        "Dashboard",
        "Replay",
        "Sources",
        "Keys",
        "Full screen",
        "Replay from start",
        "Step back",
        "Play",
        "Step forward",
        "Next miss",
        "Timeline",
        "−",
        "+",
        "Dial ×1",
    ];
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..40 {
        h.key_press(Key::Tab);
        h.run_steps(1);
        for label in wanted {
            if h.get_by_label(label).is_focused() {
                seen.insert(label);
            }
        }
    }
    let missing: Vec<_> = wanted.iter().filter(|l| !seen.contains(*l)).collect();
    assert!(missing.is_empty(), "not reachable by Tab: {missing:?}");
}
