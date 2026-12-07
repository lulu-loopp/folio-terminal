//! End-to-end exercise of the rest of the public API surface that
//! `round_trip.rs`/`failure_paths.rs` don't already cover: settings
//! write-then-read, the sentinel lifecycle, and the debounce/write-failure
//! helpers composed together the way a real call site would.

#![allow(clippy::disallowed_methods)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bt_persist::{
    BackgroundFitV1, Debouncer, ExitState, LanguageV1, MinimumContrastV1, ReadReport,
    SETTINGS_SCHEMA_VERSION, SettingsV1, SplitDirectionV1, ThemeModeV1, WriteAlertAction,
    WriteFailureTracker, create_sentinel, probe_sentinel, read_settings, remove_sentinel,
    write_settings_atomic,
};

fn unique_dir(tag: &str) -> PathBuf {
    let dir = bt_testpath::temp_path(&format!("bt-persist-smoke-{tag}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn settings_write_then_read_round_trips_a_non_default_value() {
    let dir = unique_dir("settings");
    let path = dir.join("settings.json");

    // Every field carries a non-default value, so a serializer that dropped one
    // could not hide behind a matching default on the way back in.
    let settings = SettingsV1 {
        schema_version: SETTINGS_SCHEMA_VERSION,
        theme_mode: ThemeModeV1::Dark,
        display_formulas: false,
        tables: false,
        block_max_height: 480,
        inline_formulas: false,
        repair_row_breaks: false,
        default_profile: "gitbash".to_owned(),
        git_panel: false,
        split_direction: SplitDirectionV1::Down,
        search_engine: bt_persist::SearchEngineV1::Bing,
        minimum_contrast: MinimumContrastV1::Ratio45,
        web_color_scheme: bt_persist::WebColorSchemeV1::Dark,
        language: LanguageV1::Chinese,
        terminal_font_family: "Cascadia Mono".to_owned(),
        terminal_cjk_font_family: "Microsoft YaHei UI".to_owned(),
        terminal_font_size: 20,
        light_scheme: "Solarized Light".to_owned(),
        dark_scheme: "Nord".to_owned(),
        background_image: r"D:\pictures\ridge.jpg".to_owned(),
        background_fit: BackgroundFitV1::Stretch,
        background_image_opacity: 45,
        background_opacity: 65,
        acrylic: true,
        always_on_top: true,
        advanced_open: vec!["appearance".to_owned()],
        scrollback_lines: 50_000,
        focus_mode: true,
        terminal_notifications: false,
        shell_integration: false,
        focus_card_height: 240,
        line_wrapping: false,
        key_hints: false,
        turn_end_notification: false,
        cards_gesture_hint_offer: false,
        copy_on_select: false,
        multiline_paste_ask: false,
        resume_agents: false,
        close_keeps_running: false,
        update_check: false,
        quake_height: 65,
        quake_width: 45,
        quake_dismiss_on_blur: false,
        quake_profile_id: "wsl".to_owned(),
        quake_startup_command: "fastfetch".to_owned(),
        quake_top_gap: 0,
        quake_restore: bt_persist::QuakeRestoreV1::Folders,
        first_run_card: bt_persist::FirstRunCardV1::Shown,
        web_pages_used: bt_persist::WebPagesUsedV1::Used,
        first_hide_toast: bt_persist::FirstHideToastV1::Shown,
        connectors: bt_persist::ConnectorsV1 {
            mail: vec![bt_persist::MailAccountV1 {
                id: "m1".into(),
                generation: 1,
                name: "Work".into(),
                address: "someone@example.com".into(),
                login: "someone@example.com".into(),
                imap: bt_persist::MailServerV1 {
                    host: "imap.example.com".into(),
                    port: 993,
                    security: bt_persist::MailSecurityV1::Implicit,
                },
                smtp: bt_persist::MailServerV1 {
                    host: "smtp.example.com".into(),
                    port: 587,
                    security: bt_persist::MailSecurityV1::StartTls,
                },
                state: bt_persist::MailAccountStateV1::Kept,
            }],
            calendar: vec![bt_persist::CalendarAccountV1 {
                id: "c2".into(),
                generation: 1,
                name: "Team".into(),
                host: "calendar.example.com".into(),
                refresh_minutes: bt_persist::DEFAULT_CALENDAR_REFRESH_MINUTES,
                state: bt_persist::MailAccountStateV1::Kept,
            }],
            minted: 2,
        },
        browser: bt_persist::BrowserV1 {
            profiles: vec![bt_persist::BrowserProfileV1 {
                id: "p1".into(),
                name: "school Canvas".into(),
                made: 1_764_800_000,
                used: 1_764_900_000,
                ask_before_acting: true,
                social: true,
                state: bt_persist::BrowserProfileStateV1::Removing,
                store: Some("6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b".into()),
            }],
            minted: 1,
            retired_stores: vec!["0b6e8f2a-1c3d-4e5f-9a8b-7c6d5e4f3a2b".into()],
            social_sites: vec!["example.social".into()],
        },
        signed_in_profiles_always_allowed: true,
        launch_opens: bt_persist::LaunchOpensV1::TabInLastWindow,
        option_sends_alt: true,
    };
    write_settings_atomic(&path, &settings).unwrap();

    let (loaded, report) = read_settings(&path);
    assert_eq!(report, ReadReport::Loaded);
    assert_eq!(loaded, settings);

    let on_disk = std::fs::read_to_string(&path).unwrap();
    assert!(
        on_disk.contains("\"theme_mode\": \"Dark\""),
        "written file must be human-readable JSON: {on_disk}"
    );
    assert!(
        on_disk.contains("\"display_formulas\": false"),
        "written file must be human-readable JSON: {on_disk}"
    );
    assert!(
        on_disk.contains("\"inline_formulas\": false"),
        "written file must be human-readable JSON: {on_disk}"
    );
    assert!(
        on_disk.contains("\"default_profile\": \"gitbash\""),
        "written file must be human-readable JSON: {on_disk}"
    );
    assert!(
        on_disk.contains("\"git_panel\": false"),
        "written file must be human-readable JSON: {on_disk}"
    );
    assert!(
        on_disk.contains("\"split_direction\": \"Down\""),
        "written file must be human-readable JSON: {on_disk}"
    );
    assert!(
        on_disk.contains("\"terminal_font_family\": \"Cascadia Mono\""),
        "written file must be human-readable JSON: {on_disk}"
    );
    assert!(
        on_disk.contains("\"terminal_font_size\": 20"),
        "written file must be human-readable JSON: {on_disk}"
    );
    assert!(
        on_disk.contains("\"light_scheme\": \"Solarized Light\""),
        "written file must be human-readable JSON: {on_disk}"
    );
    assert!(
        on_disk.contains("\"dark_scheme\": \"Nord\""),
        "written file must be human-readable JSON: {on_disk}"
    );
}

#[test]
fn sentinel_lifecycle_across_three_simulated_launches() {
    let dir = unique_dir("sentinel");
    let sentinel = dir.join("session.lock");

    // Launch 1: fresh machine.
    assert_eq!(probe_sentinel(&sentinel).unwrap(), ExitState::Normal);
    create_sentinel(&sentinel).unwrap();
    // ... process "crashes" here, sentinel never removed.

    // Launch 2: sees the crash.
    assert_eq!(probe_sentinel(&sentinel).unwrap(), ExitState::Crashed);
    create_sentinel(&sentinel).unwrap();
    remove_sentinel(&sentinel).unwrap(); // clean exit this time

    // Launch 3: sees the clean exit.
    assert_eq!(probe_sentinel(&sentinel).unwrap(), ExitState::Normal);
}

/// Simulates the intended call-site composition: mark dirty on changes,
/// flush once the debounce window elapses, and only alert once per failure
/// streak — all driven by an explicit fake clock, no real sleeping.
#[test]
fn debounce_and_write_failure_tracker_compose_the_way_a_call_site_would() {
    let dir = unique_dir("debounce-compose");
    let path = dir.join("session.json");
    let debounce_window = Duration::from_millis(1500);

    let mut debouncer = Debouncer::new();
    let mut tracker = WriteFailureTracker::new();
    let mut alerts = 0u32;

    let t0 = Instant::now();
    debouncer.mark_dirty(t0); // e.g. user resized a pane

    // Not enough time has passed yet — nothing to do.
    assert!(!debouncer.should_flush(t0 + Duration::from_millis(200), debounce_window));

    // Debounce window elapses: flush.
    let flush_time = t0 + debounce_window;
    assert!(debouncer.should_flush(flush_time, debounce_window));
    let settings = bt_persist::SettingsV1::default();
    let write_result = write_settings_atomic(&path, &settings);
    if tracker.record(write_result.is_ok()) == WriteAlertAction::AlertOnce {
        alerts += 1;
    }
    debouncer.mark_flushed();
    assert!(write_result.is_ok());
    assert_eq!(alerts, 0, "a successful write must never alert");

    // A later change, followed by a real write failure (the target's parent
    // directory doesn't exist, so `atomic_write` cannot create the temp
    // file there) — three consecutive failed flushes must alert exactly
    // once, not three times.
    let bogus_path = dir.join("does-not-exist").join("session.json"); // parent was never created
    for i in 0..3u32 {
        let t = flush_time + Duration::from_secs(u64::from(i) + 1) * 2;
        debouncer.mark_dirty(t);
        assert!(debouncer.should_flush(t, Duration::from_secs(0)));
        let result = write_settings_atomic(&bogus_path, &settings);
        assert!(
            result.is_err(),
            "writing under a nonexistent directory must fail"
        );
        if tracker.record(false) == WriteAlertAction::AlertOnce {
            alerts += 1;
        }
        debouncer.mark_flushed();
    }
    assert_eq!(
        alerts, 1,
        "three failures in the same streak must alert exactly once"
    );
}
