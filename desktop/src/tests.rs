//! UI tests at the handheld's exact 1024 x 600 logical size, without a GPU.
use crate::model::{Action, Capture, LoadError, SourceKind, View};
use crate::theme;
use crate::ui::Shell;
use egui::{pos2, vec2, Key, Rect};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;

const SCREEN: Rect = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1024.0, 600.0));

/// The Replay application at 1024 x 600, as the launcher opens it.
fn harness() -> Harness<'static, Shell> {
    let mut h = home_harness();
    h.state_mut().app.view = View::Dashboard;
    h.run_steps(2);
    h
}

/// The application as it starts: on the launcher.
fn home_harness() -> Harness<'static, Shell> {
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
        "Compare",
        "Home",
        "Settings",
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
    assert_eq!(h.state().app.view, View::Home, "Esc leaves the application");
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
    for v in View::EVERY {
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
        "Home",
        "Settings",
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
    h.state_mut().start_source(crate::live::SourceSpec::Serial {
        path: "/dev/mv-deck-missing".into(),
        baud: 115_200,
    });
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
    assert_eq!(h.state().prefs.settings.baud, 921_600);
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

fn temp_settings(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mv-deck-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn settings_view_sets_the_shunt_and_saves_it() {
    use egui::accesskit::Role;
    let dir = temp_settings("prefs-ui");
    let file = dir.join("settings.conf");
    let mut h = harness();
    h.state_mut().use_settings_file(Some(file.clone()), None);
    h.get_by_label("Settings").click();
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Settings);
    for label in [
        "Apply correction",
        "Keys and controls",
        "921600 baud",
        "Use",
    ] {
        on_screen(&h, label);
    }
    // A preset is saved at once.
    h.get_by_label("10").click();
    h.run_steps(2);
    assert_eq!(
        h.state().prefs.settings.correction.shunt_milliohm,
        Some(10.0)
    );
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("shunt_milliohm = 10"), "{text}");
    // Typing in the field is not taken as shortcuts: "o" would open the
    // file browser and "5" would switch to Sources.
    let field = h.get_all_by_role(Role::TextInput).next().unwrap();
    field.click();
    h.run_steps(1);
    h.get_all_by_role(Role::TextInput)
        .next()
        .unwrap()
        .type_text("2,5o");
    h.run_steps(2);
    assert!(!h.state().app.browser_open);
    assert_eq!(h.state().app.view, View::Settings);
    assert_eq!(h.state().prefs.shunt_text, "2,5o");
    h.get_by_label("Set").click();
    h.run_steps(2);
    let err = h
        .state()
        .prefs
        .error
        .clone()
        .expect("a bad value is reported");
    assert!(err.contains("not a number"), "{err}");
    assert_eq!(
        h.state().prefs.settings.correction.shunt_milliohm,
        Some(10.0)
    );
    h.state_mut().prefs.shunt_text = "2,5".into();
    h.get_by_label("Set").click();
    h.run_steps(2);
    assert_eq!(
        h.state().prefs.settings.correction.shunt_milliohm,
        Some(2.5)
    );
    assert!(h.state().prefs.error.is_none());
    // Baud chosen here is the one Sources uses, and survives a restart.
    h.get_by_label("921600 baud").click();
    h.run_steps(2);
    let mut again = harness();
    again
        .state_mut()
        .use_settings_file(Some(file.clone()), None);
    let s = &again.state().prefs.settings;
    assert_eq!(s.baud, 921_600);
    assert_eq!(s.correction.shunt_milliohm, Some(2.5));
    assert_eq!(again.state().live.correction.shunt_milliohm, Some(2.5));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn supply_correction_needs_a_real_reading_and_stays_within_limits() {
    use crate::model::SettingsCommand as C;
    let mut h = harness();
    let shell = h.state_mut();
    // No real reading: nothing to correct.
    shell.settings_command(C::ApplyGain);
    assert!(shell.prefs.error.is_some());
    assert_eq!(shell.prefs.settings.correction.supply_gain, None);
    // The controller reads 3.000 V and the meter 3.030 V.
    shell.live.recorder.supply_raw = Some(3_000_000);
    for _ in 0..3 {
        shell.settings_command(C::StepReference(10));
    }
    assert_eq!(shell.prefs.reference_mv, Some(3_030));
    shell.settings_command(C::ApplyGain);
    let g = shell.prefs.settings.correction.supply_gain.unwrap();
    assert!((g - 1.01).abs() < 1e-9, "{g}");
    assert_eq!(shell.live.recorder.correction.supply_gain, Some(g));
    // 20 % off is refused, and the saved gain is kept.
    for _ in 0..6 {
        shell.settings_command(C::StepReference(100));
    }
    shell.settings_command(C::ApplyGain);
    assert!(shell.prefs.error.as_deref().unwrap().contains("±10 %"));
    assert_eq!(shell.prefs.settings.correction.supply_gain, Some(g));
    shell.settings_command(C::ResetGain);
    assert_eq!(shell.prefs.settings.correction.supply_gain, None);
    // The book keeps the correction and its removal, not the refused one.
    let kinds: Vec<_> = shell
        .calbook
        .book
        .of(mv_deck::calbook::Item::Supply)
        .map(|e| (e.kind, e.reference))
        .collect();
    use mv_deck::calbook::Kind;
    assert_eq!(kinds, [(Kind::First, 3_030_000), (Kind::Cleared, 0)]);
    // A relative captures folder is refused; an absolute one is created.
    shell.prefs.dir_text = "captures".into();
    shell.settings_command(C::CapturesFromText);
    assert!(shell.prefs.error.is_some());
    let dir = temp_settings("prefs-dir").join("caps");
    shell.prefs.dir_text = dir.display().to_string();
    shell.settings_command(C::CapturesFromText);
    assert!(dir.is_dir());
    assert_eq!(shell.captures_root(), dir);
    assert_eq!(shell.live.log_root, Some(dir.join("sessions")));
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn autostart_entry_is_written_and_removed() {
    use crate::model::SettingsCommand as C;
    let dir = temp_settings("prefs-auto");
    let entry = dir.join("autostart").join("mv-deck.desktop");
    let mut h = harness();
    h.state_mut().use_settings_file(None, Some(entry.clone()));
    h.state_mut().app.apply(Action::Show(View::Settings));
    h.run_steps(2);
    h.get_by_label("On").click();
    h.run_steps(2);
    let text = std::fs::read_to_string(&entry).unwrap();
    assert!(text.contains("Exec=mv-deck --fullscreen"));
    h.state_mut().settings_command(C::Autostart(false));
    assert!(!entry.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A controller that sends uncalibrated bus and shunt voltage, as the ESP32
/// firmware does, through a real pseudo-terminal.
#[cfg(unix)]
#[test]
fn uncalibrated_controller_is_labelled_and_the_shunt_gives_current() {
    use mv_deck::protocol::{Calibration, Device, Frame, Message, Quality, Unit};
    use std::io::{BufRead, Write};
    use std::process::{Command as Proc, Stdio};
    let mut bytes = Vec::new();
    let mut seq = 0u16;
    let mut put = |ticks: u32, message: Message| {
        bytes.extend(
            Frame {
                seq,
                ticks,
                message,
            }
            .encode(),
        );
        seq = seq.wrapping_add(1);
    };
    put(
        0,
        Message::Hello {
            device: Device::RadioSensor,
            hw_rev: 1,
            firmware: [0, 1, 0],
            boot_id: 7,
            tick_hz: 1_000_000,
            capabilities: 0b100,
        },
    );
    for k in 1..800u32 {
        let t = k * 100_000;
        for (channel, value) in [(0, 3_300_000), (3, 4_000)] {
            put(
                t,
                Message::Sample {
                    channel,
                    unit: Unit::Microvolt,
                    quality: Quality::Valid,
                    calibration: Calibration::Uncalibrated,
                    value,
                },
            );
        }
        if k % 5 == 0 {
            put(
                t,
                Message::Heartbeat {
                    flags: 0,
                    dropped: 0,
                },
            );
        }
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/ptyfeed.py");
    let mut feeder = Proc::new("python3")
        .arg(script)
        .arg("4")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("python3 is needed for this test");
    feeder.stdin.take().unwrap().write_all(&bytes).unwrap();
    let mut path = String::new();
    std::io::BufReader::new(feeder.stdout.take().unwrap())
        .read_line(&mut path)
        .unwrap();

    let mut h = harness();
    h.state_mut().live.log_root = None;
    // 4 mV across 20 mΩ is 0.200 A.
    h.state_mut()
        .settings_command(crate::model::SettingsCommand::ShuntPreset(20));
    h.state_mut().start_source(crate::live::SourceSpec::Serial {
        path: path.trim().to_owned(),
        baud: 115_200,
    });
    wait_for(&mut h, 3_000, |s| s.live.recorder.current.len() >= 20);
    h.run_steps(2);
    let rec = &h.state().live.recorder;
    assert_eq!(rec.supply_cal, Some(Calibration::Uncalibrated));
    assert_eq!(rec.current_cal, Some(Calibration::User));
    assert_eq!(rec.current.last().unwrap().value, 200_000);
    assert_eq!(rec.supply_raw, Some(3_300_000));
    on_screen(&h, "supply uncalibrated");
    on_screen(&h, "current user calibrated");
    // The multimeter reads 3.333 V: a +1 % correction, labelled USER.
    {
        use crate::model::SettingsCommand as C;
        let shell = h.state_mut();
        shell.settings_command(C::StepReference(33));
        shell.settings_command(C::ApplyGain);
        assert!(shell.prefs.error.is_none(), "{:?}", shell.prefs.error);
    }
    let before = h.state().live.recorder.supply.len();
    wait_for(&mut h, 3_000, |s| s.live.recorder.supply.len() > before + 3);
    h.run_steps(2);
    let rec = &h.state().live.recorder;
    assert_eq!(rec.supply_cal, Some(Calibration::User));
    assert_eq!(rec.supply.last().unwrap().value, 3_333_000);
    on_screen(&h, "supply user calibrated");
    // This controller reports no DC supply: the application says so and
    // offers no control.
    h.state_mut().app.apply(Action::Show(View::Supply));
    h.run_steps(2);
    assert!(h.query_by_label("Switch output on…").is_none());
    assert!(h.query_by_label("Apply").is_none());
    h.state_mut().live.stop();
    // Nothing reads the pty any more, so the feeder may block on a write.
    let _ = feeder.kill();
    let _ = feeder.wait();
}

/// Start the simulated controller from an application's own button and
/// wait until it has reported its subsystems.
fn start_simulator_here(h: &mut Harness<'_, Shell>) {
    h.state_mut().live.log_root = None;
    h.get_by_label("Start simulator").click();
    h.run_steps(2);
    wait_for(h, 6_000, |s| {
        // With its questions answered, so that a test can count its own.
        s.live.devices.settled() && !s.live.devices.sensors.is_empty()
    });
    h.run_steps(2);
}

#[test]
fn launcher_opens_every_application_by_touch_and_pad() {
    let mut h = home_harness();
    assert_eq!(h.state().app.view, View::Home);
    for label in [
        "Replay",
        "Bench tests",
        "Power monitor",
        "DC supply",
        "Multimeter",
        "RF bench",
        "Sensors",
        "Generator",
        "Spectrum",
        "Terminal",
        "CAN bus",
        "Diagnostics",
        "Sources",
    ] {
        // The list holds more entries than the screen; it follows the pad.
        let n = crate::model::TILES
            .iter()
            .position(|v| {
                v.title() == label
                    || (label, *v) == ("Replay", View::Dashboard)
                    || (label, *v) == ("Power monitor", View::Live)
            })
            .unwrap();
        h.state_mut().app.apply(Action::SelectTile(n));
        h.run_steps(4);
        let r = h
            .get_all_by_label(label)
            .map(|n| n.rect())
            .find(|r| r.width() > 300.0)
            .unwrap_or_else(|| panic!("no tile for {label}"));
        assert!(SCREEN.contains_rect(r), "{label} tile off screen");
        assert!(r.height() >= 46.0, "{label} entry too low for touch");
    }
    h.state_mut().app.apply(Action::SelectTile(0));
    h.run_steps(4);
    // Settings has the gear instead of an entry.
    assert!(on_screen(&h, "Settings").height() >= 46.0);
    // The five-way pad: right twice, OK opens the power monitor.
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowRight);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Live);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Home);
    // The panel's FN key goes home from inside any application.
    h.key_press(Key::Num0);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Spectrum);
    h.key_press(Key::F13);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Home);
    // Touch: a tile opens its application; the Home button comes back.
    h.get_all_by_label("DC supply")
        .find(|n| n.rect().width() > 300.0)
        .unwrap()
        .click();
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Supply);
    on_screen(&h, "Home").height();
    h.get_by_label("Home").click();
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Home);
    assert_eq!(crate::model::TILES[h.state().app.tile], View::Supply);
}

#[test]
fn dc_supply_end_to_end_with_the_simulator() {
    use mv_deck::protocol::field::dc;
    use mv_deck::protocol::subsystem::DC_SUPPLY;
    let mut h = home_harness();
    // Everything sent is counted here, and a click is a request too.
    h.state_mut().prefs.settings.vibration = 0;
    h.state_mut().app.apply(Action::Show(View::Supply));
    h.run_steps(2);
    // Nothing connected: no value, no control, an honest explanation.
    on_screen(&h, "Start simulator");
    assert!(h.query_by_label("Switch output on…").is_none());
    start_simulator_here(&mut h);
    assert_eq!(
        h.state().app.view,
        View::Supply,
        "starting stays in the app"
    );
    h.get_by_label_contains("SIMULATED STREAM");
    // 5 V and a 1 A limit, in steps the controller reported.
    for _ in 0..5 {
        h.get_by_label("+1 V").click();
        h.run_steps(1);
    }
    for _ in 0..9 {
        let r = on_screen(&h, "+100 mA");
        assert!(r.height() >= 44.0);
        h.get_by_label("+100 mA").click();
        h.run_steps(1);
    }
    assert_eq!(h.state().drafts.dc_voltage, Some(5_000_000));
    assert_eq!(h.state().drafts.dc_current, Some(1_000_000));
    let d = &h.state().live.devices;
    assert_eq!(
        d.value(DC_SUPPLY, dc::VOLTAGE_SET),
        Some(0),
        "drafts are not sent"
    );
    for _ in 0..2 {
        h.get_all_by_label("Apply")
            .find(|n| !n.accesskit_node().is_disabled())
            .unwrap()
            .click();
        h.run_steps(2);
    }
    wait_for(&mut h, 2_000, |s| {
        s.live.devices.value(DC_SUPPLY, dc::CURRENT_SET) == Some(1_000_000)
            && s.live.devices.value(DC_SUPPLY, dc::VOLTAGE_SET) == Some(5_000_000)
    });
    // Switching on takes two presses.
    let sent = h.state().live.devices.requests.sent;
    h.get_by_label("Switch output on…").click();
    h.run_steps(2);
    assert_eq!(
        h.state().live.devices.requests.sent,
        sent,
        "arming sends nothing"
    );
    on_screen(&h, "Cancel");
    h.get_by_label("Confirm: switch on").click();
    h.run_steps(2);
    wait_for(&mut h, 2_000, |s| {
        s.live.devices.value(DC_SUPPLY, dc::OUTPUT) == Some(1)
            && s.live
                .devices
                .sensor(
                    mv_deck::protocol::channel::DC_VOLTAGE,
                    mv_deck::protocol::Unit::Microvolt,
                )
                .and_then(|x| x.last_valid())
                .is_some_and(|p| p.value > 3_000_000)
    });
    h.run_steps(2);
    let mode = h.state().live.devices.value(DC_SUPPLY, dc::MODE);
    assert!(matches!(mode, Some(1 | 2)), "{mode:?}");
    on_screen(&h, "Switch output off");
    // A simulated trip latches protection and switches the output off.
    h.get_by_label("Simulate over-current").click();
    h.run_steps(2);
    wait_for(&mut h, 2_000, |s| {
        s.live.devices.value(DC_SUPPLY, dc::PROTECTION) != Some(0)
            && s.live.devices.value(DC_SUPPLY, dc::OUTPUT) == Some(0)
    });
    h.run_steps(2);
    assert!(h
        .get_by_label("Switch output on…")
        .accesskit_node()
        .is_disabled());
    h.get_by_label("Clear protection").click();
    h.run_steps(2);
    wait_for(&mut h, 2_000, |s| {
        s.live.devices.value(DC_SUPPLY, dc::PROTECTION) == Some(0)
    });
    let r = h.state().live.devices.requests;
    assert_eq!(r.refused + r.timeouts, 0, "{r:?}");
    h.state_mut().live.stop();
}

#[test]
fn generator_sends_waveform_and_frequency_and_the_dial_steps_it() {
    use mv_deck::protocol::field::generator as g;
    use mv_deck::protocol::subsystem::GENERATOR;
    let mut h = home_harness();
    h.key_press(Key::Num9);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Generator);
    start_simulator_here(&mut h);
    h.get_by_label("Square").click();
    h.run_steps(2);
    wait_for(&mut h, 2_000, |s| {
        s.live.devices.value(GENERATOR, g::WAVEFORM) == Some(2)
    });
    h.get_by_label("1 kHz").click();
    h.run_steps(1);
    h.get_by_label("+ 1 kHz").click();
    h.get_by_label("+ 1 kHz").click();
    h.run_steps(1);
    // The dial steps the draft too.
    h.key_press(Key::CloseBracket);
    h.run_steps(2);
    assert_eq!(h.state().drafts.frequency, Some(400_000));
    h.get_by_label("Apply frequency").click();
    h.run_steps(2);
    wait_for(&mut h, 2_000, |s| {
        s.live.devices.value(GENERATOR, g::FREQUENCY) == Some(400_000)
    });
    h.run_steps(2);
    h.get_by_label_contains("Frequency 4.00000 kHz");
    h.get_by_label("Switch output on").click();
    h.run_steps(2);
    wait_for(&mut h, 2_000, |s| {
        s.live.devices.value(GENERATOR, g::OUTPUT) == Some(1)
    });
    h.state_mut().live.stop();
}

#[test]
fn sensors_list_synthetic_channels_with_their_labels() {
    let mut h = home_harness();
    h.key_press(Key::Num8);
    h.run_steps(2);
    on_screen(&h, "Start simulator");
    start_simulator_here(&mut h);
    wait_for(&mut h, 3_000, |s| {
        s.live
            .devices
            .sensor(
                mv_deck::protocol::channel::TEMPERATURE,
                mv_deck::protocol::Unit::MilliCelsius,
            )
            .is_some()
    });
    h.run_steps(2);
    h.get_by_label_contains("Temperature");
    h.get_by_label_contains("Relative humidity");
    h.get_by_label_contains("Distance");
    assert!(
        h.query_by_label_contains("Channel 8").is_none(),
        "the DC supply output belongs to its own application"
    );
    h.state_mut().live.stop();
}

#[test]
fn spectrum_is_labelled_synthetic_and_retunes() {
    let mut h = home_harness();
    h.key_press(Key::Num0);
    for _ in 0..8 {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(110));
    }
    h.get_by_label_contains("SYNTHETIC SPECTRUM");
    assert!(h.state().spectrum.sweeps >= 3);
    h.get_by_label_contains("dBFS at");
    h.get_by_label("868.30 MHz").click();
    h.run_steps(2);
    assert_eq!(h.state().spectrum.source.center_hz(), 868_300_000);
    h.get_by_label("Pause").click();
    h.run_steps(2);
    let n = h.state().spectrum.sweeps;
    std::thread::sleep(std::time::Duration::from_millis(250));
    h.run_steps(2);
    assert_eq!(h.state().spectrum.sweeps, n, "paused means no new sweeps");
}

#[test]
fn diagnostics_runs_the_computer_checks() {
    let mut h = home_harness();
    h.state_mut().app.apply(Action::Show(View::Diagnostics));
    h.run_steps(2);
    assert!(!h.state().diag.findings.is_empty());
    let first = h.state().diag.at.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    h.get_by_label("Run again").click();
    h.run_steps(2);
    assert!(h.state().diag.at.unwrap() > first);
}

/// A controller on a pseudo-terminal that sends HELLO with `caps` and a
/// temperature every 100 ms for a few seconds. Returns the feeder and the
/// port path.
#[cfg(unix)]
fn pty_controller(caps: u32) -> (std::process::Child, String) {
    use mv_deck::protocol::{Calibration, Device, Frame, Message, Quality, Unit};
    use std::io::{BufRead, Write};
    use std::process::{Command as Proc, Stdio};
    let mut bytes = Vec::new();
    let mut seq = 0u16;
    let mut put = |ticks: u32, message: Message| {
        bytes.extend(
            Frame {
                seq,
                ticks,
                message,
            }
            .encode(),
        );
        seq = seq.wrapping_add(1);
    };
    put(
        0,
        Message::Hello {
            device: Device::RadioSensor,
            hw_rev: 1,
            firmware: [0, 1, 0],
            boot_id: 11,
            tick_hz: 1_000_000,
            capabilities: caps,
        },
    );
    if caps & mv_deck::protocol::capability::SOUND != 0 {
        put(
            1,
            Message::State {
                subsystem: mv_deck::protocol::subsystem::SOUND,
                field: mv_deck::protocol::field::sound::TONE,
                flags: mv_deck::protocol::state_flag::WRITABLE,
                value: 0,
            },
        );
    }
    let motion = caps & mv_deck::protocol::capability::MOTION != 0;
    // Enough for as long as the feeder lives.
    for k in 1..if motion { 1500 } else { 600u32 } {
        if motion {
            // Standing on its side, with a gyroscope that is 1 °/s wrong.
            put(
                k * 100_000,
                Message::Motion {
                    motion: mv_deck::protocol::WireMotion {
                        quality: Quality::Valid,
                        calibration: Calibration::Uncalibrated,
                        acceleration: [1000, 0, 0],
                        rotation: [0, 50, 0],
                    },
                },
            );
        }
        put(
            k * 100_000,
            Message::Sample {
                channel: mv_deck::protocol::channel::TEMPERATURE,
                unit: Unit::MilliCelsius,
                quality: Quality::Valid,
                calibration: Calibration::Factory,
                value: 21_000,
            },
        );
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/ptyfeed.py");
    let mut feeder = Proc::new("python3")
        .arg(script)
        .arg("6")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("python3 is needed for this test");
    feeder.stdin.take().unwrap().write_all(&bytes).unwrap();
    let mut path = String::new();
    std::io::BufReader::new(feeder.stdout.take().unwrap())
        .read_line(&mut path)
        .unwrap();
    (feeder, path.trim().to_owned())
}

/// A panel with a speaker plays the tone instead of the computer.
#[cfg(unix)]
#[test]
fn the_panel_is_asked_to_sound() {
    use crate::ui::contact::Out;
    use mv_deck::protocol::{capability, field, subsystem};
    let (mut feeder, path) = pty_controller(capability::STATUS | capability::SOUND);
    let mut h = home_harness();
    h.state_mut().live.log_root = None;
    h.state_mut()
        .start_source(crate::live::SourceSpec::Simulator);
    h.state_mut().add_source(crate::live::SourceSpec::Serial {
        path,
        baud: 115_200,
    });
    h.state_mut().extra[0].log_root = None;
    let tone = |s: &Shell| {
        let d = &s.extra[0].devices;
        d.value(subsystem::SOUND, field::sound::TONE)
    };
    wait_for(&mut h, 4_000, |s| {
        let d = &s.live.devices;
        let meter = d.value(subsystem::MULTIMETER, field::meter::FUNCTION);
        tone(s).is_some() && meter.is_some()
    });
    assert_eq!(tone(h.state()), Some(0));
    // Only the state was read so far.
    let before = h.state().extra[0].devices.requests.sent;
    let ctx = h.ctx.clone();
    let f = field::meter_function::CONTINUITY;
    let measure = Action::Meter(crate::model::MeterCommand::Function(f));
    h.state_mut().act(&ctx, measure);
    wait_for(&mut h, 8_000, |s| s.contact.on);
    h.run_steps(1);
    assert!(h.state().contact.on);
    assert_eq!(h.state().contact.out, Out::Panel);
    let after = h.state().extra[0].devices.requests.sent;
    assert!(after > before, "{before} {after}");
    h.state_mut().live.stop();
    h.state_mut().extra[0].stop();
    let _ = feeder.kill();
    let _ = feeder.wait();
}

/// Two links at once: a hardware-like controller without a DC supply as
/// the main link, and the simulator as an extra link. The DC supply app
/// finds the supply on the extra link and sends its requests there.
#[cfg(unix)]
#[test]
fn two_links_at_once_and_apps_use_the_link_that_has_the_subsystem() {
    use mv_deck::protocol::capability;
    use mv_deck::protocol::field::dc;
    use mv_deck::protocol::subsystem::DC_SUPPLY;
    let (mut feeder, path) = pty_controller(capability::STATUS | capability::SAMPLES);
    let mut h = home_harness();
    h.state_mut().live.log_root = None;
    h.state_mut().start_source(crate::live::SourceSpec::Serial {
        path,
        baud: 115_200,
    });
    h.state_mut().add_source(crate::live::SourceSpec::Simulator);
    h.state_mut().extra[0].log_root = None;
    wait_for(&mut h, 3_000, |s| {
        s.live.devices.epoch.is_some() && s.extra[0].devices.requests.accepted >= 2
    });
    assert!(!h.state().live.devices.has(capability::DC_SUPPLY));
    assert!(h.state().extra[0].devices.has(capability::DC_SUPPLY));
    // The DC supply app picks the extra link.
    h.state_mut().app.apply(Action::Show(View::Supply));
    h.run_steps(2);
    on_screen(&h, "+1 V");
    h.get_by_label("+1 V").click();
    h.run_steps(2);
    assert_eq!(
        h.state().drafts.dc_voltage,
        Some(1_000_000),
        "{:?}",
        h.state().drafts.message
    );
    h.get_all_by_label("Apply")
        .find(|n| !n.accesskit_node().is_disabled())
        .unwrap()
        .click();
    h.run_steps(2);
    wait_for(&mut h, 2_000, |s| {
        s.extra[0].devices.value(DC_SUPPLY, dc::VOLTAGE_SET) == Some(1_000_000)
    });
    assert_eq!(
        h.state().live.devices.requests.sent,
        0,
        "nothing went to the main link"
    );
    // Sensors list both links; diagnostics shows both.
    h.state_mut().app.apply(Action::Show(View::Sensors));
    let temp = |l: &crate::live::Live| {
        l.devices
            .sensor(
                mv_deck::protocol::channel::TEMPERATURE,
                mv_deck::protocol::Unit::MilliCelsius,
            )
            .is_some()
    };
    wait_for(&mut h, 3_000, |s| temp(&s.live) && temp(&s.extra[0]));
    h.run_steps(2);
    assert_eq!(h.get_all_by_label_contains("Temperature").count(), 2);
    h.state_mut().app.apply(Action::Show(View::Diagnostics));
    h.run_steps(2);
    // An extra link closes on its own.
    h.state_mut().app.apply(Action::Show(View::Sources));
    h.run_steps(2);
    h.get_by_label("Close").click();
    h.run_steps(2);
    assert!(h.state().extra.is_empty());
    h.state_mut().live.stop();
    let _ = feeder.kill();
    let _ = feeder.wait();
}

/// A simulated session is logged in both directions, then played back in
/// the DC supply application as RECORDED, read-only.
#[test]
fn sessions_log_what_was_sent_and_play_back_read_only() {
    use mv_deck::protocol::field::dc;
    use mv_deck::protocol::subsystem::DC_SUPPLY;
    use mv_deck::protocol::{command, Deframer, Message};
    let root = std::env::temp_dir().join(format!("mv-deck-play-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut h = home_harness();
    h.state_mut().app.apply(Action::Show(View::Supply));
    h.run_steps(2);
    h.get_by_label("Start simulator").click();
    h.run_steps(1);
    // The session folder goes under our temporary root.
    h.state_mut().live.stop();
    h.state_mut().live.log_root = Some(root.clone());
    h.state_mut()
        .start_source(crate::live::SourceSpec::Simulator);
    h.state_mut().app.apply(Action::Show(View::Supply));
    wait_for(&mut h, 3_000, |s| s.live.devices.requests.accepted >= 2);
    h.run_steps(2);
    for _ in 0..3 {
        h.get_by_label("+1 V").click();
        h.run_steps(1);
    }
    h.run_steps(1);
    h.get_all_by_label("Apply")
        .find(|n| !n.accesskit_node().is_disabled())
        .unwrap()
        .click();
    h.run_steps(2);
    wait_for(&mut h, 2_000, |s| {
        s.live.devices.value(DC_SUPPLY, dc::VOLTAGE_SET) == Some(3_000_000)
    });
    // A little more data after the change, then stop.
    let until = std::time::Instant::now() + std::time::Duration::from_millis(600);
    while std::time::Instant::now() < until {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let dir = h.state().live.log_status().unwrap().0;
    h.state_mut().live.stop();
    wait_for(&mut h, 10_000, |s| s.live.log_finished());
    // What the host sent is on disk and decodes to the SET.
    let sent = mv_deck::rawlog::read_named(&dir, mv_deck::rawlog::TX).unwrap();
    let mut d = Deframer::default();
    let mut sets = Vec::new();
    for (_, bytes) in &sent {
        d.push(bytes, |r| {
            if let Ok(f) = r {
                if let Message::Request {
                    command: c, args, ..
                } = f.message
                {
                    if c == command::SET {
                        sets.push(args);
                    }
                }
            }
        });
    }
    let mut want = vec![DC_SUPPLY, dc::VOLTAGE_SET];
    want.extend(3_000_000i32.to_le_bytes());
    assert!(sets.contains(&want), "{sets:?}");
    // Played back: the same application, labelled, with no controls.
    h.state_mut().play_session(dir.clone());
    h.state_mut().app.apply(Action::Show(View::Supply));
    wait_for(&mut h, 4_000, |s| {
        s.live.devices.value(DC_SUPPLY, dc::VOLTAGE_SET) == Some(3_000_000)
    });
    h.run_steps(2);
    h.get_by_label_contains("RECORDED");
    assert!(h.query_by_label("Apply").is_none());
    assert!(h.query_by_label("Switch output on…").is_none());
    assert!(
        h.state().live.log_status().is_none(),
        "playback writes no log"
    );
    assert_eq!(
        h.state().live.devices.requests.sent,
        0,
        "a recording is never asked"
    );
    h.state_mut().live.stop();
    let _ = std::fs::remove_dir_all(&root);
}

/// Choosing the RTL-SDR without a receiver keeps the synthetic source and
/// says why; it never pretends.
#[test]
fn spectrum_without_a_receiver_says_why_and_stays_synthetic() {
    let mut h = home_harness();
    h.key_press(Key::Num0);
    h.run_steps(2);
    h.get_by_label("RTL-SDR").click();
    h.run_steps(2);
    let s = &h.state().spectrum;
    if s.source.origin() == mv_deck::hal::Origin::Hardware {
        return; // A receiver is plugged into this machine.
    }
    let e = s.receiver_error.clone().expect("the reason is kept");
    assert!(e.contains("librtlsdr") || e.contains("no RTL-SDR"), "{e}");
    h.get_by_label_contains("RTL-SDR not available");
    h.get_by_label_contains("SYNTHETIC SPECTRUM");
    h.get_by_label("Synthetic").click();
    h.run_steps(2);
    assert!(h.state().spectrum.receiver_error.is_none());
}

/// The whole interface in Romanian: every view renders at 1024 x 600, the
/// main labels are translated, every button stays on screen, and the
/// language survives a restart through the settings file.
#[test]
fn romanian_interface_renders_every_view_on_screen() {
    use crate::i18n::Lang;
    use crate::model::SettingsCommand as C;
    use egui::accesskit::Role;
    let dir = temp_settings("lang");
    let file = dir.join("settings.conf");
    let mut h = home_harness();
    h.state_mut().use_settings_file(Some(file.clone()), None);
    h.state_mut().live.log_root = None;
    h.state_mut().settings_command(C::Language(Lang::Ro));
    h.run_steps(2);
    for label in [
        "Acasă",
        "Monitor alimentare",
        "Sursă DC",
        "Senzori",
        "Setări",
    ] {
        assert!(h.query_all_by_label(label).count() > 0, "{label}");
    }
    // Further down the list.
    let last = crate::model::TILES.len() - 1;
    h.state_mut().app.apply(Action::SelectTile(last));
    h.run_steps(4);
    assert!(h.query_all_by_label("Diagnoză").count() > 0);
    h.state_mut()
        .start_source(crate::live::SourceSpec::Simulator);
    wait_for(&mut h, 3_000, |s| s.live.devices.requests.accepted >= 2);
    for v in View::EVERY {
        h.state_mut().app.apply(Action::Show(v));
        h.run_steps(3);
        for b in h.get_all_by_role(Role::Button) {
            let r = b.rect();
            assert!(
                SCREEN.contains_rect(r.shrink(0.5)),
                "{:?} button {:?} at {r:?} is off screen in Romanian",
                v,
                b.accesskit_node().label()
            );
        }
    }
    h.state_mut().app.apply(Action::Show(View::Supply));
    h.run_steps(2);
    on_screen(&h, "Pornește ieșirea…");
    h.get_by_label_contains("FLUX SIMULAT");
    h.state_mut().live.stop();
    // A new start reads the language back.
    let mut again = home_harness();
    again
        .state_mut()
        .use_settings_file(Some(file.clone()), None);
    assert_eq!(again.state().prefs.settings.language, Lang::Ro);
    again.run_steps(2);
    again.get_by_label("Acasă");
    crate::i18n::set(Lang::En);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bench_checklist_by_touch_and_pad_with_a_saved_report() {
    use crate::bench::Verdict;
    let dir = std::env::temp_dir().join(format!("mv-bench-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut h = home_harness();
    h.state_mut().prefs.settings.captures_dir = Some(dir.clone());
    h.get_all_by_label("Bench tests")
        .find(|n| n.rect().width() > 300.0)
        .unwrap()
        .click();
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Bench);
    for id in ["B1", "B14"] {
        let r = h.get_by_label_contains(&format!("{id} ")).rect();
        assert!(SCREEN.contains_rect(r), "{id} row off screen");
    }
    // B2 has nothing the app can count; the pad moves down to it.
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(h.state().bench.selected, 1);
    let pass = on_screen(&h, "Pass");
    assert!(pass.height() >= 44.0, "verdict buttons are touch sized");
    h.get_by_label("Pass").click();
    h.run_steps(2);
    assert_eq!(h.state().bench.entries[1].verdict, Verdict::Pass);
    assert!(h.state().bench.entries[1].evidence.is_empty());
    // Touch a row, then fail it: the simulator is not evidence.
    h.state_mut().live.start();
    h.run_steps(2);
    h.get_by_label("B9 Reboot").click();
    h.run_steps(2);
    assert_eq!(h.state().bench.selected, 8);
    h.get_by_label("Fail").click();
    h.run_steps(2);
    let e = &h.state().bench.entries[8];
    assert_eq!(e.verdict, Verdict::Fail);
    assert_eq!(e.evidence, ["1 simulated or recorded link(s) left out"]);
    h.get_by_label("Save report").click();
    h.run_steps(2);
    let saved = h.state().bench.saved.clone().unwrap().unwrap();
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(text.contains("1 pass · 1 fail · 0 skipped · 40 untested"));
    assert!(text.contains("## B9 · Reboot · FAIL"));
    assert!(text.contains("MV-DECK ZERO doctor"));
    h.state_mut().live.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn output_state_is_unknown_once_the_link_is_gone() {
    use crate::ui::supply::link_confirms;
    let mut live = crate::live::Live::default();
    assert!(!link_confirms(&live), "a stopped link confirms nothing");
    live.start();
    let t0 = std::time::Instant::now();
    while live.state() != Some(mv_deck::link::LinkState::Live) {
        assert!(t0.elapsed().as_secs() < 3, "simulator never went live");
        std::thread::sleep(std::time::Duration::from_millis(20));
        live.poll();
    }
    assert!(link_confirms(&live));
    live.stop();
    assert!(!link_confirms(&live));
}

#[test]
fn launcher_stage_opens_the_selected_application_and_never_invents_a_signal() {
    let mut h = home_harness();
    // Down the list to the power monitor: nothing streams, so no figure.
    h.key_press(Key::ArrowDown);
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    let s = h.state().stage(View::Live);
    assert!(s.value.is_none());
    assert!(matches!(s.art, crate::ui::home::Art::NoSignal(_)));
    assert_eq!(s.seam, "NO LINK");
    let open = on_screen_width(&h, "Open Power monitor");
    assert!(open >= 100.0);
    h.get_by_label("Open Power monitor").click();
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Live);
    // With the simulator running the stage carries its reading and counters.
    h.state_mut().live.start();
    wait_for(&mut h, 3_000, |s| s.live.recorder.supply.last().is_some());
    h.key_press(Key::Escape);
    h.run_steps(2);
    let s = h.state().stage(View::Live);
    assert_eq!(s.value.as_ref().unwrap().1, "V");
    assert!(s.seam.starts_with("BOOT "), "{}", s.seam);
    h.state_mut().live.stop();
}

/// Width of a control that may bleed off the right edge.
fn on_screen_width(h: &Harness<'_, Shell>, label: &str) -> f32 {
    h.get_by_label(label).rect().intersect(SCREEN).width()
}

#[test]
fn holding_a_supply_key_raises_the_draft_and_sends_nothing() {
    let mut h = home_harness();
    // Everything sent is counted here, and a click is a request too.
    h.state_mut().prefs.settings.vibration = 0;
    h.state_mut().app.apply(Action::Show(View::Supply));
    h.run_steps(2);
    start_simulator_here(&mut h);
    let pos = on_screen(&h, "+10 mA").center();
    let sent = h.state().live.devices.requests.sent;
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.hover_at(pos);
    h.run_steps(1);
    h.event(button(true));
    h.run_steps(1);
    let start = h.ctx.input(|i| i.time);
    while h.ctx.input(|i| i.time) - start < 1.2 {
        h.run_steps(1);
    }
    h.event(button(false));
    h.run_steps(2);
    let held = h.state().drafts.dc_current.unwrap();
    assert!((130_000..=200_000).contains(&held), "{held}");
    h.run_steps(5);
    assert_eq!(h.state().drafts.dc_current, Some(held), "release stops it");
    assert_eq!(h.state().live.devices.requests.sent, sent);
    h.state_mut().live.stop();
}

/// The simulated probes touch and part every 3 s.
#[test]
fn the_continuity_tone_follows_the_probes() {
    use crate::ui::contact::Out;
    use mv_deck::protocol::{field, subsystem};
    let mut h = home_harness();
    h.key_press(Key::M);
    h.run_steps(2);
    start_simulator_here(&mut h);
    let read = |s: &Shell| {
        let d = &s.live.devices;
        d.value(subsystem::MULTIMETER, field::meter::FUNCTION)
    };
    wait_for(&mut h, 5_000, |s| read(s).is_some());
    h.run_steps(2);
    assert!(h.query_by_label("Sound on contact").is_none());
    assert_eq!(h.state().contact.out, Out::None);
    h.get_by_label("Continuity").click();
    wait_for(&mut h, 8_000, |s| s.contact.on);
    let connected = |s: &Shell| {
        let r = s.meter.stats.last.unwrap();
        mv_deck::meter::connected(&r)
    };
    assert!(h.state().contact.on && connected(h.state()));
    assert!(matches!(h.state().contact.out, Out::Computer(_)));
    wait_for(&mut h, 8_000, |s| !s.contact.on);
    assert!(!h.state().contact.on && !connected(h.state()));
    // It goes on behind another screen.
    h.state_mut().app.apply(Action::Show(View::Files));
    wait_for(&mut h, 8_000, |s| s.contact.on);
    assert!(h.state().contact.on);
    // A held display is silent, and so is a tone that is switched off.
    h.state_mut().app.apply(Action::Show(View::Meter));
    h.run_steps(2);
    h.get_by_label("Hold").click();
    h.run_steps(3);
    assert!(connected(h.state()) && !h.state().contact.on);
    h.get_by_label("Release").click();
    h.get_by_label("Sound on contact").click();
    h.run_steps(3);
    assert!(!h.state().prefs.settings.meter_sound && !h.state().contact.on);
    assert_eq!(h.state().contact.out, Out::None);
    h.get_by_label("Sound on contact").click();
    wait_for(&mut h, 8_000, |s| s.contact.on);
    assert!(h.state().contact.on);
    // The link is gone: silent at once, not after the last reading is old.
    h.state_mut().live.stop();
    h.run_steps(1);
    assert!(!h.state().contact.on);
}

#[test]
fn multimeter_measures_holds_and_exports() {
    use mv_deck::protocol::field::meter_function as mf;
    let dir = std::env::temp_dir().join(format!("mv-meter-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut h = home_harness();
    h.state_mut().prefs.settings.captures_dir = Some(dir.clone());
    h.key_press(Key::M);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Meter);
    start_simulator_here(&mut h);
    let read = |s: &Shell| s.live.devices.value(4, 1);
    assert_eq!(read(h.state()), Some(mf::OFF), "off until asked");
    for name in [
        "V DC",
        "V AC",
        "A DC",
        "Continuity",
        "Diode",
        "Capacitance",
        "Power, W",
    ] {
        assert!(on_screen(&h, name).height() >= 46.0);
    }
    h.get_by_label("Resistance").click();
    wait_for(&mut h, 3_000, |s| s.meter.stats.count >= 3);
    assert_eq!(read(h.state()), Some(mf::RESISTANCE));
    let v = h.state().meter.stats.last.unwrap().value;
    assert!((4_690_000..4_715_000).contains(&v), "{v}");
    h.get_by_label("Hold").click();
    h.run_steps(2);
    let held = h.state().meter.stats.held.unwrap();
    let n = h.state().meter.stats.count;
    wait_for(&mut h, 3_000, |s| s.meter.stats.count > n + 2);
    assert_eq!(h.state().meter.stats.shown(), Some(held));
    h.get_by_label("Release").click();
    h.run_steps(2);
    h.get_by_label("Save CSV").click();
    h.run_steps(2);
    let file = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap();
    assert!(file
        .file_name()
        .to_string_lossy()
        .starts_with("multimeter-simulated-"));
    let text = std::fs::read_to_string(file.path()).unwrap();
    assert!(
        text.starts_with("seconds,milliohm,valid\n0.000,47"),
        "{text}"
    );
    // Another function starts its own statistics.
    h.get_by_label("Diode").click();
    wait_for(&mut h, 3_000, |s| {
        s.live.devices.value(4, 1) == Some(mf::DIODE) && s.meter.stats.count >= 1
    });
    assert!(h.state().meter.stats.max.unwrap() < 700_000);
    h.state_mut().live.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rf_bench_guards_its_output_and_measures_a_filter() {
    use mv_deck::protocol::field::rf;
    use mv_deck::protocol::subsystem::RF_GENERATOR as RF;
    let mut h = home_harness();
    h.key_press(Key::R);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Rf);
    start_simulator_here(&mut h);
    let out = |s: &Shell| s.live.devices.value(RF, rf::OUTPUT);
    assert_eq!(out(h.state()), Some(0), "off at the start");
    let locked = |h: &Harness<'_, Shell>, l: &str| h.get_by_label(l).accesskit_node().is_disabled();
    assert!(locked(&h, "Switch RF on…"));
    h.get_by_label("Joined by cable, no antenna").click();
    h.run_steps(2);
    assert!(locked(&h, "Switch RF on…"), "still too strong");
    let plus = on_screen(&h, "+").center();
    for _ in 0..2 {
        click_at(&mut h, plus);
    }
    assert_eq!(h.state().rf.path.attenuation_db, 20);
    // Two presses, then it is on; leaving the bench switches it off.
    h.get_by_label("Switch RF on…").click();
    h.run_steps(2);
    assert_eq!(out(h.state()), Some(0), "arming sends nothing");
    h.get_by_label("Confirm: RF on").click();
    wait_for(&mut h, 2_000, |s| s.live.devices.value(3, 1) == Some(1));
    h.key_press(Key::Escape);
    wait_for(&mut h, 2_000, |s| s.live.devices.value(3, 1) == Some(0));
    assert_eq!(h.state().app.view, View::Home);
    assert!(!h.state().rf.cable_only, "asked again next time");

    // The component tester: the cable first, then the part.
    h.key_press(Key::R);
    h.run_steps(2);
    h.get_by_label("Joined by cable, no antenna").click();
    h.run_steps(2);
    h.get_by_label("Component tester").click();
    h.run_steps(2);
    h.get_by_label("51").click();
    h.run_steps(2);
    assert!(locked(&h, "2 · Measure part"), "needs the cable first");
    for (label, done) in [
        (
            "1 · Measure cable",
            (|s: &Shell| s.rf.cable.is_some()) as fn(&Shell) -> bool,
        ),
        ("2 · Measure part", |s: &Shell| s.rf.part.is_some()),
    ] {
        h.get_by_label(label).click();
        h.run_steps(2);
        wait_for(&mut h, 20_000, |s| s.rf.running.is_none());
        assert_eq!(h.state().rf.message, None);
        assert!(done(h.state()), "{label}");
    }
    wait_for(&mut h, 2_000, |s| s.live.devices.value(3, 1) == Some(0));
    let s = &h.state().rf;
    let r =
        mv_deck::rf::Response::new(s.cable.as_ref().unwrap(), s.part.as_ref().unwrap()).unwrap();
    let f = r.figures().unwrap();
    assert!((f.best_db + 2.0).abs() < 0.5, "{f:?}");
    assert!(
        (f.bandwidth_khz().unwrap() - 20_000.0).abs() < 2_500.0,
        "{f:?}"
    );
    assert!(r.setup.simulated);
    // Changing the path makes the old reference useless, and says so.
    click_at(&mut h, plus);
    h.get_by_label("2 · Measure part").click();
    h.run_steps(2);
    wait_for(&mut h, 20_000, |s| s.rf.running.is_none());
    let s = &h.state().rf;
    assert!(
        mv_deck::rf::Response::new(s.cable.as_ref().unwrap(), s.part.as_ref().unwrap()).is_err()
    );
    let r = h.state().live.devices.requests;
    assert_eq!(r.refused + r.timeouts, 0, "{r:?}");
    h.state_mut().live.stop();
}

#[test]
fn meter_shows_the_reported_range() {
    let mut h = home_harness();
    h.key_press(Key::M);
    h.run_steps(2);
    start_simulator_here(&mut h);
    for (name, range) in [
        ("V DC", "Design range ±12 V"),
        ("V AC", "Design range up to 6 V"),
        ("A DC", "Design range ±500 mA"),
        ("Resistance", "Design range up to 1 MΩ"),
        ("Capacitance", "Design range 100 nF to 1000 µF"),
        ("Diode", "Design range up to 2.5 V"),
    ] {
        h.get_by_label(name).click();
        let want = range.to_owned();
        let f = crate::ui::meter::FUNCTIONS
            .iter()
            .find(|x| x.1 == name)
            .unwrap()
            .0;
        wait_for(&mut h, 3_000, |s| {
            s.live.devices.value(4, 1) == Some(f) && s.meter.stats.count >= 1
        });
        let got = crate::ui::meter::range(&h.state().live.devices, f)
            .map_or_else(String::new, |r| format!("Design range {r}"));
        assert_eq!(got, want, "{name}");
    }
    h.state_mut().live.stop();
}

#[test]
fn meter_says_why_there_is_no_reading() {
    use mv_deck::link::{Event, Timed};
    use mv_deck::protocol::field::{meter, meter_function as mf, meter_status as ms};
    use mv_deck::protocol::Message;
    let mut h = home_harness();
    h.key_press(Key::M);
    h.run_steps(2);
    start_simulator_here(&mut h);
    h.get_by_label("Resistance").click();
    wait_for(&mut h, 3_000, |s| s.meter.stats.count >= 1);
    // The controller's own words, as the firmware sends them.
    let tell = |h: &mut Harness<'_, Shell>, field, value| {
        let live = &mut h.state_mut().live;
        let now = live.now_us();
        let message = Message::State {
            subsystem: 4,
            field,
            flags: 0,
            value,
        };
        let t = Timed {
            device_us: now,
            host_rx_us: now,
            aligned_us: now,
            message,
        };
        live.devices.ingest(&Event::Data(t), now);
    };
    let word =
        |h: &Harness<'_, Shell>| crate::ui::meter::outside(&h.state().live.devices, mf::RESISTANCE);
    assert_eq!(word(&h), "OPEN CIRCUIT");
    tell(&mut h, meter::STATUS, ms::VOLTAGE);
    h.run_steps(2);
    assert_eq!(word(&h), "—", "a voltage is not an open circuit");
    assert!(h.query_by_label("Resistance").is_some());
    tell(&mut h, meter::FUNCTIONS, 0);
    h.run_steps(2);
    assert!(
        h.query_by_label("Resistance").is_none(),
        "no functions without the board"
    );
    h.state_mut().live.stop();
}

#[test]
fn multimeter_is_calibrated_and_remembers_it() {
    use mv_deck::calbook::{Item, Kind};
    use mv_deck::link::{Event, Timed};
    use mv_deck::protocol::field::{meter, meter_function as mf};
    use mv_deck::protocol::{channel, Calibration, Message, Quality, Unit};
    let dir = temp_settings("meter-cal");
    let file = dir.join("settings.conf");
    let mut h = home_harness();
    h.state_mut().use_settings_file(Some(file.clone()), None);
    h.state_mut().calbook.text = " Good meter, 5 digits ".into();
    h.state_mut()
        .calbook_command(crate::model::CalBookCommand::Instrument);
    h.key_press(Key::M);
    h.run_steps(2);
    // A serial link whose port is missing; the test plays the controller.
    h.state_mut().live.log_root = None;
    h.state_mut().live.source = crate::live::SourceSpec::Serial {
        path: "/nonexistent/meter".into(),
        baud: 115_200,
    };
    h.state_mut().live.start();
    let send = |h: &mut Harness<'_, Shell>, message| {
        let live = &mut h.state_mut().live;
        let now = live.now_us();
        let t = Timed {
            device_us: now,
            host_rx_us: now,
            aligned_us: now,
            message,
        };
        live.devices.ingest(&Event::Data(t), now);
    };
    let state = |h: &mut Harness<'_, Shell>, field, value| {
        let subsystem = 4;
        let flags = 0;
        send(
            h,
            Message::State {
                subsystem,
                field,
                flags,
                value,
            },
        );
    };
    let read = |h: &mut Harness<'_, Shell>, value: i32| {
        for _ in 0..8 {
            send(
                h,
                Message::Sample {
                    channel: channel::METER,
                    unit: Unit::Milliohm,
                    quality: Quality::Valid,
                    calibration: Calibration::Uncalibrated,
                    value,
                },
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        h.run_steps(2);
    };
    let shown = |h: &Harness<'_, Shell>| {
        let s = h.state();
        let d = s.live.devices.sensor(channel::METER, Unit::Milliohm);
        (
            s.meter.stats.last.unwrap().value,
            d.unwrap().calibration == Calibration::User,
        )
    };
    state(&mut h, meter::FUNCTION, mf::RESISTANCE);
    read(&mut h, 300);
    h.get_by_label("Calibrate").click();
    h.run_steps(2);
    for name in ["Save zero", "Save this point", "Clear", "Done"] {
        assert!(on_screen(&h, name).height() >= 46.0, "{name}");
    }
    // 0.3 Ω of leads.
    h.get_by_label("Save zero").click();
    h.run_steps(2);
    read(&mut h, 300);
    assert_eq!(shown(&h), (0, false), "a zero is not a calibration");
    // 9.95 kΩ is likely a resistor of 10 kΩ. The instrument says 9.99 kΩ.
    state(&mut h, meter::RANGE, 1);
    read(&mut h, 9_950_300);
    assert_eq!(
        h.state().meter.panel.reference(&h.state().live),
        Some(10_000_000)
    );
    h.get_by_label("−10\nΩ").click();
    h.run_steps(2);
    h.get_by_label("Save this point").click();
    h.run_steps(2);
    assert_eq!(h.state().meter.panel.error, None);
    assert_eq!(h.state().meter.stats.count, 0, "statistics start over");
    read(&mut h, 9_950_300);
    assert_eq!(shown(&h), (9_990_000, true));
    // The lowest range has only the zero.
    state(&mut h, meter::RANGE, 0);
    read(&mut h, 100_300);
    assert_eq!(shown(&h), (100_000, false));
    // A reference 20 % off is refused, and nothing changes.
    state(&mut h, meter::RANGE, 1);
    read(&mut h, 9_950_300);
    for _ in 0..2 {
        h.get_by_label("+1\nkΩ").click();
        h.run_steps(2);
    }
    h.get_by_label("Save this point").click();
    h.run_steps(2);
    let error = h.state().meter.panel.error.clone().unwrap();
    assert!(error.contains("The limit is 10 %"), "{error}");
    // Another start of the application has the same correction, and a new
    // session keeps it.
    let mut again = home_harness();
    again.state_mut().use_settings_file(Some(file), None);
    again.state_mut().live.log_root = None;
    again.state_mut().live.start();
    let cal = again.state().live.devices.meter_cal.clone();
    assert_eq!(cal.apply(mf::RESISTANCE, 1, 9_950_300), (9_990_000, true));
    // The book has the zero and the point, and not the refused one. It names
    // the instrument, which was written before.
    let book = again.state().calbook.book.clone();
    assert_eq!(book, h.state().calbook.book);
    let ohms = |range| {
        let function = mf::RESISTANCE;
        Item::Meter(mv_deck::meter_cal::Slot { function, range })
    };
    assert_eq!((book.len(), book.items()), (2, vec![ohms(0), ohms(1)]));
    let e = book.latest(ohms(1)).unwrap();
    assert_eq!((e.kind, e.reference), (Kind::First, 9_990_000));
    assert_eq!(e.with, "Good meter, 5 digits");
    // Off by 0.4 % as built, with the leads taken out.
    assert!((e.error.unwrap() + 0.4).abs() < 0.01, "{e:?}");
    // Its screen, with an invented book and back.
    again.state_mut().app.apply(Action::Show(View::CalBook));
    again.run_steps(2);
    on_screen(&again, "Good meter, 5 digits");
    again.get_by_label("Show an example").click();
    again.run_steps(2);
    on_screen(&again, "History of V DC");
    on_screen(&again, "+0.12 %");
    again.get_by_label("Back to my book").click();
    again.run_steps(2);
    on_screen(&again, "History of Resistance · range 2");
    assert_eq!(again.state().calbook.book, book);
    again.state_mut().live.stop();
    // Clearing takes two presses.
    h.get_by_label("Clear").click();
    h.run_steps(2);
    assert!(!h.state().live.devices.meter_cal.is_empty());
    h.get_by_label("Clear for good").click();
    h.run_steps(2);
    assert!(h.state().live.devices.meter_cal.is_empty());
    h.get_by_label("Done").click();
    h.run_steps(2);
    assert!(h.query_by_label("Resistance").is_some());
    h.state_mut().live.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn simulated_readings_are_not_calibrated() {
    let mut h = home_harness();
    h.key_press(Key::M);
    h.run_steps(2);
    start_simulator_here(&mut h);
    h.get_by_label("V DC").click();
    wait_for(&mut h, 3_000, |s| s.meter.stats.count >= 3);
    h.get_by_label("Calibrate").click();
    h.run_steps(2);
    assert!(h.query_by_label("Save this point").is_none());
    assert!(h.state().live.devices.meter_raw.is_empty());
    h.state_mut().live.stop();
}

#[test]
fn safety_cutoff_stays_latched_while_its_cause_lasts() {
    use mv_deck::protocol::field::{dc, protection};
    let mut h = home_harness();
    h.key_press(Key::Num7);
    h.run_steps(2);
    start_simulator_here(&mut h);
    h.get_by_label("Simulate cut-off").click();
    wait_for(&mut h, 2_000, |s| {
        s.live.devices.value(1, dc::PROTECTION) == Some(protection::SAFETY_CUTOFF)
    });
    h.run_steps(2);
    h.get_by_label("Clear protection").click();
    wait_for(&mut h, 2_000, |s| s.live.devices.requests.refused == 1);
    assert_eq!(
        h.state().live.devices.value(1, dc::PROTECTION),
        Some(protection::SAFETY_CUTOFF),
        "the cause is still there"
    );
    std::thread::sleep(std::time::Duration::from_millis(3_000));
    h.run_steps(2);
    h.get_by_label("Clear protection").click();
    wait_for(&mut h, 2_000, |s| {
        s.live.devices.value(1, dc::PROTECTION) == Some(0)
    });
    assert_eq!(
        h.state().live.devices.value(1, dc::OUTPUT),
        Some(0),
        "stays off"
    );
    h.state_mut().live.stop();
}

#[test]
fn bluetooth_opens_from_diagnostics_and_says_what_is_missing() {
    use crate::bluetooth::{Adapter, Device, Report};
    let mut h = home_harness();
    h.key_press(Key::D);
    h.run_steps(2);
    h.get_by_label("Bluetooth…").click();
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Bluetooth);
    // Whatever this computer has, an answer arrives and nothing is invented.
    wait_for(&mut h, 6_000, |s| s.bluetooth.report.is_some());
    h.run_steps(2);
    // An adapter that is off cannot search.
    h.state_mut().bluetooth.report = Some(Ok(Report {
        adapters: vec![Adapter {
            name: "deck".into(),
            ..Adapter::default()
        }],
        devices: vec![Device {
            name: "Test board".into(),
            rssi: Some(-60),
            ..Device::default()
        }],
    }));
    h.step();
    let search = h.get_by_label("Search for 20 s");
    assert!(search.accesskit_node().is_disabled());
    assert!(h.query_by_label("Switch Bluetooth on").is_some());
    h.get_by_label("Back to Diagnostics").click();
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Diagnostics);
}

#[test]
fn the_screen_rests_and_the_touch_that_wakes_it_presses_nothing() {
    use crate::screen::Stage;
    use mv_deck::protocol::{field::power::SCREEN, subsystem::POWER};
    let mut h = home_harness();
    let powered = |s: &Shell| s.live.devices.value(POWER, SCREEN);
    h.state_mut().app.apply(Action::Show(View::Modules));
    h.run_steps(2);
    start_simulator_here(&mut h);
    h.state_mut().app.apply(Action::Show(View::Screen));
    h.run_steps(2);
    // Brightness by touch and by the dial, never below what can be read.
    h.get_by_label("25 %").click();
    h.run_steps(2);
    assert_eq!(h.state().prefs.settings.screen_percent, 25);
    for (steps, want) in [(2, 35), (-9, 10), (99, 100)] {
        h.state_mut().app.apply(Action::Show(View::Screen));
        let ctx = h.ctx.clone();
        h.state_mut().act(&ctx, Action::Scrub(steps));
        h.run_steps(1);
        assert_eq!(h.state().prefs.settings.screen_percent, want);
        assert!((h.state().screen.shade() - (100 - want) as f32 * 0.0084).abs() < 0.001);
    }
    // Off by hand: the controller takes the power away.
    assert_eq!(powered(h.state()), Some(1));
    let place = on_screen(&h, "25 %").center();
    h.get_by_label("Switch the screen off now").click();
    h.run_steps(2);
    assert_eq!(h.state().screen.stage, Stage::Off);
    wait_for(&mut h, 3_000, |s| powered(s) == Some(0));
    assert_eq!(powered(h.state()), Some(0));
    // It stays dark while this program lives, longer than 3 s.
    let end = std::time::Instant::now() + std::time::Duration::from_millis(3_600);
    while std::time::Instant::now() < end {
        h.run_steps(1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(powered(h.state()), Some(0));
    }
    assert!(!h.state().something_is_on(), "a dark screen is no output");
    h.run_steps(60);
    assert!(h.query_by_label("25 %").is_none(), "nothing to press");
    click_at(&mut h, place);
    h.run_steps(2);
    assert_eq!(h.state().screen.stage, Stage::Bright);
    assert_eq!(h.state().prefs.settings.screen_percent, 100);
    wait_for(&mut h, 3_000, |s| powered(s) == Some(1));
    assert_eq!(powered(h.state()), Some(1));
    // The next touch counts again.
    click_at(&mut h, place);
    h.run_steps(2);
    assert_eq!(h.state().prefs.settings.screen_percent, 25);
    h.state_mut().live.stop();
}

#[test]
fn presses_are_felt_but_not_where_shaking_would_spoil_something() {
    let mut h = home_harness();
    h.state_mut().app.apply(Action::Show(View::Modules));
    h.run_steps(2);
    start_simulator_here(&mut h);
    let felt = |h: &Harness<'_, Shell>| h.state().live.devices.requests.sent;
    let settle = |h: &mut Harness<'_, Shell>| {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(250);
        while std::time::Instant::now() < end {
            h.run_steps(1);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        wait_for(h, 3_000, |s| s.live.devices.settled());
    };
    h.state_mut().app.apply(Action::Show(View::Screen));
    settle(&mut h);
    let n = felt(&h);
    h.get_by_label("Strong").click();
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(felt(&h), n + 1, "the new strength is felt at once");
    let r = h.state().live.devices.results.back().unwrap().clone();
    assert_eq!(r.what, "vibration");
    assert_eq!(r.outcome, mv_deck::hal::Outcome::Ok);
    assert_eq!(h.state().prefs.settings.vibration, 3);
    // Choosing nothing is not felt, and nothing is after it.
    h.get_by_label("Not at all").click();
    h.run_steps(2);
    h.get_by_label("50 %").click();
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(felt(&h), n + 1);
    h.get_by_label("Light").click();
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(felt(&h), n + 2);
    // The spirit level stays still.
    h.state_mut().app.apply(Action::Show(View::Tilt));
    settle(&mut h);
    let n = felt(&h);
    h.key_press(Key::H);
    h.run_steps(2);
    h.key_press(Key::H);
    h.run_steps(2);
    settle(&mut h);
    assert_eq!(felt(&h), n, "nothing shakes in Tilt");
    // Elsewhere a key is felt like a touch.
    h.key_press(Key::S);
    h.run_steps(2);
    settle(&mut h);
    h.key_press(Key::H);
    h.run_steps(2);
    settle(&mut h);
    assert!(felt(&h) > n);
    h.state_mut().live.stop();
}

#[test]
fn a_new_program_is_installed_after_asking() {
    use mv_deck::update::{practice, Fault, Step};
    let mut h = home_harness();
    let dir = temp_settings("programs");
    let folder = dir.join(crate::update::FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("old.bin"), practice([0, 0, 9], 20_000)).unwrap();
    std::fs::write(folder.join("broken.uf2"), "UF2?").unwrap();
    h.state_mut().prefs.settings.captures_dir = Some(dir.clone());
    h.state_mut().app.apply(Action::Show(View::Modules));
    h.run_steps(2);
    start_simulator_here(&mut h);
    h.get_by_label("Programs…").click();
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Update);
    wait_for(&mut h, 3_000, |s| s.updates.shelf.good.len() == 2);
    h.run_steps(2);
    let text = "broken.uf2 is not used: not a program for a controller.";
    assert!(h.query_all_by_label_contains(text).count() <= 1);
    assert_eq!(h.state().updates.shelf.bad.len(), 1);
    on_screen(&h, "0.1.1 · to install");
    // The invented file is newer; the other one is on the shelf too.
    h.get_by_label("Another file").click();
    h.run_steps(2);
    on_screen(&h, "0.0.9 · older than the one that runs");
    h.get_by_label("Another file").click();
    h.run_steps(2);
    let version = |s: &Shell| s.live.devices.epoch.unwrap().firmware;
    // One press asks, and Cancel leaves everything as it is.
    h.get_by_label("Install 0.1.1").click();
    h.run_steps(2);
    assert!(h.state().updates.sending.is_none());
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    h.get_by_label("Install 0.1.1").click();
    h.run_steps(2);
    h.get_by_label("Yes, install 0.1.1").click();
    h.run_steps(2);
    // It goes on behind another screen.
    h.state_mut().app.apply(Action::Show(View::Files));
    wait_for(&mut h, 40_000, |s| !s.updates.busy());
    assert_eq!(h.state().updates.sending.as_ref().unwrap().step, Step::Done);
    assert_eq!(version(h.state()), [0, 1, 1]);
    // Stopped half way, the old one stays.
    h.state_mut().app.apply(Action::Show(View::Update));
    h.run_steps(3);
    h.get_by_label("Install 0.1.2").click();
    h.run_steps(2);
    h.get_by_label("Yes, install 0.1.2").click();
    h.run_steps(4);
    h.get_by_label("Stop").click();
    h.run_steps(2);
    let sending = h.state().updates.sending.as_ref().unwrap();
    assert_eq!(sending.step, Step::Failed(Fault::Stopped));
    assert_eq!(version(h.state()), [0, 1, 1]);
    h.state_mut().live.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn device_manager_reports_found_missing_and_not_fitted() {
    use mv_deck::protocol::module;
    let mut h = home_harness();
    h.key_press(Key::D);
    h.run_steps(2);
    h.get_by_label("Modules…").click();
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Modules);
    assert_eq!(h.state().live.devices.module_faults().count(), 0);
    start_simulator_here(&mut h);
    let idle = |s: &Shell| s.live.devices.value(5, module::CHECK) == Some(0);
    wait_for(&mut h, 4_000, idle);
    assert_eq!(
        h.state().live.devices.module_faults().count(),
        0,
        "parts decided for later are no fault"
    );
    h.run_steps(2);
    h.get_by_label("Simulate: pull a sensor").click();
    h.run_steps(2);
    h.get_by_label("Check again").click();
    wait_for(&mut h, 4_000, |s| {
        s.live.devices.module_faults().count() == 1 && idle(s)
    });
    let (m, st) = h.state().live.devices.module_faults().next().unwrap();
    assert_eq!((m.name, st), ("VL53L0X distance", module::status::MISSING));
    // Escape leaves even while a control has the focus.
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_ne!(h.state().app.view, View::Modules);
    h.state_mut().live.stop();
}

#[test]
fn the_pad_reaches_and_presses_a_control_without_touch() {
    let mut h = home_harness();
    h.key_press(Key::Num8);
    h.run_steps(2);
    for view in [Key::Num7, Key::Num9, Key::M, Key::D, Key::Num6, Key::Num4] {
        h.key_press(view);
        h.run_steps(2);
        let at = h.state().app.view;
        // Enter only enters: nothing is pressed yet.
        h.key_press(Key::Enter);
        h.run_steps(3);
        assert!(
            h.ctx.memory(|m| m.focused().is_some()),
            "no control takes the pad in {at:?}"
        );
        assert_eq!(h.state().app.view, at);
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert_eq!(h.state().app.view, View::Home, "one press leaves {at:?}");
    }
    h.key_press(Key::D);
    h.run_steps(2);
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    // From "Run again" down and right to the two buttons at the bottom.
    for _ in 0..4 {
        if h.get_by_label("Bluetooth…").is_focused() {
            break;
        }
        h.key_press(Key::ArrowDown);
        h.run_steps(3);
        h.key_press(Key::ArrowRight);
        h.run_steps(3);
    }
    assert!(h.get_by_label("Bluetooth…").is_focused());
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().app.view, View::Bluetooth);
}

/// The terminal on its simulated line: found speed, decoded frames, and
/// nothing on it presented as coming from a port.
#[test]
fn terminal_finds_the_speed_and_decodes_the_simulated_line() {
    let mut h = home_harness();
    h.key_press(Key::T);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Terminal);
    on_screen(&h, "Open port");
    h.get_by_label("Modbus").click();
    h.run_steps(2);
    h.get_by_label("Slower").click();
    h.run_steps(2);
    assert_eq!(h.state().terminal.baud(), 4_800);
    h.get_by_label("Find the speed").click();
    h.run_steps(2);
    wait_for(&mut h, 6_000, |s| s.terminal.term.good >= 2);
    assert_eq!(h.state().terminal.baud(), 9_600);
    assert!(!h.state().terminal.is_hardware());
    h.get_by_label("NMEA").click();
    h.run_steps(2);
    wait_for(&mut h, 6_000, |s| s.terminal.term.fix.valid);
    // Typed keys stay in the field: no shortcut leaves the application.
    h.state_mut().terminal.input = "go".into();
    h.get_by_label("Send").click();
    h.run_steps(2);
    let s = h.state();
    assert_eq!(s.app.view, View::Terminal);
    assert!(s.terminal.term.csv().contains("sent,67 6F 0D 0A"));
    on_screen(&h, "Close");
    h.get_by_label("Close").click();
    h.run_steps(2);
    assert!(!h.state().terminal.running());
}

#[test]
fn can_finds_the_bit_rate_and_lists_what_it_hears() {
    use mv_deck::protocol::field::can as c;
    let mut h = home_harness();
    h.key_press(Key::K);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Can);
    start_simulator_here(&mut h);
    let get = |s: &Shell, f| s.live.devices.value(6, f);
    wait_for(&mut h, 2_000, |s| get(s, c::LISTEN) == Some(0));
    assert_eq!(h.state().live.devices.can.total, 0, "off until asked");
    // One step down is a wrong rate: errors, and no frame is made up.
    h.get_by_label("Slower").click();
    wait_for(&mut h, 2_000, |s| get(s, c::BIT_RATE) == Some(5));
    h.run_steps(2);
    h.get_by_label("Listen").click();
    wait_for(&mut h, 3_000, |s| get(s, c::ERRORS).unwrap_or(0) > 0);
    assert_eq!(h.state().live.devices.can.total, 0);
    h.run_steps(2);
    h.get_by_label("Find the bit rate").click();
    wait_for(&mut h, 4_000, |s| {
        s.can.search.is_none() && s.can.message.is_some()
    });
    assert_eq!(
        h.state().can.message.as_deref(),
        Some("The bus runs at 500 kbit/s.")
    );
    wait_for(&mut h, 3_000, |s| s.live.devices.can.rows().len() == 8);
    h.run_steps(2);
    h.get_by_label("Stop").click();
    wait_for(&mut h, 2_000, |s| get(s, c::LISTEN) == Some(0));
    h.run_steps(2);
    h.get_by_label("Clear").click();
    h.run_steps(2);
    assert_eq!(h.state().live.devices.can.total, 0);
    h.state_mut().live.stop();
}
#[test]
fn radio_listens_scans_and_never_starts_by_itself() {
    use mv_deck::protocol::field::{radio as f, radio_mode as mode};
    use mv_deck::protocol::radio::Radio;
    let mut h = home_harness();
    h.key_press(Key::L);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Radio);
    start_simulator_here(&mut h);
    let get = |s: &Shell, x| s.live.devices.value(s.radio.tab.subsystem(), x);
    let log = |s: &Shell| s.live.devices.radios[s.radio.tab as usize].clone();
    wait_for(&mut h, 3_000, |s| {
        Radio::ALL
            .iter()
            .all(|r| s.live.devices.value(r.subsystem(), f::MODE) == Some(mode::OFF))
    });
    assert_eq!(log(h.state()).total, 0, "off until asked");
    h.run_steps(2);
    h.get_by_label("Listen").click();
    wait_for(&mut h, 8_000, |s| log(s).total >= 1);
    h.run_steps(2);
    // A packet opens in full, and closes again.
    let text = log(h.state()).packets[0].text().unwrap();
    h.get_by_label(&text).click();
    h.run_steps(2);
    assert_eq!(h.state().radio.selected, Some(0));
    h.get_by_label("Export CSV").click();
    h.run_steps(2);
    h.get_by_label("Stop").click();
    wait_for(&mut h, 2_000, |s| get(s, f::MODE) == Some(mode::OFF));
    // Another radio: scan, then touch the strongest point to listen there.
    h.get_by_label("nRF24").click();
    h.run_steps(2);
    h.get_by_label("Next setting").click();
    wait_for(&mut h, 2_000, |s| get(s, f::PRESET) == Some(1));
    h.get_by_label("Higher frequency").click();
    wait_for(&mut h, 2_000, |s| get(s, f::FREQUENCY) == Some(2_477_000));
    h.run_steps(2);
    h.get_by_label("Scan").click();
    wait_for(&mut h, 4_000, |s| {
        log(s)
            .scan
            .is_some_and(|c| c.values.iter().all(Option::is_some))
    });
    h.run_steps(2);
    on_screen(&h, "Band");
    let band = h.get_by_label("Band").rect();
    let x = band.left() + band.width() * 76.5 / 126.0;
    let at = egui::pos2(x, band.center().y);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    wait_for(&mut h, 3_000, |s| get(s, f::MODE) == Some(mode::LISTEN));
    assert_eq!(get(h.state(), f::FREQUENCY), Some(2_476_000));
    h.run_steps(2);
    h.get_by_label("Clear").click();
    h.run_steps(2);
    assert!(log(h.state()).scan.is_none());
    h.state_mut().live.stop();
}

#[test]
fn a_packet_is_sent_only_after_two_presses_and_the_power_starts_low() {
    use mv_deck::protocol::field::radio as f;
    let mut h = home_harness();
    h.key_press(Key::L);
    h.run_steps(2);
    start_simulator_here(&mut h);
    let get = |s: &Shell, x| s.live.devices.value(s.radio.tab.subsystem(), x);
    wait_for(&mut h, 3_000, |s| get(s, f::ARMED) == Some(0));
    h.run_steps(2);
    h.get_by_label("Transmit").click();
    h.run_steps(2);
    on_screen(&h, "2 dBm · 1.6 mW");
    h.get_by_label("More power").click();
    wait_for(&mut h, 2_000, |s| get(s, f::POWER_PERCENT) == Some(2));
    h.run_steps(2);
    on_screen(&h, "5 dBm · 3.2 mW");
    assert!(h.query_by_label("Send").is_none(), "off at first");
    h.get_by_label("Switch transmitter on…").click();
    h.run_steps(2);
    assert_eq!(get(h.state(), f::ARMED), Some(0), "one press is not enough");
    h.get_by_label("Yes, on").click();
    wait_for(&mut h, 2_000, |s| get(s, f::ARMED) == Some(1));
    h.run_steps(2);
    h.get_by_label("Send").click();
    let log = |s: &Shell| s.live.devices.radios[0].clone();
    wait_for(&mut h, 3_000, |s| log(s).sent == 1);
    assert_eq!(
        log(h.state()).packets[0].text().as_deref(),
        Some("MV-DECK 1")
    );
    h.run_steps(2);
    h.get_by_label("MV-DECK 1").click();
    h.run_steps(2);
    // Into a band that needs a licence: warned, and asked twice.
    h.get_by_label("868.1 MHz").click();
    h.run_steps(2);
    for c in ["9", "1", "5"] {
        h.get_by_label(c).click();
        h.run_steps(2);
    }
    h.get_by_label("Take it").click();
    wait_for(&mut h, 2_000, |s| get(s, f::FREQUENCY) == Some(915_000));
    h.run_steps(2);
    let notice = h.state().app.notice.clone().unwrap().text;
    assert_eq!(notice, "BAND NOT PERMITTED");
    assert!(h.query_by_label("Send").is_none());
    h.get_by_label("Allow it…").click();
    h.run_steps(2);
    assert_eq!(get(h.state(), f::ARMED), Some(1));
    h.get_by_label("Yes, allow").click();
    wait_for(&mut h, 2_000, |s| get(s, f::ARMED) == Some(2));
    h.run_steps(2);
    h.get_by_label("Send").click();
    wait_for(&mut h, 3_000, |s| log(s).sent == 2);
    h.get_by_label("Higher frequency").click();
    wait_for(&mut h, 2_000, |s| get(s, f::ARMED) == Some(1));
    // Closing the panel switches the transmitter off.
    h.get_by_label("Transmit").click();
    wait_for(&mut h, 2_000, |s| get(s, f::ARMED) == Some(0));
    h.state_mut().live.stop();
}

#[test]
fn any_frequency_of_the_generator_can_be_typed() {
    use mv_deck::protocol::{field::rf, subsystem::RF_GENERATOR as SUB};
    let mut h = home_harness();
    h.state_mut().app.view = View::Rf;
    h.run_steps(2);
    start_simulator_here(&mut h);
    let khz = |s: &Shell| s.live.devices.value(SUB, rf::FREQUENCY);
    wait_for(&mut h, 3_000, |s| khz(s).is_some());
    h.run_steps(2);
    let keys = |h: &mut Harness<'_, Shell>, text: &str| {
        for c in text.chars() {
            h.get_by_label(&c.to_string()).click();
            h.run_steps(2);
        }
    };
    h.get_by_label("Type it…").click();
    h.run_steps(2);
    keys(&mut h, "20");
    h.get_by_label("Take it").click();
    h.run_steps(2);
    assert!(h.state().rf.typed.is_some(), "below the reported range");
    keys(&mut h, "05.125");
    h.get_by_label("Take it").click();
    h.run_steps(2);
    h.get_by_label("Apply frequency").click();
    wait_for(&mut h, 2_000, |s| khz(s) == Some(2_005_125));
    h.state_mut().live.stop();
}

/// How long the interface is content to wait before the next frame.
fn next_frame_ms(h: &Harness<'_, Shell>) -> u128 {
    h.output().viewport_output[&egui::ViewportId::ROOT]
        .repaint_delay
        .as_millis()
}

/// Received data must not redraw the screen by itself, and the launcher's
/// animation must end: both cost battery for nothing.
#[test]
fn the_screen_is_drawn_no_more_often_than_needed() {
    let mut h = home_harness();
    h.run_steps(4);
    assert!(next_frame_ms(&h) <= 50, "the dust drifts at first");
    h.run_steps(200);
    assert!(next_frame_ms(&h) > 1_000, "left alone, it rests");
    h.key_press(Key::ArrowDown);
    h.run_steps(4);
    assert!(next_frame_ms(&h) <= 50, "a key wakes it");
    h.state_mut().live.log_root = None;
    h.state_mut().start_simulation();
    h.state_mut().app.apply(Action::Show(View::Settings));
    wait_for(&mut h, 3_000, |s| {
        s.live.devices.requests.accepted >= 2 && !s.live.urgent()
    });
    h.run_steps(8);
    assert!(!h.state().live.urgent());
    assert_eq!(next_frame_ms(&h), 250, "four a second beside a link");
    h.state_mut().app.apply(Action::Show(View::Live));
    h.run_steps(8);
    assert_eq!(next_frame_ms(&h), 50, "charts move at 20 a second");
    // On battery, a screen that nobody touches for two minutes is calmer.
    wait_for(&mut h, 5_000, |s| s.power.shown.is_some());
    h.key_press(Key::I);
    h.key_press(Key::Escape);
    h.run_steps(4);
    assert_eq!(h.state().app.view, View::Live);
    assert_eq!(next_frame_ms(&h), 50, "just touched");
    let begun = h.ctx.input(|i| i.time);
    while h.ctx.input(|i| i.time) < begun + 125.0 {
        h.run_steps(1);
    }
    assert_eq!(next_frame_ms(&h), 250);
    h.state_mut().saver.on = false;
    h.run_steps(2);
    assert_eq!(next_frame_ms(&h), 50, "only when it may save");
    h.state_mut().live.stop();
}

/// Drains the simulated battery until the panel appears.
fn empty_battery(h: &mut Harness<'_, Shell>) {
    use mv_deck::battery::State;
    h.state_mut().live.log_root = None;
    h.state_mut().start_simulation();
    wait_for(h, 3_000, |s| s.power.state() == State::Good);
    h.state_mut().app.apply(Action::Show(View::Supply));
    let live = &mut h.state_mut().live;
    live.command(crate::model::LiveCommand::Battery);
    wait_for(h, 25_000, |s| {
        matches!(s.power.state(), State::Countdown { .. })
    });
    h.run_steps(2);
}

#[test]
fn an_empty_battery_asks_first_and_a_simulated_one_switches_nothing_off() {
    use crate::power::Off;
    let mut h = home_harness();
    h.state_mut().power.deck = true;
    h.state_mut().power.shutdown = Box::new(|| panic!("a simulated battery"));
    empty_battery(&mut h);
    h.get_by_label("Battery almost empty");
    on_screen(&h, "Shut down now");
    // The keys and the pad stay in the panel.
    h.key_press(egui::Key::T);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Supply);
    h.key_press(egui::Key::ArrowUp);
    h.run_steps(2);
    assert!(h.state().power.asks());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!h.state().power.asks(), "put off");
    h.state_mut().power.dismiss();
    wait_for(&mut h, 20_000, |s| s.power.asks());
    h.run_steps(2);
    h.get_by_label("Shut down now").click();
    h.run_steps(2);
    assert_eq!(h.state().power.off, Some(Off::NotHere { simulated: true }));
    h.get_by_label("Close").click();
    h.run_steps(2);
    assert_eq!(h.state().power.off, None);
    h.state_mut().live.stop();
}

#[test]
fn fm_radio_plays_searches_and_remembers_its_stations() {
    let file = std::env::temp_dir().join(format!("mv-deck-fm-{}.conf", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let mut h = home_harness();
    h.state_mut().use_settings_file(Some(file.clone()), None);
    h.key_press(Key::F);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Fm);
    assert!(!h.state().fm.on(), "silent until asked");
    on_screen(&h, "95.6 MHz");
    h.get_by_label("Listen").click();
    wait_for(&mut h, 8_000, |s| s.fm.status.quality.is_some());
    h.run_steps(2);
    let word = crate::ui::fm::reception(&h.state().fm).0;
    assert_eq!(word, "GOOD RECEPTION");
    h.get_by_label("Keep 95.6").click();
    h.run_steps(2);
    on_screen(&h, "Forget 95.6");
    h.get_by_label("Search up").click();
    wait_for(&mut h, 20_000, |s| {
        s.fm.khz == 98_500 && !s.fm.status.seeking
    });
    // The dial of the deck tunes, and only here.
    h.state_mut().app.apply(Action::Show(View::Home));
    h.run_steps(2);
    assert!(h.state().fm.on(), "it plays on behind another view");
    h.key_press(Key::F);
    h.run_steps(2);
    h.key_press(Key::CloseBracket);
    h.run_steps(2);
    wait_for(&mut h, 2_000, |s| s.fm.khz == 98_600);
    h.run_steps(2);
    h.get_by_label("Louder").click();
    h.run_steps(2);
    on_screen(&h, "55 %");
    h.get_by_label("Stop").click();
    h.run_steps(2);
    assert!(!h.state().fm.on());
    let (kept, notes) = crate::settings::Settings::load(&file);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!((kept.fm_khz, kept.fm_volume), (98_600, 11));
    assert_eq!(kept.fm_favourites, [95_600]);
    let _ = std::fs::remove_file(&file);
}

#[test]
fn the_timeline_joins_every_source_on_one_axis() {
    use mv_deck::timeline::Lane;
    let data = std::env::temp_dir().join(format!("mv-deck-timeline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let mut h = home_harness();
    h.state_mut().prefs.settings.captures_dir = Some(data.clone());
    h.key_press(Key::E);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Timeline);
    on_screen(&h, "Start simulator");
    start_simulator_here(&mut h);
    wait_for(&mut h, 5_000, |s| s.live.recorder.reports.len() > 5);
    // A serial line opened later has a clock of its own.
    h.state_mut().terminal.start();
    wait_for(&mut h, 5_000, |s| s.terminal.term.lines.len() > 2);
    h.state_mut()
        .live
        .command(crate::model::LiveCommand::TripProtection);
    wait_for(&mut h, 5_000, |s| {
        s.live.devices.value(
            mv_deck::protocol::subsystem::DC_SUPPLY,
            mv_deck::protocol::field::dc::PROTECTION,
        ) > Some(0)
    });
    h.run_steps(2);
    let (now, trip, line) = {
        let (tl, now) = h.state().timeline_data();
        let trip = tl
            .step(now + 1, false, Some(Lane::Controller), true)
            .unwrap();
        let line = tl.step(now + 1, false, Some(Lane::Serial), false).unwrap();
        (now, trip.t_us, line.t_us)
    };
    assert!((now - trip).abs() < 3_000_000 && (now - line).abs() < 3_000_000);
    on_screen(&h, "LATEST");
    // Stepping back over the problems reaches the trip and stops the chart.
    for _ in 0..40 {
        if h.state().timeline.at == Some(trip) {
            break;
        }
        h.get_by_label("Previous problem").click();
        h.run_steps(2);
    }
    assert_eq!(h.state().timeline.at, Some(trip));
    assert!(h.state().timeline.end.is_some());
    assert!(h
        .query_by_label_contains("DC supply protection: over-current")
        .is_some());
    // A tap in a lane takes its nearest event, and stepping stays in it.
    let plot = on_screen(&h, "Timeline chart");
    click_at(&mut h, pos2(plot.right() - 40.0, plot.top() + 122.0 + 40.0));
    assert_eq!(h.state().timeline.lane, Some(Lane::Reports));
    let before = h.state().timeline.at.unwrap();
    h.get_by_label("Previous event").click();
    h.run_steps(2);
    let after = h.state().timeline.at.unwrap();
    assert!(after < before);
    {
        let (tl, _) = h.state().timeline_data();
        assert_eq!(
            tl.nearest(Lane::Reports, after, after, after).unwrap().t_us,
            after
        );
    }
    // The dial moves the moment; Follow goes back to the present.
    h.key_press(Key::OpenBracket);
    h.run_steps(2);
    assert_eq!(h.state().timeline.at, Some(after - 300_000));
    h.get_by_label("Longer time").click();
    h.run_steps(2);
    on_screen(&h, "1 min");
    h.get_by_label("Follow").click();
    h.run_steps(2);
    assert_eq!(h.state().timeline.end, None);
    h.get_by_label("Other trace").click();
    h.run_steps(2);
    assert_ne!(h.state().timeline.trace, mv_deck::timeline::Trace::Supply);
    h.get_by_label("Saving").click();
    h.run_steps(2);
    on_screen(&h, "Export CSV");
    h.get_by_label("Export CSV").click();
    h.run_steps(2);
    let file = std::fs::read_dir(data.join("timeline"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    let csv = std::fs::read_to_string(file.path()).unwrap();
    assert!(csv.contains(",CONTROLLER,simulated,DC supply protection,\"over-current\""));
    assert!(csv.contains(",SERIAL,simulated,Received,"));
    assert!(!csv.contains(",hardware,"));
    // What was kept stays after both have stopped.
    h.state_mut().live.stop();
    h.state_mut().terminal.stop();
    h.run_steps(2);
    let (tl, now) = h.state().timeline_data();
    assert_eq!(tl.range().unwrap().1, now);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn the_seconds_around_an_event_are_saved_on_any_screen() {
    use crate::model::LiveCommand::{Toggle, TripProtection};
    use mv_deck::events::Watch;
    let data = std::env::temp_dir().join(format!("mv-deck-event-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let mut h = home_harness();
    h.state_mut().prefs.settings.captures_dir = Some(data.clone());
    h.key_press(Key::E);
    h.run_steps(2);
    start_simulator_here(&mut h);
    wait_for(&mut h, 5_000, |s| s.live.recorder.reports.len() > 5);
    // The protection is watched from the start; the panel says so.
    h.get_by_label("Saving").click();
    h.run_steps(2);
    on_screen(&h, "Waiting for an event");
    h.get_by_label("5 s").click();
    h.run_steps(2);
    assert_eq!(h.state().prefs.settings.event_seconds, 5);
    h.state_mut().live.command(TripProtection);
    wait_for(&mut h, 5_000, |s| s.events.catcher.waiting().is_some());
    h.run_steps(2);
    assert!(h
        .query_by_label_contains("DC supply protection: over-current. The file is written in")
        .is_some());
    // The person goes elsewhere and the file is written all the same.
    h.state_mut().app.apply(Action::Show(View::Home));
    wait_for(&mut h, 9_000, |s| s.events.saved == 1);
    let e = h.state().events.done[0].clone();
    let path = e.result.unwrap();
    assert_eq!(path.parent().unwrap(), data.join("events"));
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.starts_with("simulated-"), "{name}");
    assert!(name.ends_with("-dc-supply-protection-over-current.csv"));
    assert!(crate::bench::unix_now() - e.unix_s < 10);
    let csv = std::fs::read_to_string(&path).unwrap();
    let times: Vec<f64> = csv
        .lines()
        .skip(1)
        .map(|l| l.split(',').next().unwrap().parse().unwrap())
        .collect();
    let (first, last) = (times[0], *times.last().unwrap());
    assert!((-5.0..0.0).contains(&first), "{first}");
    assert!((4.5..=5.0).contains(&last), "{last}");
    assert!(csv.contains("\n0.000000,EVENT,simulated,DC supply protection,\"over-current\"\n"));
    assert!(csv.contains(",READING,simulated,Supply voltage,"));
    // Stopping the source does not lose an event that still waits.
    let clear = mv_deck::protocol::field::dc::PROTECTION;
    let sub = mv_deck::protocol::subsystem::DC_SUPPLY;
    h.state_mut().live.set(sub, clear, 0, "clear").unwrap();
    wait_for(&mut h, 5_000, |s| {
        s.live.devices.value(sub, clear) == Some(0)
    });
    h.state_mut().live.command(TripProtection);
    wait_for(&mut h, 5_000, |s| s.events.catcher.waiting().is_some());
    let ctx = h.ctx.clone();
    h.state_mut().act(&ctx, Action::Live(Toggle));
    wait_for(&mut h, 3_000, |s| s.events.saved == 2);
    // Switched off, nothing more is written.
    h.state_mut().app.apply(Action::Show(View::Timeline));
    h.run_steps(2);
    assert!(h.query_by_label_contains(&name).is_some());
    h.get_by_label("Off").click();
    h.run_steps(2);
    assert_eq!(h.state().prefs.settings.event_watch, Watch::Off);
    assert!(h.query_by_label("Waiting for an event").is_none());
    // A key of the chart brings the chart back.
    h.get_by_label("Previous event").click();
    h.run_steps(2);
    on_screen(&h, "Timeline chart");
    let _ = std::fs::remove_dir_all(&data);
}

/// A captures folder with one of each kind, and a pretended memory stick.
fn fill_files(h: &mut Harness<'static, Shell>, name: &str) -> std::path::PathBuf {
    use crate::files::Place;
    let data = std::env::temp_dir().join(format!("mv-deck-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let (cap, stick) = (data.join("captures"), data.join("stick"));
    let s = cap.join("sessions").join("simulated-5");
    std::fs::create_dir_all(&s).unwrap();
    std::fs::create_dir_all(&stick).unwrap();
    std::fs::write(s.join("link-0000.bin"), [0; 10]).unwrap();
    std::fs::write(cap.join("dip.csv"), mv_deck::DEMO_CSV).unwrap();
    std::fs::write(cap.join("table.csv"), "t_s,lane\n0,CAN\n").unwrap();
    h.state_mut().prefs.settings.captures_dir = Some(cap.clone());
    let place = |root: std::path::PathBuf, name: &str| Place {
        name: name.into(),
        root,
        space: Some((3 << 30, 8 << 30)),
        writable: true,
    };
    let all = vec![place(cap, ""), place(stick, "MY STICK")];
    h.state_mut().files.probe = std::sync::Arc::new(move |_| all.clone());
    data
}

#[test]
fn files_are_looked_at_copied_renamed_and_deleted() {
    let mut h = home_harness();
    let data = fill_files(&mut h, "files-ui");
    let cap = data.join("captures");
    h.key_press(Key::A);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Files);
    wait_for(&mut h, 3_000, |s| s.files.places.len() == 2);
    on_screen(&h, "3.0 GiB free of 8.0 GiB");
    // Nothing selected: the whole folder can be copied, not deleted.
    on_screen(&h, "Copy to MY STICK");
    assert!(h.query_by_label("Delete…").is_none());
    h.get_by_label("File: table.csv").click();
    h.run_steps(2);
    on_screen(&h, "15 B");
    assert!(h.query_by_label("Open in Replay").is_none());
    h.get_by_label("Copy to MY STICK").click();
    h.run_steps(2);
    wait_for(&mut h, 3_000, |s| s.files.job.is_none());
    assert!(data.join("stick/MV-DECK/table.csv").is_file());
    // A new name, typed.
    h.get_by_label("Rename").click();
    h.run_steps(3);
    on_screen(&h, "New name");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("first try".into()));
    h.run_steps(2);
    h.get_by_label("Save name").click();
    h.run_steps(2);
    assert!(cap.join("first try.csv").is_file() && !cap.join("table.csv").exists());
    assert_eq!(h.state().app.view, View::Files, "typing is not a shortcut");
    // Back takes the question away first; confirming deletes.
    h.get_by_label("Delete…").click();
    h.run_steps(2);
    assert_eq!(h.state().files.ask, crate::files::Ask::Delete);
    on_screen(&h, "Delete for good");
    let ctx = h.ctx.clone();
    h.state_mut().act(&ctx, Action::Back);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Files);
    assert!(cap.join("first try.csv").is_file());
    h.get_by_label("Delete…").click();
    h.run_steps(2);
    h.get_by_label("Delete for good").click();
    wait_for(&mut h, 3_000, |s| {
        s.files.job.is_none() && s.files.items.len() == 2
    });
    assert!(!cap.join("first try.csv").exists());
    // The dial marks rows; a folder opens at the second touch.
    h.key_press(Key::CloseBracket);
    h.run_steps(2);
    let first = "Folder: sessions";
    assert_eq!(h.state().files.item().unwrap().name, "sessions");
    h.get_by_label(first).click();
    h.run_steps(2);
    on_screen(&h, "Folder: simulated-5");
    h.get_by_label("Up a folder").click();
    h.run_steps(2);
    h.get_by_label("File: dip.csv").click();
    h.run_steps(2);
    h.get_by_label("Open in Replay").click();
    wait_for(&mut h, 3_000, |s| s.app.view == View::Replay);
    assert!(h.state().app.capture.source.label().contains("dip.csv"));
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_session_being_written_is_not_deleted() {
    let mut h = home_harness();
    let data = fill_files(&mut h, "files-busy");
    let sessions = data.join("captures").join("sessions");
    std::fs::remove_dir_all(sessions.join("simulated-5")).unwrap();
    h.state_mut().live.log_root = Some(sessions.clone());
    h.state_mut().start_simulation();
    wait_for(&mut h, 5_000, |s| {
        s.live.log_status().is_some_and(|l| l.1 > 0)
    });
    h.state_mut().app.apply(Action::Show(View::Files));
    h.run_steps(3);
    h.get_by_label("Folder: sessions").click();
    h.run_steps(2);
    assert!(h.query_by_label("Delete…").is_none());
    h.get_by_label("Open").click();
    h.run_steps(2);
    h.key_press(Key::CloseBracket);
    h.run_steps(2);
    on_screen(&h, "Play again");
    assert!(h.query_by_label("Delete…").is_none());
    // Playing it back stops the source, and then it can be deleted.
    h.get_by_label("Play again").click();
    h.run_steps(2);
    assert!(h.state().live.source.is_recording());
    h.state_mut().app.apply(Action::Show(View::Files));
    h.run_steps(3);
    on_screen(&h, "Delete…");
    let _ = std::fs::remove_dir_all(&data);
}

fn job_notes(h: &Harness<'static, Shell>) -> Vec<String> {
    let r = h.state().jobs.record.clone().unwrap().unwrap();
    r.notes.into_iter().map(|n| n.text).collect()
}

#[test]
fn a_job_collects_what_is_saved_and_notes() {
    let mut h = home_harness();
    let data = std::env::temp_dir().join(format!("mv-deck-jobs-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let cap = data.join("captures");
    h.state_mut().prefs.settings.captures_dir = Some(cap.clone());
    h.state_mut().live.log_root = Some(cap.join("sessions"));
    h.key_press(Key::J);
    h.run_steps(2);
    assert!(h.state().jobs.list.is_empty());
    // No keyboard is needed: the date is a name.
    h.get_by_label("New job").click();
    h.run_steps(2);
    assert!(!cap.exists(), "asking makes nothing");
    h.state_mut().jobs.naming = Some("amp hums".into());
    h.run_steps(2);
    h.get_by_label("Create and open").click();
    h.run_steps(2);
    let job = cap.join("jobs").join("amp hums");
    assert_eq!(h.state().save_root(), job);
    // A note, typed and sent with Enter; letters are not shortcuts here.
    h.get_by_label("Note text").click();
    h.run_steps(2);
    h.event(egui::Event::Text("fuse is open".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Jobs);
    assert_eq!(job_notes(&h), ["fuse is open"]);
    // Without an instrument there is nothing to note.
    h.get_by_label("Note reading").click();
    h.run_steps(2);
    assert_eq!(job_notes(&h).len(), 1);
    h.state_mut().start_simulation();
    use mv_deck::protocol::{field, subsystem};
    wait_for(&mut h, 5_000, |s| {
        let d = &s.live.devices;
        d.value(subsystem::MULTIMETER, field::meter::FUNCTION)
            .is_some()
    });
    let volts = field::meter_function::DC_VOLTAGE;
    let ctx = h.ctx.clone();
    let measure = Action::Meter(crate::model::MeterCommand::Function(volts));
    h.state_mut().act(&ctx, measure);
    wait_for(&mut h, 5_000, |s| {
        s.live.log_status().is_some_and(|l| l.1 > 0) && s.readings_now().is_some()
    });
    assert!(h.state().live.log_status().unwrap().0.starts_with(&job));
    h.state_mut().app.apply(Action::Show(View::Jobs));
    h.run_steps(2);
    h.get_by_label("Note reading").click();
    h.run_steps(2);
    let note = job_notes(&h)[1].clone();
    assert!(
        note.starts_with("Multimeter") && note.contains("(simulated)"),
        "{note}"
    );
    // Touching a note takes it back; emptied, it goes away.
    h.get_by_label("Note: fuse is open").click();
    h.run_steps(2);
    assert_eq!(h.state().jobs.text, "fuse is open");
    h.state_mut().jobs.text.clear();
    h.run_steps(2);
    h.get_by_label("Remove note").click();
    h.run_steps(2);
    assert_eq!(job_notes(&h), [note]);
    // The open job keeps its name; what is in it is shown in Files.
    h.get_by_label("Show files").click();
    h.run_steps(3);
    assert_eq!(h.state().files.dir, job);
    h.get_by_label("Up a folder").click();
    h.run_steps(2);
    assert_eq!(h.state().files.item().unwrap().name, "amp hums");
    assert!(h.query_by_label("Delete…").is_none());
    // Closed, the next session goes elsewhere and the running one stays.
    h.state_mut().app.apply(Action::Show(View::Jobs));
    h.run_steps(2);
    h.get_by_label("Close job").click();
    h.run_steps(2);
    assert_eq!(h.state().save_root(), cap);
    assert!(h.state().live.log_status().unwrap().0.starts_with(&job));
    h.state_mut().live.stop();
    h.state_mut().start_simulation();
    wait_for(&mut h, 5_000, |s| {
        s.live.log_status().is_some_and(|l| l.1 > 0)
    });
    let dir = h.state().live.log_status().unwrap().0;
    assert!(dir.starts_with(cap.join("sessions")), "{dir:?}");
    h.state_mut().live.stop();
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_job_gives_its_settings_back_without_sending() {
    use crate::model::JobsCommand as J;
    let mut h = home_harness();
    let data = std::env::temp_dir().join(format!("mv-deck-jobs-set-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let cap = data.join("captures");
    h.state_mut().prefs.settings.captures_dir = Some(cap.clone());
    h.state_mut().live.log_root = None;
    h.state_mut().start_simulation();
    wait_for(&mut h, 5_000, |s| s.live.devices.settled());
    let ctx = h.ctx.clone();
    let act = |h: &mut Harness<'static, Shell>, c| {
        h.state_mut().act(&ctx, Action::Jobs(c));
        h.run_steps(2);
    };
    h.state_mut().app.apply(Action::Show(View::Jobs));
    h.run_steps(2);
    act(&mut h, J::New);
    act(&mut h, J::Create);
    let name = h.state().prefs.settings.job.clone().unwrap();
    assert!(name.starts_with("job-20"), "{name}");
    let s = h.state_mut();
    let slow = |t: &crate::terminal::TerminalState| mv_deck::terminal::SPEEDS[t.speed];
    s.terminal.speed = mv_deck::terminal::SPEEDS
        .iter()
        .position(|x| *x == 19_200)
        .unwrap();
    s.terminal.parity = 1;
    s.drafts.dc_voltage = Some(3_300_000);
    s.drafts.frequency = Some(123_456);
    act(&mut h, J::KeepSettings);
    let s = h.state_mut();
    (s.terminal.speed, s.terminal.parity) = (0, 0);
    s.drafts = crate::ui::apps::Drafts::default();
    let sent = s.live.devices.pending.len() + s.live.devices.results.len();
    act(&mut h, J::UseSettings);
    let s = h.state();
    assert_eq!((slow(&s.terminal), s.terminal.parity), (19_200, 1));
    assert_eq!(s.drafts.dc_voltage, Some(3_300_000));
    assert_eq!(s.drafts.frequency, Some(123_456));
    let now = s.live.devices.pending.len() + s.live.devices.results.len();
    assert_eq!(now, sent, "nothing was sent");
    assert!(!s.terminal.running());
    h.state_mut().live.stop();
    // After a restart the job is still open; one that is gone is not.
    let conf = data.join("settings.conf");
    h.state().prefs.settings.save(&conf).unwrap();
    let mut again = home_harness();
    again
        .state_mut()
        .use_settings_file(Some(conf.clone()), None);
    assert_eq!(again.state().save_root(), cap.join("jobs").join(&name));
    std::fs::remove_dir_all(cap.join("jobs")).unwrap();
    let mut gone = home_harness();
    gone.state_mut().use_settings_file(Some(conf), None);
    assert_eq!(gone.state().save_root(), cap);
    assert_eq!(gone.state().prefs.notes.len(), 1);
    let _ = std::fs::remove_dir_all(&data);
}

fn explained(h: &mut Harness<'static, Shell>) -> Vec<crate::ui::explain::Seen> {
    h.run_steps(3);
    h.ctx
        .with_plugin(|w: &mut crate::ui::explain::Watch| w.seen.clone())
        .unwrap()
}

#[test]
fn every_control_in_every_state_has_an_explanation() {
    use crate::model::{
        BluetoothCommand, CanCommand as C, DeviceCommand as D, FmCommand as F, LiveCommand as L,
        MeterCommand as M, RadioCommand as R, RfCommand as G, RfMeasure, RfTab,
        TerminalCommand as T,
    };
    use crate::ui::explain::{find, Watch};
    use mv_deck::protocol::subsystem::{DC_SUPPLY, GENERATOR};
    let mut h = home_harness();
    h.ctx.add_plugin(Watch {
        on: true,
        ..Watch::default()
    });
    let mut unknown = Vec::new();
    let mut used = std::collections::HashSet::new();
    let mut check = |h: &mut Harness<'static, Shell>, view: View, actions: &[Action]| {
        h.state_mut().app.apply(Action::Show(view));
        h.run_steps(2);
        let ctx = h.ctx.clone();
        for a in actions {
            h.state_mut().act(&ctx, *a);
        }
        for s in explained(h) {
            let tile = crate::model::TILES
                .iter()
                .any(|v| crate::ui::home::tile_title(*v) == s.label);
            match find(view, &s.label) {
                _ if view == View::Home && tile => {}
                None => unknown.push(format!("{view:?}: {:?}", s.label)),
                Some(x) => {
                    // A text for anything must not hide a missing one.
                    let any = x.name == "{}" && s.label.parse::<f64>().is_err();
                    if any && !(view == View::Radio && s.label.contains("node")) {
                        unknown.push(format!("{view:?}: {:?} by {{}}", s.label));
                    }
                    used.insert(x.name);
                }
            }
        }
    };
    for v in View::EVERY {
        check(&mut h, v, &[]);
    }
    h.state_mut().start_simulation();
    wait_for(&mut h, 3_000, |s| s.live.recorder.reports.len() > 15);
    for v in View::EVERY {
        check(&mut h, v, &[]);
    }
    let dev = Action::Device;
    let answer = || std::thread::sleep(std::time::Duration::from_millis(400));
    {
        use crate::model::LockCommand as Pc;
        let dir = temp_settings("lock-explained");
        h.state_mut().lock.rounds = Some(2);
        assert!(h.state_mut().lock.open(Some(dir.join("lock.conf"))));
        check(&mut h, View::Lock, &[]);
        h.state_mut().lock_command(Pc::Set);
        for _ in 0..2 {
            for c in "4711".chars() {
                h.state_mut().lock_command(Pc::Key(c));
            }
            h.state_mut().lock_command(Pc::Enter);
        }
        assert!(h.state().lock.is_set());
        check(&mut h, View::Lock, &[]);
        assert!(h.state_mut().lock.open(None));
        let _ = std::fs::remove_dir_all(&dir);
        let book = Action::CalBook(crate::model::CalBookCommand::Example(true));
        check(&mut h, View::CalBook, &[book]);
        use crate::model::UpdateCommand as Uc;
        use mv_deck::update::Kind::Sensor;
        let update = Action::Update;
        let image = mv_deck::update::practice([0, 0, 1], 900);
        let image = mv_deck::update::Image::read(image).unwrap();
        let old = crate::update::Found { path: None, image };
        h.state_mut().updates.shelf.good.push(old);
        check(&mut h, View::Update, &[]);
        check(&mut h, View::Update, &[update(Uc::Ask(Sensor))]);
        check(&mut h, View::Update, &[update(Uc::Install(Sensor))]);
        check(&mut h, View::Update, &[update(Uc::Stop)]);
        check(&mut h, View::Screen, &[]);
        check(&mut h, View::Lights, &[]);
        use crate::model::CameraCommand as Mc;
        let camera = Action::Camera;
        check(&mut h, View::Camera, &[]);
        check(&mut h, View::Camera, &[camera(Mc::Example(true))]);
        check(&mut h, View::Camera, &[camera(Mc::Hold)]);
        let one = crate::camera::Found {
            name: "Cam".into(),
            device: "/dev/video0".into(),
        };
        check(&mut h, View::Camera, &[camera(Mc::Example(false))]);
        h.state_mut().camera.found = vec![one.clone(), one];
        check(&mut h, View::Camera, &[]);
        use crate::model::WifiCommand as Wc;
        let wifi = Action::Wifi;
        check(&mut h, View::Wifi, &[wifi(Wc::Example(true))]);
        let high = Wc::Band(mv_deck::wifi::Band::High);
        check(&mut h, View::Wifi, &[wifi(Wc::Choose(0)), wifi(high)]);
        use crate::model::LinkCommand as Lc;
        let gps = Action::Gps(crate::model::GpsCommand::Toggle);
        check(&mut h, View::LinkTest, &[Action::Link(Lc::Toggle), gps]);
        check(&mut h, View::LinkTest, &[Action::Link(Lc::Toggle), gps]);
        use crate::model::CurveCommand as Cc;
        let curve = Action::Curve;
        check(&mut h, View::Curve, &[curve(Cc::Arm)]);
        check(&mut h, View::Curve, &[curve(Cc::Arm), curve(Cc::Start)]);
        h.state_mut().app.apply(Action::Show(View::Supply));
        // Until its settings are back.
        for _ in 0..6 {
            answer();
            h.run_steps(2);
        }
    }
    check(&mut h, View::Supply, &[dev(D::ArmOutput)]);
    check(&mut h, View::Supply, &[dev(D::Output(DC_SUPPLY, true))]);
    answer();
    check(&mut h, View::Supply, &[Action::Live(L::TripProtection)]);
    answer();
    check(&mut h, View::Supply, &[]);
    let saving = Action::Timeline(crate::model::TimelineCommand::Saving);
    check(&mut h, View::Timeline, &[saving]);
    check(&mut h, View::Timeline, &[saving]);
    let files = fill_files(&mut h, "files-explained");
    use crate::model::FilesCommand as Fi;
    let act = Action::Files;
    check(&mut h, View::Files, &[]);
    wait_for(&mut h, 3_000, |s| s.files.places.len() == 2);
    // Sessions folder, the capture and the table.
    check(&mut h, View::Files, &[act(Fi::Touch(0))]);
    check(&mut h, View::Files, &[act(Fi::Touch(1))]);
    check(&mut h, View::Files, &[act(Fi::Touch(2))]);
    check(&mut h, View::Files, &[act(Fi::Rename)]);
    check(&mut h, View::Files, &[act(Fi::Cancel), act(Fi::Delete)]);
    check(&mut h, View::Files, &[act(Fi::Touch(0)), act(Fi::Open)]);
    check(&mut h, View::Files, &[act(Fi::Touch(0))]);
    std::fs::write(files.join("stick").join("a.csv"), "x").unwrap();
    check(&mut h, View::Files, &[act(Fi::Place(1)), act(Fi::Touch(0))]);
    use crate::model::JobsCommand as J;
    let act = Action::Jobs;
    check(&mut h, View::Jobs, &[act(J::New)]);
    check(&mut h, View::Jobs, &[act(J::Create)]);
    h.state_mut().jobs.text = "a note".into();
    check(&mut h, View::Jobs, &[act(J::SaveNote)]);
    check(&mut h, View::Jobs, &[act(J::KeepSettings), act(J::Edit(0))]);
    h.state_mut().jobs.text.clear();
    check(&mut h, View::Jobs, &[]);
    check(&mut h, View::Jobs, &[act(J::Cancel), act(J::Close)]);
    let _ = std::fs::remove_dir_all(&files);
    check(&mut h, View::Generator, &[dev(D::Output(GENERATOR, true))]);
    answer();
    check(&mut h, View::Generator, &[]);
    use mv_deck::protocol::field::{meter, meter_function::CONTINUITY};
    let function = |s: &Shell| {
        let sub = mv_deck::protocol::subsystem::MULTIMETER;
        s.live.devices.value(sub, meter::FUNCTION)
    };
    wait_for(&mut h, 5_000, |s| function(s).is_some());
    check(
        &mut h,
        View::Meter,
        &[Action::Meter(M::Function(CONTINUITY))],
    );
    wait_for(&mut h, 5_000, |s| function(s) == Some(CONTINUITY));
    check(&mut h, View::Meter, &[]);
    check(&mut h, View::Meter, &[Action::Meter(M::Calibrate)]);
    let rf = Action::Rf;
    check(&mut h, View::Rf, &[rf(G::Type(true))]);
    let ready = [
        rf(G::Type(false)),
        rf(G::CableOnly(true)),
        rf(G::Attenuation(9)),
    ];
    check(&mut h, View::Rf, &ready);
    check(&mut h, View::Rf, &[rf(G::Arm)]);
    check(&mut h, View::Rf, &[rf(G::Output(true))]);
    answer();
    check(&mut h, View::Rf, &[]);
    check(&mut h, View::Rf, &[rf(G::Tab(RfTab::Sweep))]);
    answer();
    check(&mut h, View::Rf, &[rf(G::Tab(RfTab::Component))]);
    check(&mut h, View::Rf, &[rf(G::Measure(RfMeasure::Cable))]);
    let radio = Action::Radio;
    check(&mut h, View::Radio, &[radio(R::Mode(1))]);
    std::thread::sleep(std::time::Duration::from_millis(1_500));
    check(&mut h, View::Radio, &[radio(R::Type(true))]);
    check(&mut h, View::Radio, &[radio(R::Type(false))]);
    check(&mut h, View::Radio, &[radio(R::Panel)]);
    check(&mut h, View::Radio, &[radio(R::Arm)]);
    check(&mut h, View::Radio, &[radio(R::Transmitter(true))]);
    answer();
    check(&mut h, View::Radio, &[radio(R::Power(99))]);
    answer();
    check(&mut h, View::Radio, &[radio(R::Arm)]);
    check(&mut h, View::Radio, &[radio(R::Panel), radio(R::Mode(2))]);
    answer();
    check(&mut h, View::Radio, &[]);
    check(&mut h, View::Can, &[Action::Can(C::Find)]);
    check(&mut h, View::Terminal, &[Action::Terminal(T::Find)]);
    for _ in 0..4 {
        check(&mut h, View::Terminal, &[Action::Terminal(T::Ending)]);
    }
    let fm = Action::Fm;
    check(&mut h, View::Fm, &[fm(F::Toggle), fm(F::Keep)]);
    check(&mut h, View::Fm, &[fm(F::Toggle)]);
    use crate::model::GpsCommand;
    check(&mut h, View::Gps, &[Action::Gps(GpsCommand::Find)]);
    check(&mut h, View::Gps, &[]);
    wait_for(&mut h, 8_000, |s| s.gps.fix().is_some());
    check(&mut h, View::Gps, &[]);
    check(&mut h, View::Gps, &[Action::Gps(GpsCommand::Toggle)]);
    check(&mut h, View::Clock, &[]);
    check(&mut h, View::Battery, &[]);
    use crate::model::SurfaceCommand as Sc;
    check(&mut h, View::Surface, &[]);
    check(&mut h, View::Surface, &[Action::Surface(Sc::Hold)]);
    check(
        &mut h,
        View::Surface,
        &[
            Action::Surface(Sc::Hold),
            Action::Surface(Sc::Emissivity(-9)),
        ],
    );
    h.state_mut().prefs.settings.emissivity = 0.95;
    use crate::model::TagsCommand as Tc;
    check(&mut h, View::Tags, &[]);
    check(&mut h, View::Tags, &[Action::Tags(Tc::Toggle)]);
    for n in 1..=3 {
        wait_for(&mut h, 8_000, |s| s.live.devices.nfc.log.total >= n);
        check(&mut h, View::Tags, &[]);
    }
    wait_for(&mut h, 8_000, |s| s.tags.line.term.tags.log.total >= 1);
    check(&mut h, View::Tags, &[Action::Tags(Tc::Select(0))]);
    check(&mut h, View::Tags, &[Action::Tags(Tc::Clear)]);
    use crate::model::RemoteCommand as Rc;
    let folder = std::env::temp_dir().join(format!("mv-deck-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let before = h
        .state_mut()
        .prefs
        .settings
        .captures_dir
        .replace(folder.clone());
    let remote = Action::Remote;
    check(&mut h, View::Remote, &[]);
    check(&mut h, View::Remote, &[remote(Rc::New)]);
    check(&mut h, View::Remote, &[remote(Rc::Create)]);
    wait_for(&mut h, 8_000, |s| s.live.devices.infrared.total > 0);
    check(&mut h, View::Remote, &[]);
    check(
        &mut h,
        View::Remote,
        &[remote(Rc::Save), remote(Rc::Cancel)],
    );
    check(&mut h, View::Remote, &[remote(Rc::Remove)]);
    h.state_mut().prefs.settings.captures_dir = before;
    let _ = std::fs::remove_dir_all(&folder);
    use crate::model::OnAirCommand as O;
    let onair = Action::OnAir;
    check(&mut h, View::OnAir, &[]);
    check(&mut h, View::OnAir, &[onair(O::Type(true))]);
    check(&mut h, View::OnAir, &[onair(O::Type(false)), onair(O::Ask)]);
    check(&mut h, View::OnAir, &[onair(O::Cancel)]);
    h.state_mut().onair.song = Some("a.wav".into());
    check(&mut h, View::OnAir, &[onair(O::Microphone(false))]);
    let song = std::env::temp_dir().join(format!("mv-deck-names-{}.wav", std::process::id()));
    crate::onair::tests::wav(&song, 48_000, 1, 20.0);
    h.state_mut().onair.song = Some(song.clone());
    check(&mut h, View::OnAir, &[onair(O::Ask), onair(O::Confirm)]);
    check(&mut h, View::OnAir, &[onair(O::Stop)]);
    let _ = std::fs::remove_file(song);
    use crate::model::TiltCommand;
    check(&mut h, View::Tilt, &[]);
    // The simulated deck moves two thirds of the time, and a press gives up
    // when it does not come to rest.
    for _ in 0..3 {
        wait_for(&mut h, 20_000, |s| s.live.devices.motion.still());
        check(&mut h, View::Tilt, &[Action::Tilt(TiltCommand::From)]);
        wait_for(&mut h, 20_000, |s| !s.tilt.is_waiting());
        h.run_steps(2);
        if h.query_by_label("Measure from level").is_some() {
            break;
        }
    }
    check(&mut h, View::Tilt, &[]);
    check(&mut h, View::Spectrum, &[dev(D::PauseSpectrum)]);
    check(
        &mut h,
        View::Bluetooth,
        &[Action::Bluetooth(BluetoothCommand::Search)],
    );
    check(&mut h, View::Live, &[Action::Live(L::ToggleCable)]);
    check(&mut h, View::Replay, &[Action::TogglePlay]);
    check(&mut h, View::Replay, &[Action::ToggleFullscreen]);
    let b = Capture::demo();
    h.state_mut().app.compare = Some(b);
    check(&mut h, View::Compare, &[]);
    unknown.sort();
    unknown.dedup();
    assert!(unknown.is_empty(), "{unknown:#?}");
    // Some states need hardware or a long file. There at least the name must
    // be one that a view writes, or a misspelt one would go unnoticed.
    let views = [
        include_str!("ui/bluetooth.rs"),
        include_str!("ui/files.rs"),
        include_str!("ui/jobs.rs"),
        include_str!("ui/meter_cal.rs"),
        include_str!("ui/mod.rs"),
        include_str!("ui/radio.rs"),
        include_str!("ui/replay.rs"),
        include_str!("ui/sources.rs"),
    ];
    for x in crate::ui::explain::ENTRIES {
        // Written as numbers with a sign or a unit.
        let built = ["{} A", "−{}", "+{}"].contains(&x.name);
        let named = views.iter().any(|v| v.contains(&format!("\"{}\"", x.name)));
        assert!(used.contains(x.name) || built || named, "{:?}", x.name);
    }
}

#[test]
fn a_touch_explains_instead_of_pressing_but_off_still_works() {
    use crate::model::DeviceCommand as D;
    use mv_deck::protocol::{field, subsystem::DC_SUPPLY};
    let mut h = home_harness();
    h.state_mut().start_simulation();
    wait_for(&mut h, 3_000, |s| s.live.recorder.reports.len() > 15);
    h.state_mut().app.apply(Action::Show(View::Supply));
    h.run_steps(2);
    on_screen(&h, "Explain this screen");
    h.get_by_label("Explain this screen").click();
    h.run_steps(4);
    assert!(h.state().app.explaining);
    h.get_by_label_contains("DC supply. The adjustable power supply.");
    let output = |h: &Harness<'static, Shell>| {
        let d = &h.state().live.devices;
        (
            d.value(DC_SUPPLY, field::dc::OUTPUT),
            h.state().drafts.get(DC_SUPPLY, field::dc::VOLTAGE_SET),
        )
    };
    let before = output(&h);
    // A step key: explained, and the draft does not move.
    let at = on_screen(&h, "+1 V").center();
    click_at(&mut h, at);
    h.run_steps(2);
    h.get_by_label_contains("+1 V. Moves the new value by this much");
    assert_eq!(output(&h), before);
    // The switch: the panel moves away from it, and nothing is armed.
    let at = on_screen(&h, "Switch output on…").center();
    click_at(&mut h, at);
    h.run_steps(2);
    h.get_by_label_contains("Switch output on…. First of two presses");
    assert!(!h.state().drafts.armed());
    // Keys press nothing either; they walk between the controls.
    for k in [Key::ArrowUp, Key::Enter, Key::Space, Key::O, Key::Num1] {
        h.key_press(k);
        h.run_steps(2);
    }
    assert_eq!(h.state().app.view, View::Supply);
    assert!(!h.state().app.browser_open);
    assert_eq!(output(&h), before);
    // Switching off is never in the way of reading.
    let ctx = h.ctx.clone();
    h.state_mut().act(&ctx, Action::Device(D::ArmOutput));
    let on = Action::Device(D::Output(DC_SUPPLY, true));
    h.state_mut().act(&ctx, on);
    wait_for(&mut h, 3_000, |s| {
        s.live.devices.value(DC_SUPPLY, field::dc::OUTPUT) == Some(1)
    });
    h.run_steps(3);
    // The text stands at the top now, so the switch is in reach.
    let at = on_screen(&h, "Switch output off").center();
    click_at(&mut h, at);
    wait_for(&mut h, 3_000, |s| {
        s.live.devices.value(DC_SUPPLY, field::dc::OUTPUT) == Some(0)
    });
    assert!(h.state().app.explaining);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!h.state().app.explaining);
    assert_eq!(h.state().app.view, View::Supply, "Esc closed only the text");
    h.state_mut().live.stop();
}

#[test]
fn the_pad_reaches_every_control_and_every_text_fits() {
    use crate::ui::explain::{about, ENTRIES};
    let mut h = home_harness();
    h.state_mut().start_simulation();
    wait_for(&mut h, 3_000, |s| s.live.recorder.reports.len() > 15);
    for v in View::EVERY {
        h.state_mut().app.apply(Action::Show(v));
        h.run_steps(2);
        h.key_press(Key::I);
        h.run_steps(3);
        assert!(h.state().app.explaining, "{v:?}");
        let left = crate::ui::explain::unreachable(&explained(&mut h));
        assert!(left.is_empty(), "{v:?}: {left:?}");
        h.key_press(Key::I);
        h.run_steps(2);
        assert!(!h.state().app.explaining, "{v:?}");
    }
    h.state_mut().live.stop();
    // Three lines beside the keys of the panel, in both languages.
    let width = 1024.0 - 24.0 - 32.0 - 132.0;
    for lang in [crate::i18n::Lang::En, crate::i18n::Lang::Ro] {
        crate::i18n::set(lang);
        let texts = ENTRIES
            .iter()
            .map(|x| (crate::i18n::t(x.text), 3))
            .chain(View::EVERY.map(|v| (about(v), 2)));
        for (t, lines) in texts {
            let g = h
                .ctx
                .fonts_mut(|f| f.layout(t.to_owned(), theme::body(15.5), theme::TEXT, width));
            assert!(g.rows.len() <= lines, "{} lines: {t}", g.rows.len());
        }
        if lang == crate::i18n::Lang::Ro {
            for x in ENTRIES {
                assert_ne!(crate::i18n::t(x.text), x.text, "no Romanian text");
            }
        }
    }
    crate::i18n::set(crate::i18n::Lang::En);
}

#[test]
fn gps_shows_the_position_and_saves_the_way() {
    let dir = std::env::temp_dir().join(format!("mv-deck-gps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = home_harness();
    h.state_mut().prefs.settings.captures_dir = Some(dir.clone());
    h.key_press(Key::G);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Gps);
    assert!(!h.state().gps.active(), "closed until asked");
    on_screen(&h, "OFF");
    h.key_press(Key::Space);
    wait_for(&mut h, 8_000, |s| {
        s.gps.satellites().iter().any(|x| x.used) && s.gps.line.term.track.len() > 1
    });
    h.run_steps(2);
    on_screen(&h, "POSITION KNOWN");
    on_screen(&h, "8 used of 11 above");
    assert!(h.query_by_label_contains("MADE-UP TIME 1").is_some());
    // It goes on behind another application, which says so.
    h.state_mut().app.apply(Action::Show(View::Timeline));
    h.run_steps(2);
    let positions = |s: &Shell| {
        let mut n = 0;
        let (tl, _) = s.timeline_data();
        tl.each(mv_deck::timeline::Lane::Position, |_| n += 1);
        n
    };
    let before = positions(h.state());
    assert!(before > 1);
    wait_for(&mut h, 4_000, |s| positions(s) > before);
    h.key_press(Key::G);
    h.run_steps(2);
    h.get_by_label("Save track").click();
    h.run_steps(2);
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
    assert_eq!(files.len(), 1);
    let name = files[0].file_name().into_string().unwrap();
    assert!(
        name.starts_with("gps-simulated-") && name.ends_with(".gpx"),
        "{name}"
    );
    let text = std::fs::read_to_string(files[0].path()).unwrap();
    assert!(text.contains("simulated positions") && text.matches("<trkpt").count() > 2);
    h.get_by_label("Stop").click();
    h.run_steps(2);
    on_screen(&h, "OFF");
    assert!(h.query_by_label("POSITION KNOWN").is_none());
    h.get_by_label("Clear track").click();
    h.run_steps(2);
    assert!(h.state().gps.line.term.track.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A deck on its side is level once the person says so, and stays so after
/// a restart; a simulated one never changes that.
#[test]
#[cfg(unix)]
fn tilt_reads_a_sensor_and_keeps_what_is_level() {
    use mv_deck::protocol::capability;
    let (mut feeder, path) = pty_controller(capability::STATUS | capability::MOTION);
    let mut h = home_harness();
    h.key_press(Key::V);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Tilt);
    h.get_by_label("Start simulator");
    let s = h.state_mut();
    s.live.log_root = None;
    s.live.source = crate::live::SourceSpec::Serial {
        path,
        baud: 115_200,
    };
    s.live.start();
    wait_for(&mut h, 5_000, |s| s.live.devices.motion.still());
    h.run_steps(2);
    on_screen(&h, "TILT 90.0°");
    on_screen(&h, "STILL");
    h.get_by_label("Measure from here").click();
    h.run_steps(2);
    on_screen(&h, "ANGLE FROM THE KEPT POSITION 0.0°");
    h.get_by_label("Measure from level").click();
    h.run_steps(2);
    on_screen(&h, "TILT 90.0°");
    h.get_by_label("Set level").click();
    h.run_steps(2);
    on_screen(&h, "TILT 0.0°");
    on_screen(&h, "LEVEL");
    let kept = h.state().prefs.settings.clone();
    assert!((kept.tilt.up[0] - 1.0).abs() < 1e-3);
    let (back, _) = crate::settings::Settings::parse(&kept.to_text());
    assert!((back.tilt.up[0] - 1.0).abs() < 1e-3);
    // The feed ends, and so does the reading.
    let _ = feeder.kill();
    let _ = feeder.wait();
    wait_for(&mut h, 5_000, |s| {
        s.live.devices.motion.up(s.live.now_us()).is_none()
    });
    h.run_steps(2);
    assert!(h.query_by_label("TILT 0.0°").is_none());

    // The simulated deck: a press while it moves waits, then keeps its own
    // level.
    h.state_mut()
        .start_source(crate::live::SourceSpec::Simulator);
    wait_for(&mut h, 15_000, |s| {
        s.live.devices.motion.up(s.live.now_us()).is_some() && s.live.devices.motion.still()
    });
    h.state_mut().app.apply(Action::Show(View::Tilt));
    h.run_steps(2);
    on_screen(&h, "STILL");
    h.get_by_label("Set level").click();
    h.run_steps(2);
    on_screen(&h, "LEVEL");
    assert_eq!(h.state().prefs.settings.tilt, kept.tilt);
}

#[test]
fn the_transmitter_asks_warns_and_ends_with_the_song() {
    use mv_deck::protocol::{field::fm as f, subsystem::FM_TRANSMITTER};
    let song = std::env::temp_dir().join(format!("mv-deck-air-{}.wav", std::process::id()));
    crate::onair::tests::wav(&song, 44_100, 2, 2.0);
    let get = |s: &Shell, x| s.live.devices.value(FM_TRANSMITTER, x);
    let mut h = home_harness();
    h.state_mut().start_simulation();
    h.key_press(Key::X);
    wait_for(&mut h, 5_000, |s| get(s, f::PRESENT) == Some(1));
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::OnAir);
    on_screen(&h, "91.0 MHz");
    on_screen(&h, "ABOVE THE LICENCE-FREE LIMIT");
    h.get_by_label("0.1 MHz higher").click();
    h.get_by_label("More power").click();
    h.run_steps(2);
    wait_for(&mut h, 3_000, |s| {
        get(s, f::FREQUENCY) == Some(91_100) && get(s, f::PERCENT) == Some(2)
    });
    // Outside the band the words change.
    h.get_by_label("Type a frequency").click();
    h.run_steps(2);
    for k in ["8", "0"] {
        h.get_by_label(k).click();
        h.run_steps(1);
    }
    h.get_by_label("Take it").click();
    wait_for(&mut h, 3_000, |s| get(s, f::FREQUENCY) == Some(80_000));
    h.run_steps(2);
    on_screen(&h, "NOT ALLOWED HERE WITHOUT A LICENCE");
    // A file dropped on the window becomes the song.
    h.state_mut().load(song.clone());
    h.run_steps(2);
    assert_eq!(h.state().onair.song.as_ref(), Some(&song));
    // Space asks, and asks again; it never answers.
    h.key_press(Key::Space);
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(2);
    assert!(h.state().onair.player.is_none());
    h.get_by_label("Yes, transmit").click();
    h.run_steps(2);
    wait_for(&mut h, 3_000, |s| get(s, f::ON) == Some(1));
    h.run_steps(2);
    on_screen(&h, "ON AIR");
    // It goes on behind another screen, then ends with the song.
    h.state_mut().app.apply(Action::Show(View::Home));
    wait_for(&mut h, 6_000, |s| get(s, f::ON) == Some(0));
    assert!(h.state().onair.player.is_none());
    let note = h.state().app.notice.as_ref().unwrap().text.clone();
    assert_eq!(note, "The song has ended and the transmitter is off");
    // Stop, and a lost link, end it too.
    h.key_press(Key::X);
    for lose in [false, true] {
        h.run_steps(2);
        h.get_by_label("Transmit…").click();
        h.run_steps(2);
        h.get_by_label("Yes, transmit").click();
        wait_for(&mut h, 3_000, |s| get(s, f::ON) == Some(1));
        h.run_steps(2);
        if lose {
            h.state_mut().live.stop();
        } else {
            h.get_by_label("Stop transmitting").click();
        }
        h.run_steps(3);
        assert!(h.state().onair.player.is_none());
        wait_for(&mut h, 3_000, |s| get(s, f::ON) != Some(1) || lose);
    }
    let _ = std::fs::remove_file(song);
}

#[test]
fn the_clock_is_compared_and_set_as_a_second_begins() {
    use mv_deck::protocol::{field, field::clock_status as is, subsystem};
    let mut h = home_harness();
    h.state_mut().start_simulation();
    h.key_press(Key::W);
    let ahead = |s: &Shell| crate::clock::ahead_ms(&s.live, crate::clock::now_ms());
    wait_for(&mut h, 5_000, |s| ahead(s).is_some());
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Clock);
    // The simulated clock is seven seconds wrong and stays so by itself. The
    // first answer may be up to a second old; the next beat is not.
    let near = |d: i64, want: i64| (d - want).abs() < 400;
    wait_for(&mut h, 5_000, |s| ahead(s).is_some_and(|d| near(d, 7_000)));
    let before = ahead(h.state()).unwrap();
    assert!(near(before, 7_000), "{before}");
    h.run_steps(2);
    on_screen(&h, "This computer: 7 s behind the deck");
    on_screen(&h, "RUNS");
    // Without a receiver there is nothing to take from the satellites.
    h.get_by_label("From the satellites").click();
    h.run_steps(3);
    assert!(!h.state().clock.is_waiting());
    h.get_by_label("From this computer").click();
    h.run_steps(1);
    wait_for(&mut h, 5_000, |s| ahead(s).is_some_and(|d| near(d, 0)));
    let after = ahead(h.state()).unwrap();
    assert!(near(after, 0), "{after}");
    h.run_steps(2);
    on_screen(&h, "This computer: agrees");
    let d = &h.state().live.devices;
    let status = d.value(subsystem::CLOCK, field::clock::STATUS);
    assert_eq!(status, Some(is::RUNS));
    h.state_mut().live.stop();
    h.run_steps(2);
    assert!(h.query_by_label("This computer: agrees").is_none());
}

#[test]
fn a_remote_learns_keys_sends_them_and_keeps_them_in_its_file() {
    use mv_deck::infrared::{parse, Code, Kind, What};
    use mv_deck::protocol::{field::infrared as f, subsystem::INFRARED};
    let dir = std::env::temp_dir().join(format!("mv-deck-remote-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut h = home_harness();
    h.state_mut().prefs.settings.captures_dir = Some(dir.clone());
    h.state_mut().start_simulation();
    h.key_press(Key::Q);
    let listens = |s: &Shell| s.live.devices.value(INFRARED, f::LISTEN);
    wait_for(&mut h, 5_000, |s| listens(s) == Some(0));
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Remote);
    h.get_by_label("New remote").click();
    h.run_steps(2);
    h.get_by_label("Create").click();
    h.run_steps(2);
    // The receiver is on only while a key is being learned.
    wait_for(&mut h, 3_000, |s| listens(s) == Some(1));
    let file = dir.join("remotes").join("TV.ir");
    let keys = || parse(&std::fs::read_to_string(&file).unwrap()).unwrap().0;
    for n in 1..=2 {
        wait_for(&mut h, 8_000, |s| {
            matches!(
                &s.remote.mode,
                crate::remote::Mode::Learning { heard: Some(_), .. }
            )
        });
        h.run_steps(2);
        assert!(h.query_by_label_contains("Heard: NEC 04 1").is_some());
        h.get_by_label("Save key").click();
        h.run_steps(2);
        assert_eq!(keys().len(), n);
    }
    let names: Vec<_> = keys().iter().map(|k| k.name.clone()).collect();
    assert_eq!(names, ["Power", "Vol_up"]);
    assert_eq!(
        keys()[0].what,
        What::Code(Code::new(Kind::Nec, 0x04, 0x10).unwrap())
    );
    h.get_by_label("Done").click();
    h.run_steps(2);
    wait_for(&mut h, 3_000, |s| listens(s) == Some(0));
    let sent = |s: &Shell| s.live.devices.requests.accepted;
    let before = sent(h.state());
    h.get_by_label("Key Volume +").click();
    h.run_steps(2);
    // The signal takes two requests.
    wait_for(&mut h, 3_000, |s| sent(s) >= before + 2);
    assert_eq!(h.state().live.devices.requests.refused, 0);
    h.run_steps(2);
    assert!(h
        .query_by_label_contains("Sent: Volume + · NEC 04")
        .is_some());
    // A file from elsewhere, with a key of a kind not known here.
    let other = dir.join("Fan.ir");
    let text = "Filetype: IR signals file\nVersion: 1\n#\nname: Speed\ntype: raw\nfrequency: 38000\nduty_cycle: 0.33\ndata: 1200 400 1200 400 400 1200\n#\nname: Odd\ntype: parsed\nprotocol: Kaseikyo\naddress: 00 00 00 00\ncommand: 00 00 00 00\n";
    std::fs::write(&other, text).unwrap();
    h.state_mut().load(other);
    h.run_steps(2);
    assert_eq!(h.state().remote.remote().unwrap().name, "Fan");
    h.get_by_label("Key Speed");
    // It is never written, or the unknown key would be lost.
    h.get_by_label("Remove a key").click();
    h.run_steps(2);
    let copy = dir.join("remotes").join("Fan.ir");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), text);
    assert!(h.query_by_label("TOUCH THE KEY TO REMOVE").is_none());
    // Back to the first, and one key goes.
    h.get_by_label("Next remote").click();
    h.run_steps(2);
    h.get_by_label("Remove a key").click();
    h.run_steps(2);
    h.get_by_label("Key On / off").click();
    h.run_steps(2);
    let names: Vec<_> = keys().iter().map(|k| k.name.clone()).collect();
    assert_eq!(names, ["Vol_up"]);
    h.state_mut().live.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tags_are_read_only_while_their_screen_is_open() {
    use mv_deck::protocol::{field::nfc as f, subsystem::NFC};
    let dir = std::env::temp_dir().join(format!("mv-deck-tags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut h = home_harness();
    h.state_mut().prefs.settings.captures_dir = Some(dir.clone());
    h.state_mut().start_simulation();
    let reads = |s: &Shell| s.live.devices.value(NFC, f::READ);
    h.key_press(Key::U);
    wait_for(&mut h, 5_000, |s| {
        reads(s) == Some(0) && s.live.devices.settled()
    });
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Tags);
    h.get_by_label("Start reading").click();
    h.run_steps(2);
    wait_for(&mut h, 3_000, |s| reads(s) == Some(1));
    wait_for(&mut h, 5_000, |s| s.live.devices.nfc.log.total == 1);
    h.run_steps(2);
    on_screen(&h, "NFC reads");
    on_screen(&h, "04:00:00:00:00:00:01");
    on_screen(&h, "Link: https://example.org");
    on_screen(&h, "Text: Made-up tag, box 12");
    // A 125 kHz card, with the number as it is printed.
    wait_for(&mut h, 8_000, |s| s.tags.line.term.tags.log.total == 1);
    h.run_steps(2);
    h.get_by_label("Tag 010000002A").click();
    h.run_steps(2);
    on_screen(&h, "Printed on the card as: 0000000042 or 000,00042");
    // A protected card: its number, and nothing from inside.
    wait_for(&mut h, 8_000, |s| s.live.devices.nfc.log.total == 2);
    h.run_steps(2);
    h.get_by_label("Tag F0:00:00:02").click();
    h.run_steps(2);
    assert!(h.query_by_label_contains("Contents:").is_none());
    h.get_by_label("Save the list").click();
    h.run_steps(2);
    let file = std::fs::read_dir(&dir).unwrap().flatten().next().unwrap();
    assert!(file
        .file_name()
        .to_string_lossy()
        .starts_with("tags-simulated-"));
    let csv = std::fs::read_to_string(file.path()).unwrap();
    assert_eq!(csv.lines().count(), 4, "{csv}");
    assert!(csv.contains("https://example.org | Made-up tag, box 12"));
    // Leaving the screen switches the field off; the list stays.
    h.state_mut().app.apply(Action::Show(View::Home));
    wait_for(&mut h, 3_000, |s| reads(s) == Some(0));
    assert!(!h.state().tags.reading());
    h.key_press(Key::U);
    h.run_steps(3);
    h.get_by_label("Tag 010000002A");
    h.get_by_label("Clear the list").click();
    h.run_steps(2);
    assert!(h.query_by_label("Tag 010000002A").is_none());
    h.state_mut().live.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_thermometer_corrects_holds_and_remembers_the_warmest() {
    let mut h = home_harness();
    h.state_mut().start_simulation();
    h.key_press(Key::Y);
    let now = |s: &Shell| crate::surface::now(&s.live);
    wait_for(&mut h, 5_000, |s| now(s).is_some());
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Surface);
    on_screen(&h, "MEASURES");
    // The made-up warm part comes by.
    wait_for(&mut h, 15_000, |s| {
        now(s).is_some_and(|r| r.raw.seen > 45.0)
    });
    h.key_press(Key::Space);
    h.run_steps(2);
    on_screen(&h, "HELD");
    let held = h.state().surface.held.unwrap();
    let at = |e: f64| format!("{:.1} °C", held.raw.surface(e).unwrap());
    on_screen(&h, &at(0.95));
    // Another surface changes the held reading as well.
    for _ in 0..3 {
        h.get_by_label("Lower emissivity").click();
        h.run_steps(2);
    }
    assert!((h.state().prefs.settings.emissivity - 0.92).abs() < 1e-9);
    assert_ne!(at(0.95), at(0.92));
    on_screen(&h, &at(0.92));
    h.get_by_label("Back to 0.95").click();
    h.run_steps(2);
    on_screen(&h, &at(0.95));
    let mm = mv_deck::surface::spot(held.distance.unwrap());
    on_screen(&h, &format!("Spot: about {mm:.0} mm"));
    // It goes on behind another application, and a reset forgets it.
    let warm = |s: &Shell| s.surface.warmest.map(|r| r.seen);
    assert!(warm(h.state()).unwrap() >= held.raw.seen);
    h.get_by_label("Release").click();
    h.run_steps(2);
    wait_for(&mut h, 15_000, |s| {
        now(s).is_some_and(|r| r.raw.seen < 26.0)
    });
    h.get_by_label("Warmest and coldest anew").click();
    h.run_steps(2);
    assert!(warm(h.state()).is_none_or(|w| w < 40.0));
    // Without the link there is no reading, and none is made up.
    h.state_mut().live.stop();
    h.run_steps(2);
    assert_eq!(now(h.state()), None);
    assert!(h.query_by_label("MEASURES").is_none());
}

#[test]
fn the_battery_limits_the_supply_and_says_so() {
    use mv_deck::protocol::{field::dc, subsystem::DC_SUPPLY};
    let mut h = home_harness();
    h.state_mut().app.apply(Action::Show(View::Supply));
    h.run_steps(2);
    start_simulator_here(&mut h);
    let get = |s: &Shell, f| s.live.devices.value(DC_SUPPLY, f);
    let max = get(h.state(), dc::POWER_MAX).unwrap();
    assert!((5_000..6_500).contains(&max), "{max}");
    assert!(h.query_by_label_contains("Battery: up to 5.").is_some());
    let set = |h: &mut Harness<'_, Shell>, f, v| h.state_mut().live.set(DC_SUPPLY, f, v, "test");
    set(&mut h, dc::VOLTAGE_SET, 9_000_000).unwrap();
    set(&mut h, dc::CURRENT_SET, 1_000_000).unwrap();
    wait_for(&mut h, 3_000, |s| {
        get(s, dc::VOLTAGE_SET) == Some(9_000_000) && get(s, dc::CURRENT_SET) == Some(1_000_000)
    });
    h.run_steps(2);
    let why = "more power than the battery can carry now";
    assert!(h.query_by_label_contains("Switch output on").is_none());
    assert!(set(&mut h, dc::OUTPUT, 1)
        .unwrap_err()
        .to_string()
        .contains(why));
    // 5 V fits. On, it cannot be raised beyond the limit.
    set(&mut h, dc::VOLTAGE_SET, 5_000_000).unwrap();
    wait_for(&mut h, 3_000, |s| {
        get(s, dc::VOLTAGE_SET) == Some(5_000_000)
    });
    set(&mut h, dc::OUTPUT, 1).unwrap();
    wait_for(&mut h, 3_000, |s| get(s, dc::OUTPUT) == Some(1));
    assert!(set(&mut h, dc::VOLTAGE_SET, 9_000_000).is_err());
    set(&mut h, dc::VOLTAGE_SET, 4_000_000).unwrap();
    // The battery's own screen tells the same.
    wait_for(&mut h, 5_000, |s| s.power.shown.is_some());
    h.key_press(Key::S);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Battery);
    on_screen(&h, "ON BATTERY");
    on_screen(&h, "Processor: full speed");
    assert!(h
        .query_by_label_contains("DC supply gives up to: ")
        .is_some());
    h.get_by_label("Two packs").click();
    h.run_steps(2);
    assert_eq!(h.state().prefs.settings.packs, 2);
    assert_eq!(h.state().power.packs, 2);
    h.state_mut().live.stop();
}

#[test]
fn a_curve_is_measured_and_the_output_goes_off_again() {
    use crate::model::CurveCommand as C;
    use mv_deck::protocol::{field::dc, subsystem::DC_SUPPLY};
    use mv_deck::{curve::Shape, sim::Load};
    let mut h = home_harness();
    h.key_press(Key::Z);
    h.run_steps(2);
    assert_eq!(h.state().app.view, View::Curve);
    assert!(h.query_by_label("Start simulator").is_some());
    start_simulator_here(&mut h);
    let get = |s: &Shell, f| s.live.devices.value(DC_SUPPLY, f);
    let before = (
        get(h.state(), dc::VOLTAGE_SET),
        get(h.state(), dc::CURRENT_SET),
    );
    let act = |h: &mut Harness<'_, Shell>, c| {
        {
            let ctx = h.ctx.clone();
            h.state_mut().act(&ctx, Action::Curve(c));
        }
        h.run_steps(2);
    };
    // Without the confirmation nothing starts.
    act(&mut h, C::Start);
    assert!(h.state().curve.running.is_none());
    act(&mut h, C::Points(11));
    // 200 mA: 47 ohm must not come near the limit at 5 V.
    act(&mut h, C::Limit(3));
    act(&mut h, C::Load(Load::Resistor));
    h.get_by_label("Measure…").click();
    h.run_steps(2);
    h.get_by_label("Confirm: measure").click();
    h.run_steps(2);
    wait_for(&mut h, 25_000, |s| {
        s.curve.running.is_none() && s.live.devices.settled()
    });
    let off = |s: &Shell| {
        get(s, dc::OUTPUT) == Some(0)
            && (get(s, dc::VOLTAGE_SET), get(s, dc::CURRENT_SET)) == before
    };
    wait_for(&mut h, 5_000, off);
    let t = h.state().curve.trace.clone().unwrap();
    assert_eq!((t.points.len(), t.hardware), (11, false));
    let Shape::Resistor { ohm } = t.shape() else {
        panic!("{:?}", t.shape())
    };
    assert!((ohm - 47.0).abs() < 1.0, "{ohm}");
    assert!(h.query_by_label_contains("Like a resistor of 4").is_some());
    // Leaving the screen ends a sweep and switches off.
    act(&mut h, C::Keep);
    act(&mut h, C::Arm);
    act(&mut h, C::Start);
    wait_for(&mut h, 8_000, |s| get(s, dc::OUTPUT) == Some(1));
    h.state_mut().app.apply(Action::Show(View::Supply));
    h.run_steps(2);
    assert!(h.state().curve.running.is_none());
    wait_for(&mut h, 5_000, off);
    // Not while the output is in use, and not beyond the battery.
    h.state_mut().app.apply(Action::Show(View::Curve));
    let set = |h: &mut Harness<'_, Shell>, f, v| h.state_mut().live.set(DC_SUPPLY, f, v, "test");
    set(&mut h, dc::OUTPUT, 1).unwrap();
    wait_for(&mut h, 3_000, |s| get(s, dc::OUTPUT) == Some(1));
    h.run_steps(2);
    let why = h.state().curve.blocked(&h.state().live).unwrap();
    assert_eq!(why, "The output has to be off first.");
    act(&mut h, C::Stop);
    assert_eq!(
        get(h.state(), dc::OUTPUT),
        Some(1),
        "not ours to switch off"
    );
    set(&mut h, dc::OUTPUT, 0).unwrap();
    wait_for(&mut h, 3_000, |s| get(s, dc::OUTPUT) == Some(0));
    act(&mut h, C::To(20));
    act(&mut h, C::Limit(20));
    let why = h.state().curve.blocked(&h.state().live).unwrap();
    assert!(why.contains("The battery can carry"), "{why}");
    h.state_mut().live.stop();
}

#[test]
fn numbered_packets_are_counted_behind_other_screens() {
    use crate::model::{GpsCommand, LinkCommand as C};
    use mv_deck::protocol::radio::Radio;
    let mut h = home_harness();
    h.state_mut().app.apply(Action::Show(View::LinkTest));
    h.run_steps(2);
    assert!(h.query_by_label("Start simulator").is_some());
    start_simulator_here(&mut h);
    let act = |h: &mut Harness<'_, Shell>, a| {
        let ctx = h.ctx.clone();
        h.state_mut().act(&ctx, a);
        h.run_steps(2);
    };
    act(&mut h, Action::Gps(GpsCommand::Toggle));
    h.get_by_label("Start counting").click();
    h.run_steps(2);
    assert!(h.state().link_test.running);
    h.state_mut().app.apply(Action::Show(View::Gps));
    h.run_steps(2);
    wait_for(&mut h, 20_000, |s| {
        let t = s.link_test.test.as_ref().unwrap();
        t.lost > 0 && t.entries.iter().any(|e| e.place.is_some())
    });
    h.state_mut().app.apply(Action::Show(View::LinkTest));
    h.run_steps(2);
    let t = h.state().link_test.test.clone().unwrap();
    assert_eq!(t.sender.as_deref(), Some("walk "));
    assert_eq!(t.restarts, 0);
    let first = t.entries[0].number;
    let last = t.entries.last().unwrap().number;
    assert_eq!(t.received + t.lost, last - first + 1);
    assert!(h.query_by_label_contains("Following “walk”").is_some());
    // Another radio only when it is not counting, and then from nothing.
    act(&mut h, Action::Link(C::Radio(Radio::Nrf24)));
    assert_eq!(h.state().link_test.radio(), Radio::Lora);
    act(&mut h, Action::TogglePlay);
    assert!(!h.state().link_test.running && h.state().link_test.test.is_some());
    act(&mut h, Action::Link(C::Radio(Radio::Nrf24)));
    assert!(h.state().link_test.test.is_none());
    act(&mut h, Action::Link(C::Settings));
    assert_eq!(
        (h.state().app.view, h.state().radio.tab),
        (View::Radio, Radio::Nrf24)
    );
    h.state_mut().live.stop();
}

#[test]
fn the_neon_look_changes_every_colour_and_can_be_left() {
    use crate::theme::{ACCENT, BG, CARD, TEXT};
    let mut h = home_harness();
    h.state_mut().app.apply(Action::Show(View::Settings));
    h.run_steps(2);
    let fills = |h: &Harness<'_, Shell>| {
        fn all(s: &egui::Shape, out: &mut Vec<egui::Color32>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| all(s, out)),
                egui::Shape::Rect(r) => out.push(r.fill),
                _ => {}
            }
        }
        let mut out = Vec::new();
        h.output()
            .shapes
            .iter()
            .for_each(|s| all(&s.shape, &mut out));
        out
    };
    assert!(fills(&h).contains(&CARD));
    h.get_by_label("Neon").click();
    h.run_steps(3);
    assert!(h.state().prefs.settings.neon);
    let new = fills(&h);
    for old in [CARD, ACCENT, TEXT, BG] {
        assert!(!new.contains(&old), "{old:?} is still there");
    }
    assert!(new.contains(&crate::neon::neon(CARD)));
    assert!(new.contains(&crate::neon::neon(ACCENT)));
    for v in View::EVERY {
        h.state_mut().app.apply(Action::Show(v));
        h.run_steps(2);
    }
    h.state_mut().app.apply(Action::Show(View::Settings));
    h.run_steps(2);
    h.get_by_label("Graphite").click();
    h.run_steps(3);
    assert!(fills(&h).contains(&CARD) && !h.state().prefs.settings.neon);
}

#[test]
fn the_lights_follow_the_page_and_go_dark_for_the_battery() {
    use mv_deck::protocol::lights::{colour, effect};
    use mv_deck::protocol::{field::lights as f, subsystem::LIGHTS};
    let mut h = home_harness();
    h.state_mut().app.apply(Action::Show(View::Lights));
    h.run_steps(2);
    on_screen(&h, "NO CONTROLLER");
    h.state_mut().live.log_root = None;
    h.state_mut().start_simulation();
    h.state_mut().app.apply(Action::Show(View::Lights));
    wait_for(&mut h, 3_000, |s| s.live.devices.settled());
    let is = |s: &Shell, x: u8| s.live.devices.value(LIGHTS, x);
    assert_eq!(is(h.state(), f::EFFECT), Some(effect::OFF), "dark at first");
    h.get_by_label("Running").click();
    h.run_steps(1);
    h.get_by_label("Magenta").click();
    h.run_steps(1);
    h.get_by_label("70 %").click();
    h.run_steps(1);
    h.get_by_label("Faster").click();
    wait_for(&mut h, 4_000, |s| {
        [f::EFFECT, f::COLOUR, f::BRIGHTNESS, f::SPEED].map(|x| is(s, x))
            == [effect::RUN, colour::MAGENTA, 70, 5].map(Some)
    });
    on_screen(&h, "5 / 10");
    h.key_press(Key::OpenBracket);
    wait_for(&mut h, 3_000, |s| is(s, f::BRIGHTNESS) == Some(65));
    // A protection shows on them, whatever was chosen.
    h.state_mut()
        .live
        .command(crate::model::LiveCommand::TripProtection);
    wait_for(&mut h, 4_000, |s| {
        is(s, f::EFFECT) == Some(effect::BLINK) && is(s, f::COLOUR) == Some(colour::RED)
    });
    h.run_steps(2);
    on_screen(&h, "ALARM");
    // Leaving the page changes nothing; an empty battery does.
    h.state_mut().app.apply(Action::Show(View::Settings));
    h.state_mut()
        .live
        .command(crate::model::LiveCommand::Battery);
    wait_for(&mut h, 25_000, |s| is(s, f::EFFECT) == Some(effect::OFF));
    assert_eq!(h.state().prefs.settings.lights.effect, effect::RUN);
    h.state_mut().live.stop();
}

#[test]
fn the_camera_is_enlarged_held_and_photographed_only_on_its_page() {
    let mut h = home_harness();
    let dir = temp_settings("camera-photos");
    h.state_mut().prefs.settings.captures_dir = Some(dir.clone());
    h.state_mut().camera = crate::camera::Camera::with("/nonexistent", "/nonexistent");
    h.state_mut().app.apply(Action::Show(View::Camera));
    h.run_steps(2);
    on_screen(
        &h,
        if cfg!(windows) {
            "The camera works only on the deck, under Linux."
        } else {
            "No USB camera is connected. It appears here by itself."
        },
    );
    h.get_by_label("Detail").click();
    h.run_steps(2);
    assert!(h.state().camera.detailed);
    h.get_by_label("Show an example").click();
    h.run_steps(3);
    on_screen(&h, "INVENTED PICTURE");
    h.key_press(Key::CloseBracket);
    h.run_steps(2);
    assert_eq!(h.state().camera.zoom, 1, "the dial enlarges");
    h.get_by_label("4×").click();
    h.run_steps(2);
    let middle = h.state().camera.middle;
    let r = h.get_by_label("Picture").rect();
    h.drag_at(r.center());
    h.run_steps(1);
    h.hover_at(r.center() + egui::vec2(-120.0, 0.0));
    h.run_steps(1);
    h.drop_at(r.center() + egui::vec2(-120.0, 0.0));
    h.run_steps(2);
    assert!(h.state().camera.middle[0] > middle[0], "it follows");
    h.get_by_label("Turn").click();
    h.run_steps(2);
    assert_eq!(h.state().prefs.settings.camera_turn, 1);
    h.get_by_label("Hold still").click();
    h.run_steps(2);
    let count = h.state().camera.count;
    for _ in 0..2 {
        h.get_by_label("Take a photo").click();
        h.run_steps(2);
    }
    std::thread::sleep(std::time::Duration::from_millis(150));
    h.run_steps(3);
    assert_eq!(h.state().camera.count, count, "held");
    let mut photos: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .collect();
    photos.sort();
    assert_eq!(photos.len(), 2, "{photos:?}");
    assert!(photos[0].to_string_lossy().contains("photo-simulated-"));
    let place = |h: &Harness<'_, Shell>, p: &std::path::Path| {
        let all = &h.state().files.items;
        all.iter().position(|i| i.path == p).unwrap()
    };
    // Elsewhere the camera is off and its picture gone.
    h.state_mut().app.apply(Action::Show(View::Files));
    h.run_steps(3);
    assert!(h.state().camera.picture.is_none());
    wait_for(&mut h, 3_000, |s| !s.files.items.is_empty());
    let k = place(&h, &photos[0]);
    h.state_mut().files.touch(k);
    h.run_steps(2);
    on_screen(&h, "Picture");
    // A file that only claims to be a huge picture stays closed.
    let mut bytes = std::fs::read(&photos[0]).unwrap();
    bytes[16..20].copy_from_slice(&60_000u32.to_be_bytes());
    std::fs::write(&photos[1], bytes).unwrap();
    let k = place(&h, &photos[1]);
    h.state_mut().files.touch(k);
    h.run_steps(2);
    let d = h.state().files.detail.as_ref().unwrap();
    assert_eq!(d.kind, crate::files::Kind::Other);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wifi_networks_are_listed_and_one_is_followed() {
    use mv_deck::wifi::Band;
    let mut h = home_harness();
    h.state_mut().app.apply(Action::Show(View::Wifi));
    h.run_steps(2);
    h.get_by_label("Show an example").click();
    h.run_steps(3);
    assert_eq!(h.state().wifi.networks().len(), 8);
    on_screen(&h, "Follow Example neighbour, 2.4 GHz");
    assert!(h
        .query_by_label_contains("For a router here, channel 11 ")
        .is_some());
    h.get_by_label("Follow Example home, 2.4 GHz").click();
    h.run_steps(2);
    let first = h.state().wifi.networks()[0].address.clone();
    assert_eq!(h.state().wifi.chosen, Some(first));
    h.get_by_label("5 GHz").click();
    h.run_steps(2);
    assert_eq!(h.state().wifi.band, Band::Middle);
    h.get_by_label("Back to real networks").click();
    h.run_steps(2);
    assert!(!h.state().wifi.example && h.state().wifi.chosen.is_none());
}

#[test]
fn the_charger_says_what_it_does_and_why_not() {
    let mut h = home_harness();
    h.state_mut().app.apply(Action::Show(View::Battery));
    h.run_steps(2);
    start_simulator_here(&mut h);
    wait_for(&mut h, 5_000, |s| s.power.shown.is_some());
    h.run_steps(2);
    on_screen(&h, "No charger connected.");
    let next = |h: &mut Harness<'_, Shell>, charge: i32| {
        let live = &mut h.state_mut().live;
        live.command(crate::model::LiveCommand::Battery);
        wait_for(h, 5_000, move |s| {
            s.power.shown.is_some_and(|b| b.charge == Some(charge))
        });
        h.run_steps(3);
    };
    // Empty, then charging.
    next(&mut h, 0);
    next(&mut h, 3);
    wait_for(&mut h, 5_000, |s| s.power.hours_to_full().is_some());
    h.run_steps(2);
    on_screen(&h, "CHARGING");
    assert!(h
        .query_by_label_contains("The USB charger gives all it can")
        .is_some());
    assert!(h
        .query_by_label_contains("Time to full, estimated: ")
        .is_some());
    next(&mut h, 0);
    on_screen(&h, "NOT CHARGING");
    assert!(h.query_by_label_contains("Too cold to charge").is_some());
    next(&mut h, 7);
    on_screen(&h, "FULL");
    h.state_mut().live.stop();
}

#[test]
fn what_nobody_uses_rests_and_wakes_by_itself() {
    use crate::model::{PowerCommand, RadioCommand};
    use mv_deck::hal::Origin;
    use mv_deck::protocol::{field::radio, field::radio_mode as mode, subsystem};
    use std::sync::{Arc, Weak};
    use std::time::{Duration, Instant};
    /// Lives as long as the receiver is open.
    struct Noise(#[allow(dead_code)] Arc<()>);
    impl crate::sdr::IqReader for Noise {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
            buf.fill(127);
            std::thread::sleep(Duration::from_millis(2));
            Ok(buf.len())
        }
        fn tune(&mut self, _hz: u32) -> Result<(), String> {
            Ok(())
        }
    }
    let open = |h: &mut Harness<'_, Shell>| -> Weak<()> {
        let alive = Arc::new(());
        let weak = Arc::downgrade(&alive);
        let source = crate::sdr::ReceiverSpectrum::start(
            Box::new(Noise(alive)),
            433_920_000,
            "test receiver".into(),
        );
        h.state_mut().spectrum.source = Box::new(source.unwrap());
        weak
    };
    let mut h = home_harness();
    h.state_mut().app.apply(Action::Show(View::Spectrum));
    let receiver = open(&mut h);
    let later = |s: u64| Instant::now() + Duration::from_secs(s);
    h.run_steps(2);
    h.state_mut().saver_step(later(3_600));
    assert!(receiver.upgrade().is_some(), "it is on screen");
    h.state_mut().app.apply(Action::Show(View::Home));
    h.run_steps(2);
    h.state_mut().saver_step(later(50));
    assert!(receiver.upgrade().is_some(), "a short look elsewhere");
    h.state_mut().saver_step(later(61));
    assert!(receiver.upgrade().is_none(), "closed");
    let s = &h.state().spectrum;
    assert!(s.resting && s.latest.is_none());
    assert_eq!(
        (s.source.describe().as_str(), s.source.center_hz()),
        ("test receiver", 433_920_000)
    );
    // Its screen opens it again. Here there is none, and the screen says so
    // and marks what it shows as made up.
    h.state_mut().app.apply(Action::Show(View::Spectrum));
    h.run_steps(2);
    let s = &h.state().spectrum;
    assert!(!s.resting);
    if s.source.origin() == Origin::Simulated {
        assert!(s.receiver_error.is_some());
    }

    // Radios rest only on battery, and only after ten minutes.
    h.state_mut().app.apply(Action::Show(View::Battery));
    h.run_steps(2);
    start_simulator_here(&mut h);
    wait_for(&mut h, 5_000, |s| s.power.shown.is_some());
    let get = |s: &Shell| s.live.devices.value(subsystem::LORA, radio::MODE);
    let act = |h: &mut Harness<'_, Shell>, a| {
        let ctx = h.ctx.clone();
        h.state_mut().act(&ctx, a);
        h.run_steps(2);
    };
    act(&mut h, Action::Show(View::Radio));
    act(&mut h, Action::Radio(RadioCommand::Mode(mode::LISTEN)));
    wait_for(&mut h, 3_000, |s| get(s) == Some(mode::LISTEN));
    act(&mut h, Action::Show(View::Battery));
    on_screen(&h, "Nothing rests now.");
    act(&mut h, Action::Power(PowerCommand::Save(false)));
    let _ = open(&mut h);
    h.state_mut().saver_step(later(3_600));
    h.run_steps(2);
    assert_eq!(get(h.state()), Some(mode::LISTEN), "everything stays on");
    assert!(!h.state().spectrum.resting);
    act(&mut h, Action::Power(PowerCommand::Save(true)));
    h.state_mut().saver_step(later(599));
    assert_eq!(h.state().live.devices.pending.len(), 0);
    h.state_mut().saver_step(later(602));
    wait_for(&mut h, 3_000, |s| get(s) == Some(mode::OFF));
    h.run_steps(2);
    on_screen(&h, "Resting until needed: test receiver, LoRa.");
    act(&mut h, Action::Show(View::Radio));
    wait_for(&mut h, 3_000, |s| get(s) == Some(mode::LISTEN));
    h.state_mut().live.stop();
}

#[test]
fn nothing_gets_past_the_lock() {
    use mv_deck::protocol::{field::dc, subsystem::DC_SUPPLY};
    let dir = temp_settings("lock");
    let file = dir.join("settings.conf");
    let digits = |h: &mut Harness<'_, Shell>, pin: &str| {
        for c in pin.chars() {
            let key = Key::from_name(&c.to_string()).unwrap();
            h.key_press(key);
            h.run_steps(1);
        }
        h.key_press(Key::Enter);
        h.run_steps(2);
    };
    let mut h = home_harness();
    h.state_mut().lock.rounds = Some(3);
    h.state_mut().use_settings_file(Some(file.clone()), None);
    h.state_mut().app.apply(Action::Show(View::Lock));
    h.run_steps(2);
    on_screen(&h, "NO PIN");
    h.get_by_label("Set a PIN…").click();
    h.run_steps(2);
    on_screen(&h, "NEW PIN");
    digits(&mut h, "4711");
    on_screen(&h, "Type it once more.");
    digits(&mut h, "4711");
    on_screen(&h, "PIN SET");
    // With an output on, the padlock hides everything but goes on.
    h.state_mut().app.apply(Action::Show(View::Supply));
    h.run_steps(2);
    start_simulator_here(&mut h);
    let get = |s: &Shell, f| s.live.devices.value(DC_SUPPLY, f);
    let set = |h: &mut Harness<'_, Shell>, v| {
        h.state_mut()
            .live
            .set(DC_SUPPLY, dc::OUTPUT, v, "test")
            .unwrap();
        wait_for(h, 3_000, |s| get(s, dc::OUTPUT) == Some(v));
    };
    set(&mut h, 1);
    h.get_by_label("Lock now").click();
    h.run_steps(2);
    on_screen(&h, "LOCKED");
    for hidden in ["Switch output off", "Home", "Settings", "battery"] {
        assert!(h.query_by_label(hidden).is_none(), "{hidden}");
    }
    // Shortcuts, dropped files and Escape do nothing.
    for k in [Key::T, Key::O, Key::F11, Key::Escape, Key::H, Key::Space] {
        h.key_press(k);
        h.run_steps(2);
    }
    assert!(h.state().lock.locked());
    assert_eq!(h.state().app.view, View::Supply);
    assert!(!h.state().app.browser_open && !h.state().app.help_open);
    assert_eq!(get(h.state(), dc::OUTPUT), Some(1));
    // Switching off needs no PIN.
    h.get_by_label("Switch all of it off").click();
    wait_for(&mut h, 3_000, |s| get(s, dc::OUTPUT) == Some(0));
    h.run_steps(2);
    assert!(h.query_by_label("Switch all of it off").is_none());
    digits(&mut h, "4712");
    on_screen(&h, "Wrong PIN");
    // By touch, and by the pad: it enters the keys and presses one.
    for c in ["4", "7", "1", "1"] {
        on_screen(&h, c);
        h.get_by_label(c).click();
        h.run_steps(2);
    }
    h.get_by_label("OK").click();
    h.run_steps(2);
    assert!(!h.state().lock.asks());
    assert_eq!(h.state().app.view, View::Supply);
    h.state_mut().lock.now();
    h.run_steps(2);
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert!(h.state().lock.typed.is_empty());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().lock.typed.len(), 1, "the pad pressed a digit");
    h.key_press(Key::Backspace);
    h.run_steps(2);

    // The empty battery still speaks up, with nothing of the deck behind it.
    h.state_mut().power.off = Some(crate::power::Off::NotHere { simulated: true });
    h.run_steps(2);
    on_screen(&h, "Battery almost empty");
    assert!(h.query_by_label("LOCKED").is_none() && h.query_by_label("Home").is_none());
    h.get_by_label("Close").click();
    h.run_steps(2);
    on_screen(&h, "LOCKED");
    h.state_mut().power.off = None;
    let ctx = h.ctx.clone();
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    h.run_steps(2);
    digits(&mut h, "4711");
    assert!(!h.state().lock.asks());

    // Untouched, it locks by itself, but not while an output is on.
    h.state_mut().prefs.settings.lock_after = 5;
    set(&mut h, 1);
    let idle = |h: &mut Harness<'_, Shell>| {
        let begun = h.ctx.input(|i| i.time);
        while h.ctx.input(|i| i.time) < begun + 310.0 {
            h.run_steps(1);
        }
    };
    idle(&mut h);
    assert!(!h.state().lock.asks());
    set(&mut h, 0);
    h.run_steps(2);
    assert!(h.state().lock.locked());
    h.state_mut().live.stop();

    // The next start is locked from its first picture.
    let mut again = home_harness();
    again.state_mut().use_settings_file(Some(file), None);
    again.run_steps(1);
    assert!(again.state().lock.locked());
    on_screen(&again, "LOCKED");
    let _ = std::fs::remove_dir_all(&dir);
}

/// One port cannot serve two applications, and the second says why.
#[test]
fn a_port_in_use_is_refused_by_name() {
    let mut h = home_harness();
    let path = "/dev/mv-deck-not-there";
    let s = h.state_mut();
    s.terminal.port = Some(path.into());
    s.gps.line.port = Some(path.into());
    s.app.apply(Action::Show(View::Gps));
    h.run_steps(2);
    h.get_by_label("Start").click();
    h.run_steps(2);
    assert!(h.state().gps.active());
    h.state_mut().app.apply(Action::Show(View::Terminal));
    h.run_steps(2);
    h.get_by_label("Open port").click();
    h.run_steps(2);
    assert!(!h.state().terminal.running());
    let note = h.state().app.notice.as_ref().unwrap().text.clone();
    assert_eq!(
        note,
        format!("{path} is open in GPS. Close it there first.")
    );
    h.state_mut().gps.line.stop();
    h.get_by_label("Open port").click();
    h.run_steps(2);
    assert!(h.state().terminal.running());
    h.state_mut().app.apply(Action::Show(View::Gps));
    h.run_steps(2);
    h.get_by_label("Start").click();
    h.run_steps(2);
    assert!(!h.state().gps.active());
    h.state_mut().terminal.stop();
}
