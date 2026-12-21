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
        "Compare",
        "Live",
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

#[test]
fn live_view_streams_counts_faults_and_exports_to_replay() {
    let data = std::env::temp_dir().join(format!("mv-deck-live-{}", std::process::id()));
    std::env::set_var("XDG_DATA_HOME", &data);
    let mut h = harness();
    h.key_press(Key::Num4);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Live);
    for label in [
        "Start",
        "Reboot device",
        "Corrupt 5",
        "Drop 20",
        "Unplug",
        "Save and replay",
    ] {
        assert!(on_screen(&h, label).height() >= 44.0, "{label}");
    }
    h.get_by_label_contains("SIMULATED STREAM · STOPPED");
    // Saving with nothing recorded explains why instead of writing a file.
    h.get_by_label("Save and replay").click();
    h.run_steps(2);
    assert!(h
        .state()
        .app
        .notice
        .as_ref()
        .unwrap()
        .text
        .contains("at least two"));

    h.key_press(Key::Space);
    h.run_steps(1);
    assert!(h.state().live.running());
    let wait = |h: &mut Harness<'_, Shell>, ms: u64| {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        while std::time::Instant::now() < end {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    wait(&mut h, 800);
    h.get_by_label("Link LIVE");
    assert!(h.state().live.session.stats.frames > 10);
    h.get_by_label("Corrupt 5").click();
    wait(&mut h, 500);
    let s = h.state().live.session.stats;
    assert_eq!(s.crc_errors + s.framing_errors, 5);
    h.get_by_label("Reboot device").click();
    wait(&mut h, 400);
    assert_eq!(h.state().live.session.stats.epochs, 2);

    h.get_by_label("Save and replay").click();
    wait(&mut h, 600);
    let app = &h.state().app;
    assert!(
        matches!(app.capture.source, SourceKind::Simulated(_)),
        "{:?}",
        app.capture.source
    );
    assert_eq!(app.view, View::Replay);
    assert!(app.capture.total.records >= 5);
    h.get_by_label_contains("SIMULATED");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn encoder_push_from_panel_toggles_coarse_dial() {
    let mut h = harness();
    assert!(!h.state().app.coarse);
    h.key_press(Key::F14);
    h.run_steps(1);
    assert!(h.state().app.coarse);
}

#[test]
fn missing_serial_port_is_reported_not_invented() {
    let mut h = harness();
    h.state_mut().live.log_root = None;
    let ctx = h.ctx.clone();
    h.state_mut().start_source(
        &ctx,
        crate::live::SourceSpec::Serial {
            path: "/dev/mv-deck-missing".into(),
            baud: 115_200,
        },
    );
    let end = std::time::Instant::now() + std::time::Duration::from_millis(400);
    while std::time::Instant::now() < end {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(h.state().app.view, View::Live);
    h.get_by_label_contains("HARDWARE · NO PORT");
    h.get_by_label_contains("cannot open /dev/mv-deck-missing");
    assert_eq!(h.state().live.session.stats.frames, 0);
    // Simulator fault buttons are not offered for real hardware.
    assert!(h.query_by_label("Corrupt 5").is_none());
    h.state_mut().live.stop();
}

#[test]
fn sources_view_offers_serial_ports_and_baud() {
    let mut h = harness();
    h.state_mut().ports = vec!["/dev/ttyACM0".into(), "/dev/ttyS6".into()];
    h.state_mut().app.apply(Action::Show(View::Sources));
    h.run_steps(2);
    assert_eq!(h.get_all_by_label("Connect").count(), 2);
    on_screen(&h, "Refresh");
    h.get_by_label("115200 baud").click();
    h.run_steps(2);
    assert_eq!(h.state().baud, 921_600);
    h.get_by_label("921600 baud");
    let _ = SourceKind::Demo;
}

fn wait_for(h: &mut Harness<'_, Shell>, ms: u64, done: impl Fn(&Shell) -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end && !done(h.state()) {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn compare_shows_what_changed_and_exports_a_report() {
    let data = std::env::temp_dir().join(format!("mv-deck-compare-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::env::set_var("XDG_DATA_HOME", &data);
    let mut h = harness();
    h.key_press(Key::Num3);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Compare);
    on_screen(&h, "Open CSV…");
    h.get_by_label_contains("Load capture B to compare");
    // After the repair: the same timing with a steady supply and no misses.
    let after: String = std::iter::once("ms,mv,received".to_owned())
        .chain((0..31).map(|i| format!("{},3300,1", i * 100)))
        .collect::<Vec<_>>()
        .join("\n");
    let file = data.join("after.csv");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(&file, after).unwrap();
    h.get_by_label("Open CSV…").click();
    h.run_steps(2);
    assert!(h.state().app.browser_open);
    h.state_mut().load(file);
    wait_for(&mut h, 3_000, |s| s.app.compare.is_some());
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Compare);
    assert!(
        h.state().app.capture.source.is_synthetic(),
        "A is still the demo"
    );
    h.get_by_label_contains("No misses after, against 4 misses before.");
    h.get_by_label_contains("not its cause");
    for label in ["Swap A and B", "Change…", "Export report"] {
        assert!(on_screen(&h, label).height() >= 44.0, "{label}");
    }
    h.get_by_label("Export report").click();
    h.run_steps(2);
    let note = h.state().app.notice.as_ref().unwrap().text.clone();
    let path = note.strip_prefix("Report saved to ").expect(&note);
    let svg = std::fs::read_to_string(path).unwrap();
    assert!(svg.contains("SYNTHETIC DATA") && svg.contains("4 missed"));
    assert!(
        !svg.contains("after.csv"),
        "no file names in a shareable report"
    );
    h.get_by_label("Swap A and B").click();
    h.run_steps(2);
    assert_eq!(h.state().app.capture.source.label(), "after.csv");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_raw_session_log_opens_in_replay_with_its_origin() {
    use mv_deck::rawlog::{Limits, RawLog};
    let root = std::env::temp_dir().join(format!("mv-deck-session-{}", std::process::id()));
    let dir = root.join("hardware-1234");
    let _ = std::fs::remove_dir_all(&root);
    {
        let mut log = RawLog::create(&dir, Limits::default(), "test").unwrap();
        let mut dev = mv_deck::sim::SimDevice::new(4);
        for step in 1..=80u64 {
            let mut bytes = Vec::new();
            dev.advance(step * 100_000, &mut bytes);
            log.write(step * 100_000, &bytes).unwrap();
        }
    }
    let mut h = harness();
    h.state_mut().load(dir.join("link-0000.bin"));
    wait_for(&mut h, 3_000, |s| s.app.loading.is_none());
    let app = &h.state().app;
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(matches!(app.capture.source, SourceKind::Recorded(_)));
    assert_eq!(app.capture.source.label(), "hardware-1234");
    assert_eq!(app.capture.total.records, 80);
    assert_eq!(app.view, View::Replay);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn long_files_page_through_the_whole_file() {
    let dir = std::env::temp_dir().join(format!("mv-deck-ui-pages-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("long.csv");
    let mut s = String::from("ms,mv,received\n");
    for i in 0..1000 {
        s.push_str(&format!("{},3300,{}\n", i * 10, u8::from(i != 50)));
    }
    std::fs::write(&path, s).unwrap();
    let mut h = harness();
    h.state_mut().load(path);
    wait_for(&mut h, 3_000, |s| s.app.loading.is_none());
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Replay);
    assert_eq!(h.state().app.capture.page, 3);
    assert!(on_screen(&h, "Earlier records").height() >= 44.0);
    on_screen(&h, "File map");
    h.get_by_label("Earlier records").click();
    wait_for(&mut h, 3_000, |s| {
        s.app.capture.page == 2 && s.app.loading.is_none()
    });
    assert_eq!(h.state().app.capture.first_record_number(), 513);
    // Next miss from here goes back to the only miss, on page 0.
    h.key_press(Key::P);
    wait_for(&mut h, 3_000, |s| {
        s.app.capture.page == 0 && s.app.loading.is_none()
    });
    assert_eq!(h.state().app.selected().ms, 500);
    assert!(!h.state().app.selected().received);
    // Clicking the right end of the file map jumps to the last page.
    let map = h.get_by_label("File map").rect();
    click_at(&mut h, map.right_center() - vec2(2.0, 0.0));
    wait_for(&mut h, 3_000, |s| {
        s.app.capture.page == 3 && s.app.loading.is_none()
    });
    assert_eq!(h.state().app.capture.total.records, 1000);
    let _ = std::fs::remove_dir_all(&dir);
}
