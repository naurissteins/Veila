use crate::{ClockTheme, DateTheme, InputTheme, RevealTheme, StatusTheme};
use std::{
    thread,
    time::{Duration, Instant},
};

use veila_common::{
    BackdropMode, BackdropShowWhen, BatterySnapshot, FingerprintStatus, LayerKind,
    NowPlayingSnapshot, PowerAction, WeatherCondition, WeatherSnapshot, WeatherUnit,
};
use veila_common::{
    ClockFormat, DateFormat, HorizontalAlign, InputRevealMode, Secret, StatusDisplayMode,
    VerticalAlign,
};
use veila_renderer::icon::BatteryIcon;
use veila_renderer::{FrameSize, SoftwareBuffer};

use super::{ShellAction, ShellAnimationUpdate, ShellKey, ShellState, ShellStatus, ShellTheme};

#[test]
fn pam_challenge_requires_fresh_input_and_can_be_cancelled() {
    let mut shell = ShellState::default();
    shell.handle_key(ShellKey::Character('p'));
    assert_eq!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(Secret::from(String::from("p")))
    );
    shell.authentication_challenge(String::from("One-time code:"), false);
    assert!(shell.secret.is_empty());
    assert!(!shell.challenge_echo_on());
    assert_eq!(
        shell.render_context().inline_input_status_text().as_deref(),
        Some("One-time code:")
    );
    shell.handle_key(ShellKey::Character('7'));
    assert!(matches!(shell.status, ShellStatus::Challenge { .. }));
    assert_eq!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(Secret::from(String::from("7")))
    );
    shell.authentication_challenge(String::from("Recovery phrase:"), true);
    assert!(shell.challenge_echo_on());
    assert_eq!(
        shell.handle_key(ShellKey::Escape),
        ShellAction::CancelAuthentication
    );
    assert!(shell.secret.is_empty());
}

#[test]
fn pam_challenge_remains_visible_when_status_widget_is_disabled() {
    let mut shell = ShellState::default();
    shell.theme.status.enabled = false;
    shell.theme.status.mode = StatusDisplayMode::Hidden;
    shell.authentication_challenge(String::from("Security code:"), false);
    assert_eq!(
        shell.render_context().inline_input_status_text().as_deref(),
        Some("Security code:")
    );
}

#[test]
fn input_limit_reports_ignored_character_and_clears_after_backspace() {
    let mut shell = ShellState::default();
    for _ in 0..super::MAX_SECRET_CHARACTERS {
        shell.handle_key(ShellKey::Character('a'));
    }
    assert_eq!(shell.secret.char_count(), super::MAX_SECRET_CHARACTERS);
    assert_eq!(shell.render_context().inline_input_status_text(), None);

    shell.handle_key(ShellKey::Character('b'));
    assert_eq!(shell.secret.char_count(), super::MAX_SECRET_CHARACTERS);
    assert_eq!(
        shell.render_context().inline_input_status_text().as_deref(),
        Some("Maximum 128 characters")
    );

    shell.handle_key(ShellKey::Backspace);
    assert_eq!(shell.render_context().inline_input_status_text(), None);
    shell.handle_key(ShellKey::Character('b'));
    assert_eq!(shell.secret.char_count(), super::MAX_SECRET_CHARACTERS);
    assert!(shell.secret.expose().ends_with('b'));
    assert!(matches!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(secret) if secret.char_count() == super::MAX_SECRET_CHARACTERS
    ));
    assert_eq!(shell.render_context().inline_input_status_text(), None);
}

#[test]
fn input_limit_feedback_preserves_pam_challenge() {
    let mut shell = ShellState::default();
    shell.theme.status.enabled = false;
    shell.theme.status.mode = StatusDisplayMode::Hidden;
    shell.authentication_challenge(String::from("Security code:"), false);
    for _ in 0..=super::MAX_SECRET_CHARACTERS {
        shell.handle_key(ShellKey::Character('7'));
    }

    assert!(matches!(shell.status, ShellStatus::Challenge { .. }));
    assert_eq!(
        shell.render_context().inline_input_status_text().as_deref(),
        Some("Maximum 128 characters")
    );
    shell.handle_key(ShellKey::Backspace);
    assert_eq!(
        shell.render_context().inline_input_status_text().as_deref(),
        Some("Security code:")
    );
}
use crate::shell::theme::{
    Backdrop, PowerButton, VisualLayer, WidgetPosition, WidgetPositionTarget,
};

#[test]
fn submitting_moves_password_out_of_the_shell() {
    let mut shell = ShellState::default();

    assert_eq!(
        shell.handle_key(ShellKey::Character('a')),
        ShellAction::None
    );
    assert_eq!(
        shell.handle_key(ShellKey::Character('b')),
        ShellAction::None
    );
    assert_eq!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(Secret::from(String::from("ab")))
    );
    assert!(shell.secret.is_empty());
    assert_eq!(shell.displayed_secret_len(), 2);

    shell.authentication_busy();
    assert_eq!(shell.displayed_secret_len(), 0);
    assert_eq!(
        shell.handle_key(ShellKey::Character('a')),
        ShellAction::None
    );
    assert_eq!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(Secret::from(String::from("a")))
    );
}

#[test]
fn clearing_auth_input_removes_typed_text_without_resetting_backoff() {
    let mut shell = ShellState::default();
    shell.authentication_rejected(Some(5_000), Some(1));
    shell.handle_key(ShellKey::Character('x'));
    shell.handle_key(ShellKey::SelectAll);
    shell.reveal_secret = true;
    shell.reveal_toggle_pressed = true;

    assert!(shell.clear_auth_input());
    assert!(shell.secret.is_empty());
    assert!(!shell.secret_selected);
    assert!(!shell.reveal_secret && !shell.reveal_toggle_pressed);
    assert!(matches!(shell.status, ShellStatus::Rejected { .. }));
    assert_eq!(shell.handle_key(ShellKey::Enter), ShellAction::None);
    assert!(!shell.clear_auth_input());
}

#[test]
fn clearing_auth_input_removes_pending_mask_without_ending_authentication() {
    let mut shell = ShellState::default();
    shell.handle_key(ShellKey::Character('x'));
    assert!(matches!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(_)
    ));
    assert_eq!(shell.displayed_secret_len(), 1);

    assert!(shell.clear_auth_input());
    assert_eq!(shell.displayed_secret_len(), 0);
    assert!(matches!(shell.status, ShellStatus::Pending { .. }));
}

#[test]
fn select_all_then_typing_replaces_secret() {
    let mut shell = ShellState::default();

    assert_eq!(
        shell.handle_key(ShellKey::Character('a')),
        ShellAction::None
    );
    assert_eq!(
        shell.handle_key(ShellKey::Character('b')),
        ShellAction::None
    );

    assert_eq!(shell.handle_key(ShellKey::SelectAll), ShellAction::None);
    assert!(shell.secret_selected);

    assert_eq!(
        shell.handle_key(ShellKey::Character('z')),
        ShellAction::None
    );
    assert_eq!(shell.secret.expose(), "z");
    assert!(!shell.secret_selected);
}

#[test]
fn select_all_then_backspace_clears_secret() {
    let mut shell = ShellState::default();

    assert_eq!(
        shell.handle_key(ShellKey::Character('a')),
        ShellAction::None
    );
    assert_eq!(
        shell.handle_key(ShellKey::Character('b')),
        ShellAction::None
    );

    assert_eq!(shell.handle_key(ShellKey::SelectAll), ShellAction::None);
    assert!(shell.secret_selected);

    assert_eq!(shell.handle_key(ShellKey::Backspace), ShellAction::None);
    assert!(shell.secret.is_empty());
    assert!(!shell.secret_selected);
}

#[test]
fn select_all_changes_static_scene_revision() {
    let mut shell = ShellState::default();
    shell.handle_key(ShellKey::Character('a'));
    let original = shell.static_scene_revision();

    assert_eq!(shell.handle_key(ShellKey::SelectAll), ShellAction::None);

    assert!(shell.secret_selected);
    assert!(shell.static_scene_revision() > original);
}

#[test]
fn ctrl_u_style_clear_empties_secret_without_hiding_auth() {
    let mut shell = ShellState::default();
    shell.handle_key(ShellKey::Character('a'));
    shell.handle_key(ShellKey::Character('b'));

    assert_eq!(shell.handle_key(ShellKey::Clear), ShellAction::None);

    assert!(shell.secret.is_empty());
    assert!(shell.input_visible());
    assert!(!shell.secret_selected);
}

#[test]
fn ctrl_u_style_clear_resets_selected_state() {
    let mut shell = ShellState::default();
    shell.handle_key(ShellKey::Character('a'));
    shell.handle_key(ShellKey::Character('b'));
    shell.handle_key(ShellKey::SelectAll);

    assert_eq!(shell.handle_key(ShellKey::Clear), ShellAction::None);

    assert!(shell.secret.is_empty());
    assert!(!shell.secret_selected);
}

#[test]
fn pointer_press_clears_secret_selection() {
    let mut shell = ShellState::default();
    shell.handle_key(ShellKey::Character('a'));
    shell.handle_key(ShellKey::SelectAll);

    assert!(shell.secret_selected);
    assert!(shell.handle_pointer_press(1280, 720, 10.0, 10.0));
    assert!(!shell.secret_selected);
}

#[test]
fn empty_enter_submits_authentication() {
    let mut shell = ShellState::default();

    assert_eq!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(Secret::new())
    );
    assert!(matches!(
        shell.status,
        ShellStatus::Pending { shown: false, .. }
    ));
}

#[test]
fn emergency_mode_keeps_password_input_flow() {
    let mut shell = ShellState::default();

    shell.activate_emergency();

    assert!(shell.emergency_active());
    assert_eq!(
        shell.handle_key(ShellKey::Character('a')),
        ShellAction::None
    );
    assert_eq!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(Secret::from(String::from("a")))
    );
}

#[test]
fn emergency_mode_renders_without_theme_layers() {
    let mut shell = ShellState::new(
        ShellTheme {
            layers: vec![VisualLayer {
                kind: LayerKind::Text,
                text: String::from("rich layer"),
                color: veila_renderer::ClearColor::opaque(255, 255, 255),
                background_color: None,
                font_family: None,
                font_weight: None,
                font_style: None,
                font_size: 48,
                width: None,
                height: None,
                padding: 0,
                radius: 0,
                position: WidgetPosition {
                    halign: HorizontalAlign::Center,
                    valign: VerticalAlign::Center,
                    x: 0,
                    y: 0,
                    target: WidgetPositionTarget::Screen,
                },
                z: 0,
            }],
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );
    let mut buffer = SoftwareBuffer::solid(
        FrameSize::new(800, 450),
        veila_renderer::ClearColor::opaque(0, 0, 0),
    )
    .expect("buffer");

    shell.activate_emergency();
    shell.render(&mut buffer);

    assert!(!shell.has_visual_layers());
    let first_pixel = &buffer.pixels()[0..4];
    assert!(
        buffer
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel != first_pixel)
    );
}

#[test]
fn input_reveal_on_interaction_starts_hidden() {
    let shell = ShellState::new(
        ShellTheme {
            input: InputTheme {
                reveal_on_interaction: true,
                ..ShellTheme::default().input
            },
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );

    assert!(shell.identity_visible());
    assert!(!shell.input_visible());
    assert_eq!(
        shell.hidden_reveal_hint(),
        Some("Press any key or click to continue")
    );
}

#[test]
fn full_reveal_mode_starts_with_entire_auth_stack_hidden() {
    let shell = ShellState::new(
        ShellTheme {
            input: InputTheme {
                reveal_on_interaction: true,
                reveal_mode: InputRevealMode::Full,
                ..ShellTheme::default().input
            },
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );

    assert!(!shell.identity_visible());
    assert!(!shell.input_visible());
    assert_eq!(
        shell.hidden_reveal_hint(),
        Some("Press any key or click to continue")
    );
}

#[test]
fn disabled_reveal_hint_stays_hidden_even_when_auth_input_is_hidden() {
    let shell = ShellState::new(
        ShellTheme {
            input: InputTheme {
                reveal_on_interaction: true,
                ..ShellTheme::default().input
            },
            reveal: RevealTheme {
                enabled: false,
                ..ShellTheme::default().reveal
            },
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );

    assert_eq!(shell.hidden_reveal_hint(), None);
}

#[test]
fn first_character_reveals_hidden_auth_stack() {
    let mut shell = ShellState::new(
        ShellTheme {
            input: InputTheme {
                reveal_on_interaction: true,
                ..ShellTheme::default().input
            },
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );
    let original = shell.static_scene_revision();

    assert_eq!(
        shell.handle_key(ShellKey::Character('a')),
        ShellAction::None
    );

    assert!(shell.identity_visible());
    assert!(shell.input_visible());
    assert_eq!(shell.hidden_reveal_hint(), None);
    assert!(shell.static_scene_revision() > original);
    assert_eq!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(Secret::from(String::from("a")))
    );
}

#[test]
fn pointer_motion_does_not_reveal_hidden_auth_stack() {
    let mut shell = ShellState::new(
        ShellTheme {
            input: InputTheme {
                reveal_on_interaction: true,
                ..ShellTheme::default().input
            },
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );
    let original = shell.static_scene_revision();

    assert!(!shell.handle_pointer_motion(1280, 720, 40.0, 40.0));

    assert!(shell.identity_visible());
    assert!(!shell.input_visible());
    assert_eq!(shell.static_scene_revision(), original);
}

#[test]
fn pointer_press_reveals_hidden_auth_stack() {
    let mut shell = ShellState::new(
        ShellTheme {
            input: InputTheme {
                reveal_on_interaction: true,
                ..ShellTheme::default().input
            },
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );
    let original = shell.static_scene_revision();

    assert!(shell.handle_pointer_press(1280, 720, 40.0, 40.0));

    assert!(shell.identity_visible());
    assert!(shell.input_visible());
    assert!(shell.static_scene_revision() > original);
}

#[test]
fn escape_rehides_auth_stack_when_enabled() {
    let mut shell = ShellState::new(
        ShellTheme {
            input: InputTheme {
                reveal_on_interaction: true,
                ..ShellTheme::default().input
            },
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );
    shell.handle_key(ShellKey::Character('a'));

    assert_eq!(shell.handle_key(ShellKey::Escape), ShellAction::None);
    assert!(shell.identity_visible());
    assert!(!shell.input_visible());
    assert_eq!(
        shell.hidden_reveal_hint(),
        Some("Press any key or click to continue")
    );
    assert!(shell.secret.is_empty());
}

#[test]
fn delayed_pending_state_becomes_visible_after_timeout() {
    let mut shell = ShellState::default();

    assert_eq!(
        shell.handle_key(ShellKey::Character('a')),
        ShellAction::None
    );
    assert_eq!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(Secret::from(String::from("a")))
    );

    thread::sleep(Duration::from_millis(1_050));
    let update = shell.advance_animated_state_update();
    assert!(
        matches!(
            update,
            ShellAnimationUpdate::AuthDirty | ShellAnimationUpdate::Full
        ),
        "{update:?}"
    );
    assert!(matches!(
        shell.status,
        ShellStatus::Pending { shown: true, .. }
    ));
}

#[test]
fn pending_state_schedules_spinner_before_status_delay() {
    let mut shell = ShellState::default();

    assert_eq!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(Secret::new())
    );

    assert!(matches!(
        shell.next_animation_in(Instant::now()),
        Some(timeout) if timeout <= Duration::from_millis(80)
    ));
    assert_ne!(
        shell.advance_animated_state_update(),
        ShellAnimationUpdate::AuthDirty
    );
    assert!(shell.pending_spinner_phase().is_some());
}

#[test]
fn visible_pending_state_redraws_only_for_a_new_spinner_phase() {
    let theme = ShellTheme {
        clock: ClockTheme {
            enabled: false,
            ..ShellTheme::default().clock
        },
        date: DateTheme {
            enabled: false,
            ..ShellTheme::default().date
        },
        ..ShellTheme::default()
    };
    let mut shell = ShellState::new(theme, None, None, true);
    let now = Instant::now();
    shell.status = ShellStatus::Pending {
        started_at: now - Duration::from_millis(2_020),
        visible_after: now - Duration::from_secs(1),
        shown: true,
        displayed_phase: 1,
    };

    assert_eq!(
        shell.advance_animated_state_update(),
        ShellAnimationUpdate::None
    );
    assert!(matches!(
        shell.next_animation_in(Instant::now()),
        Some(timeout) if timeout <= Duration::from_millis(80)
    ));
    if let ShellStatus::Pending {
        displayed_phase, ..
    } = &mut shell.status
    {
        *displayed_phase = 0;
    }
    assert_eq!(
        shell.advance_animated_state_update(),
        ShellAnimationUpdate::AuthDirty
    );
}

#[test]
fn pending_state_disables_reveal_toggle_interaction() {
    let mut shell = ShellState::default();
    shell.handle_key(ShellKey::Character('s'));
    let toggle = shell
        .render_context()
        .reveal_toggle_rect_for_frame(1280, 720);

    assert!(shell.handle_pointer_motion(1280, 720, (toggle.x + 2) as f64, (toggle.y + 2) as f64));
    assert!(shell.reveal_toggle_hovered);

    assert_eq!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(Secret::from(String::from("s")))
    );
    assert!(shell.handle_pointer_motion(1280, 720, (toggle.x + 2) as f64, (toggle.y + 2) as f64));
    assert!(!shell.reveal_toggle_hovered);
    assert!(!shell.reveal_toggle_pressed);
}

#[test]
fn pending_inline_status_text_uses_short_copy_after_delay() {
    let mut shell = ShellState::default();

    let _ = shell.handle_key(ShellKey::Character('a'));
    let _ = shell.handle_key(ShellKey::Enter);
    thread::sleep(Duration::from_millis(1_050));

    let update = shell.advance_animated_state_update();
    assert!(
        matches!(
            update,
            ShellAnimationUpdate::AuthDirty | ShellAnimationUpdate::Full
        ),
        "{update:?}"
    );
    assert_eq!(
        shell.render_context().inline_input_status_text().as_deref(),
        Some("Checking...")
    );
}

#[test]
fn explicit_input_position_keeps_inline_status_when_mode_is_inline() {
    let mut shell = ShellState::new(
        ShellTheme {
            input: InputTheme {
                position: Some(crate::shell::theme::WidgetPosition {
                    halign: HorizontalAlign::Center,
                    valign: VerticalAlign::Bottom,
                    x: 0,
                    y: -64,
                    target: crate::shell::theme::WidgetPositionTarget::Screen,
                }),
                ..ShellTheme::default().input
            },
            ..ShellTheme::default()
        },
        None,
        None,
        false,
    );

    let _ = shell.handle_key(ShellKey::Character('a'));
    let _ = shell.handle_key(ShellKey::Enter);
    thread::sleep(Duration::from_millis(1_050));

    assert!(shell.advance_animated_state());
    assert_eq!(
        shell.render_context().inline_input_status_text().as_deref(),
        Some("Checking...")
    );
}

#[test]
fn external_status_mode_disables_inline_status_text() {
    let mut shell = ShellState::new(
        ShellTheme {
            status: StatusTheme {
                mode: StatusDisplayMode::External,
                ..ShellTheme::default().status
            },
            ..ShellTheme::default()
        },
        None,
        None,
        false,
    );

    let _ = shell.handle_key(ShellKey::Character('a'));
    let _ = shell.handle_key(ShellKey::Enter);
    thread::sleep(Duration::from_millis(1_050));

    assert!(shell.advance_animated_state());
    assert_eq!(shell.render_context().inline_input_status_text(), None);
    assert_eq!(
        shell.render_context().status_text().as_deref(),
        Some("Checking authentication")
    );
}

#[test]
fn hidden_status_mode_suppresses_auth_feedback() {
    let mut shell = ShellState::new(
        ShellTheme {
            status: StatusTheme {
                mode: StatusDisplayMode::Hidden,
                ..ShellTheme::default().status
            },
            ..ShellTheme::default()
        },
        None,
        None,
        false,
    );

    let _ = shell.handle_key(ShellKey::Character('a'));
    let _ = shell.handle_key(ShellKey::Enter);
    thread::sleep(Duration::from_millis(1_050));

    assert!(shell.advance_animated_state());
    assert_eq!(shell.render_context().inline_input_status_text(), None);
    assert_eq!(
        shell.render_context().status_text().as_deref(),
        Some("Checking authentication")
    );
}

#[test]
fn rejection_clears_secret() {
    let mut shell = ShellState::default();
    shell.handle_key(ShellKey::Character('a'));
    shell.authentication_rejected(Some(1_000), Some(1));

    assert_eq!(shell.handle_key(ShellKey::Enter), ShellAction::None);
}

#[test]
fn rejected_state_changes_static_scene_revision() {
    let mut shell = ShellState::default();
    let original = shell.static_scene_revision();

    shell.authentication_rejected(Some(1_000), Some(1));

    assert!(shell.static_scene_revision() > original);
}

#[test]
fn leaving_rejected_state_changes_static_scene_revision() {
    let mut shell = ShellState::default();

    shell.authentication_rejected(Some(1_000), Some(1));
    let rejected_revision = shell.static_scene_revision();
    std::thread::sleep(std::time::Duration::from_millis(1_100));

    assert!(shell.advance_animated_state());
    assert!(shell.static_scene_revision() > rejected_revision);
}

#[test]
fn countdown_state_advances_after_timeout() {
    let mut shell = ShellState {
        status: ShellStatus::Rejected {
            retry_until: Some(Instant::now() + Duration::from_millis(1_100)),
            displayed_retry_seconds: Some(2),
            failed_attempts: Some(2),
            message: None,
        },
        ..ShellState::default()
    };
    thread::sleep(Duration::from_millis(250));

    assert!(shell.advance_animated_state());
}

#[test]
fn rejected_inline_status_text_uses_retry_copy() {
    let mut shell = ShellState::default();

    shell.authentication_rejected(Some(3_000), Some(1));

    assert_eq!(
        shell.render_context().inline_input_status_text().as_deref(),
        Some("Try again in 3s")
    );
}

#[test]
fn typing_during_retry_cooldown_preserves_retry_status() {
    let mut shell = ShellState::default();

    shell.authentication_rejected(Some(3_000), Some(1));
    let _ = shell.handle_key(ShellKey::Character('a'));

    assert_eq!(
        shell.render_context().inline_input_status_text().as_deref(),
        Some("Try again in 3s")
    );
    assert_eq!(shell.handle_key(ShellKey::Enter), ShellAction::None);
}

#[test]
fn retry_cooldown_clears_rejected_state_after_timeout() {
    let mut shell = ShellState::default();

    shell.authentication_rejected(Some(1_000), Some(1));
    let _ = shell.handle_key(ShellKey::Character('a'));
    thread::sleep(Duration::from_millis(1_100));

    assert!(shell.advance_animated_state());
    assert_eq!(shell.render_context().inline_input_status_text(), None);
    assert_eq!(
        shell.handle_key(ShellKey::Enter),
        ShellAction::Submit(Secret::from(String::from("a")))
    );
}

#[test]
fn rejected_status_text_includes_failed_attempt_count() {
    let mut shell = ShellState::default();

    shell.authentication_rejected(None, Some(2));

    assert_eq!(
        shell.render_context().status_text().as_deref(),
        Some("Authentication failed (2 failed attempts)")
    );
}

#[test]
fn rejected_status_text_shows_pam_message() {
    let mut shell = ShellState::default();
    shell.authentication_rejected_with_message(
        None,
        Some(3),
        Some(String::from("Account temporarily locked")),
    );

    assert_eq!(
        shell.render_context().status_text().as_deref(),
        Some("Account temporarily locked")
    );
}

#[test]
fn rejected_status_text_includes_retry_and_failed_attempt_count() {
    let mut shell = ShellState::default();

    shell.authentication_rejected(Some(1_000), Some(1));

    assert_eq!(
        shell.render_context().status_text().as_deref(),
        Some("Authentication failed (1 failed attempt), retry in 1s")
    );
}

#[test]
fn renders_non_empty_scene() {
    let mut shell = ShellState::default();
    shell.set_focus(true);
    let mut buffer = SoftwareBuffer::new(FrameSize::new(480, 320)).expect("buffer");
    shell.render(&mut buffer);

    assert!(buffer.pixels().iter().any(|byte| *byte != 0));
}

#[test]
fn starts_visually_focused() {
    let shell = ShellState::default();

    assert!(shell.focused);
}

#[test]
fn toggles_password_reveal_when_eye_is_pressed() {
    let mut shell = ShellState::default();
    shell.handle_key(ShellKey::Character('s'));
    let toggle = shell
        .render_context()
        .reveal_toggle_rect_for_frame(1280, 720);

    assert!(shell.handle_pointer_motion(1280, 720, (toggle.x + 2) as f64, (toggle.y + 2) as f64,));
    assert!(shell.reveal_toggle_hovered);
    assert!(shell.handle_pointer_press(1280, 720, (toggle.x + 2) as f64, (toggle.y + 2) as f64,));
    assert!(shell.reveal_toggle_pressed);
    assert!(shell.handle_pointer_release(1280, 720, (toggle.x + 2) as f64, (toggle.y + 2) as f64,));
    assert!(shell.reveal_secret);
}

#[test]
fn clears_hover_state_when_pointer_leaves_toggle() {
    let mut shell = ShellState::default();
    let toggle = shell
        .render_context()
        .reveal_toggle_rect_for_frame(1280, 720);
    shell.handle_pointer_motion(1280, 720, (toggle.x + 2) as f64, (toggle.y + 2) as f64);

    assert!(shell.handle_pointer_leave());
    assert!(!shell.reveal_toggle_hovered);
    assert!(!shell.reveal_toggle_pressed);
}

#[test]
fn power_button_release_requests_unconfirmed_action() {
    let mut shell = ShellState::new(
        power_button_theme(PowerAction::Suspend, false),
        None,
        None,
        true,
    );
    let rect = shell
        .render_context()
        .power_button_rect(FrameSize::new(1280, 720), PowerAction::Suspend)
        .expect("power button rect");

    assert!(shell.handle_pointer_press(1280, 720, (rect.x + 2) as f64, (rect.y + 2) as f64));
    assert!(shell.handle_pointer_release(1280, 720, (rect.x + 2) as f64, (rect.y + 2) as f64));
    assert_eq!(
        shell.take_pointer_action(),
        ShellAction::Power(PowerAction::Suspend)
    );
}

#[test]
fn power_button_confirmation_requires_second_click() {
    let mut shell = ShellState::new(
        power_button_theme(PowerAction::Poweroff, true),
        None,
        None,
        true,
    );
    let rect = shell
        .render_context()
        .power_button_rect(FrameSize::new(1280, 720), PowerAction::Poweroff)
        .expect("power button rect");

    assert!(shell.handle_pointer_press(1280, 720, (rect.x + 2) as f64, (rect.y + 2) as f64));
    assert!(shell.handle_pointer_release(1280, 720, (rect.x + 2) as f64, (rect.y + 2) as f64));
    assert_eq!(shell.take_pointer_action(), ShellAction::None);
    assert_eq!(
        shell.power_confirmation_action(),
        Some(PowerAction::Poweroff)
    );

    assert!(shell.handle_pointer_press(1280, 720, (rect.x + 2) as f64, (rect.y + 2) as f64));
    assert!(shell.handle_pointer_release(1280, 720, (rect.x + 2) as f64, (rect.y + 2) as f64));
    assert_eq!(
        shell.take_pointer_action(),
        ShellAction::Power(PowerAction::Poweroff)
    );
}

#[test]
fn can_disable_username_label() {
    let shell = ShellState::new(Default::default(), None, None, false);

    assert!(shell.username_text.is_none());
}

fn power_button_theme(action: PowerAction, confirm: bool) -> ShellTheme {
    let mut theme = ShellTheme::default();
    theme.power_buttons = theme.power_buttons.map(|mut button| {
        button.enabled = false;
        button
    });
    theme.power_buttons[0] = PowerButton {
        action,
        enabled: true,
        position: Some(WidgetPosition {
            halign: HorizontalAlign::Left,
            valign: VerticalAlign::Top,
            x: 20,
            y: 20,
            target: WidgetPositionTarget::Screen,
        }),
        background_color: veila_renderer::ClearColor::rgba(0, 0, 0, 80),
        background_size: Some(44),
        radius: Some(22),
        color: Some(veila_renderer::ClearColor::opaque(255, 255, 255)),
        size: 20,
        confirm,
    };
    theme
}

#[test]
fn power_status_text_updates_without_touching_static_scene_revision() {
    let mut shell = ShellState::default();
    let original = shell.static_scene_revision();

    assert!(shell.set_power_status_text(Some(String::from("Off in 10s"))));
    assert_eq!(shell.static_scene_revision(), original);
    assert!(!shell.set_power_status_text(Some(String::from("Off in 10s"))));
    assert!(shell.set_power_status_text(None));
    assert_eq!(shell.static_scene_revision(), original);
}

#[test]
fn fingerprint_status_uses_auth_status_text() {
    let mut shell = ShellState::default();

    assert!(shell.set_fingerprint_status(Some(FingerprintStatus::Ready)));
    assert_eq!(
        shell.render_context().status_text().as_deref(),
        Some("Touch fingerprint reader")
    );
    assert_eq!(shell.render_context().inline_input_status_text(), None);
    assert!(!shell.set_fingerprint_status(Some(FingerprintStatus::Ready)));
    assert!(shell.set_fingerprint_status(None));
    assert_eq!(shell.render_context().status_text(), None);
}

#[test]
fn fingerprint_status_does_not_replace_password_placeholder() {
    let mut shell = ShellState::default();

    assert!(shell.set_fingerprint_status(Some(FingerprintStatus::Unavailable)));
    assert_eq!(shell.render_context().inline_input_status_text(), None);
    shell.handle_key(ShellKey::Character('a'));

    assert_eq!(shell.render_context().inline_input_status_text(), None);
}

#[test]
fn fingerprint_limit_prompts_for_password() {
    let mut shell = ShellState::default();

    assert!(shell.set_fingerprint_status(Some(FingerprintStatus::AttemptLimitReached)));
    assert_eq!(
        shell.render_context().status_text().as_deref(),
        Some("Use your password to unlock")
    );
}

#[test]
fn uses_configured_username_override() {
    let shell = ShellState::new_with_username(
        Default::default(),
        None,
        Some(String::from("guest")),
        None,
        true,
    );

    assert_eq!(shell.username_text.as_deref(), Some("guest"));
}

#[test]
fn focus_changes_static_scene_revision() {
    let mut shell = ShellState::default();
    let original = shell.static_scene_revision();

    shell.set_focus(false);

    assert!(shell.static_scene_revision() > original);
}

#[test]
fn applying_theme_changes_static_scene_revision() {
    let mut shell = ShellState::default();
    let original = shell.static_scene_revision();

    shell.apply_theme(Default::default(), None, None, true);

    assert!(shell.static_scene_revision() > original);
}

#[test]
fn applying_theme_updates_clock_format() {
    let mut shell = ShellState::default();
    let theme = ShellTheme {
        clock: ClockTheme {
            format: ClockFormat::TwelveHour,
            ..ShellTheme::default().clock
        },
        date: DateTheme {
            format: DateFormat::Iso,
            ..ShellTheme::default().date
        },
        ..ShellTheme::default()
    };

    shell.apply_theme(theme.clone(), None, None, true);

    assert_eq!(shell.theme.clock.format, ClockFormat::TwelveHour);
    assert_eq!(shell.theme.date.format, DateFormat::Iso);
    assert_eq!(
        shell.clock,
        super::clock::ClockState::current(theme.clock.format, theme.date.format)
    );
}

#[test]
fn typing_refreshes_static_scene_when_placeholder_visibility_changes() {
    let mut shell = ShellState::default();
    let original = shell.static_scene_revision();

    shell.handle_key(ShellKey::Character('a'));

    assert!(shell.static_scene_revision() > original);
}

#[test]
fn typing_more_text_keeps_static_scene_revision() {
    let mut shell = ShellState::default();
    shell.handle_key(ShellKey::Character('a'));
    let after_first_character = shell.static_scene_revision();

    shell.handle_key(ShellKey::Character('b'));

    assert_eq!(shell.static_scene_revision(), after_first_character);
}

#[test]
fn clearing_text_refreshes_static_scene_for_placeholder() {
    let mut shell = ShellState::default();
    shell.handle_key(ShellKey::Character('a'));
    let after_first_character = shell.static_scene_revision();

    shell.handle_key(ShellKey::Backspace);

    assert!(shell.static_scene_revision() > after_first_character);
}

#[test]
fn caps_lock_toggle_does_not_change_static_scene_revision() {
    let mut shell = ShellState::default();
    let original = shell.static_scene_revision();

    assert!(shell.set_caps_lock_active(true));
    assert_eq!(shell.static_scene_revision(), original);
    assert!(shell.caps_lock_active);
    assert!(!shell.set_caps_lock_active(true));
}

#[test]
fn setting_same_avatar_does_not_invalidate_static_scene() {
    let mut shell = ShellState::default();
    let revision = shell.static_scene_revision();
    let avatar = shell.avatar.clone();
    assert!(!shell.set_avatar(avatar));
    assert_eq!(shell.static_scene_revision(), revision);
}

#[test]
fn keyboard_layout_toggle_does_not_change_static_scene_revision() {
    let mut shell = ShellState::default();
    let original = shell.static_scene_revision();

    assert!(shell.set_keyboard_layout_label(Some(String::from("US"))));
    assert_eq!(shell.static_scene_revision(), original);
    assert_eq!(shell.keyboard_layout_label.as_deref(), Some("US"));
    assert!(!shell.set_keyboard_layout_label(Some(String::from("US"))));
}

#[test]
fn weather_widget_requires_location_and_snapshot() {
    let shell = ShellState::new_with_username_and_weather(
        Default::default(),
        None,
        None,
        None,
        true,
        Some(String::from("Riga")),
        None,
        WeatherUnit::Celsius,
        None,
    );

    assert!(shell.weather.is_none());
}

#[test]
fn weather_widget_uses_snapshot_data() {
    let shell = ShellState::new_with_username_and_weather(
        Default::default(),
        None,
        None,
        None,
        true,
        Some(String::from("Riga")),
        Some(WeatherSnapshot {
            temperature_celsius: 7,
            condition: WeatherCondition::Rain,
            fetched_at_unix: 0,
        }),
        WeatherUnit::Celsius,
        None,
    );

    let weather = shell.weather.as_ref().expect("weather widget");
    assert_eq!(weather.location, "Riga");
    assert_eq!(weather.temperature_text, "7°C");
}

#[test]
fn weather_widget_formats_fahrenheit_when_configured() {
    let shell = ShellState::new_with_username_and_weather(
        Default::default(),
        None,
        None,
        None,
        true,
        Some(String::from("Riga")),
        Some(WeatherSnapshot {
            temperature_celsius: 7,
            condition: WeatherCondition::Rain,
            fetched_at_unix: 0,
        }),
        WeatherUnit::Fahrenheit,
        None,
    );

    let weather = shell.weather.as_ref().expect("weather widget");
    assert_eq!(weather.temperature_text, "45°F");
}

#[test]
fn now_playing_widget_uses_snapshot_data() {
    let shell = ShellState::new_with_username_and_widgets(
        Default::default(),
        None,
        None,
        None,
        true,
        None,
        None,
        WeatherUnit::Celsius,
        None,
        Some(NowPlayingSnapshot {
            title: String::from("Northern Attitude"),
            artist: Some(String::from("Noah Kahan")),
            artwork_path: None,
            fetched_at_unix: 0,
        }),
    );

    let now_playing = shell.now_playing.as_ref().expect("now playing widget");
    assert_eq!(now_playing.title, "Northern Attitude");
    assert_eq!(now_playing.artist.as_deref(), Some("Noah Kahan"));
}

#[test]
fn deferred_artwork_applies_only_to_current_path_and_survives_metadata_refresh() {
    use veila_renderer::cover::CoverArtAsset;

    let mut shell = ShellState::new(
        ShellTheme {
            now_playing: crate::NowPlayingTheme {
                enabled: true,
                artwork_enabled: true,
                artwork_position: Some(WidgetPosition {
                    halign: HorizontalAlign::Center,
                    valign: VerticalAlign::Center,
                    x: 0,
                    y: 0,
                    target: WidgetPositionTarget::Screen,
                }),
                ..ShellTheme::default().now_playing
            },
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );
    let first_path = std::path::PathBuf::from("/tmp/veila-first-cover.png");
    let second_path = std::path::PathBuf::from("/tmp/veila-second-cover.png");
    let snapshot = |path: &std::path::Path, title: &str| NowPlayingSnapshot {
        title: title.to_owned(),
        artist: None,
        artwork_path: Some(path.to_path_buf()),
        fetched_at_unix: 0,
    };

    shell.set_now_playing_snapshot(Some(snapshot(&first_path, "Track")));
    assert_eq!(
        shell.pending_now_playing_artwork_path(),
        Some(first_path.as_path())
    );
    shell.set_now_playing_snapshot(Some(snapshot(&second_path, "Track")));
    let artwork_path = std::env::temp_dir().join(format!(
        "veila-deferred-cover-test-{}.png",
        std::process::id()
    ));
    let png = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 10, 73, 68, 65, 84, 120, 156, 99, 0, 1, 0, 0, 5, 0, 1,
        13, 10, 45, 180, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    std::fs::write(&artwork_path, png).expect("write cover");
    let artwork = CoverArtAsset::load(&artwork_path, 32).expect("load cover");
    let _ = std::fs::remove_file(&artwork_path);
    assert!(!shell.set_now_playing_artwork(&first_path, artwork.clone()));
    assert!(shell.set_now_playing_artwork(&second_path, artwork));
    assert!(shell.pending_now_playing_artwork_path().is_none());

    shell.set_now_playing_snapshot(Some(snapshot(&second_path, "Track")));
    assert!(
        shell
            .now_playing
            .as_ref()
            .is_some_and(|data| data.artwork.is_some())
    );
    assert!(shell.pending_now_playing_artwork_path().is_none());

    shell.set_now_playing_snapshot(Some(snapshot(&second_path, "Another track")));
    assert_eq!(
        shell.pending_now_playing_artwork_path(),
        Some(second_path.as_path())
    );
}

#[test]
fn battery_widget_uses_snapshot_data() {
    let shell = ShellState::new_with_username_and_weather(
        Default::default(),
        None,
        None,
        None,
        true,
        None,
        None,
        WeatherUnit::Celsius,
        Some(BatterySnapshot {
            percent: 84,
            charging: false,
        }),
    );

    let battery = shell.battery.as_ref().expect("battery widget");
    assert_eq!(battery.icon, BatteryIcon::Full);
}

#[test]
fn battery_widget_uses_charging_icon_when_charging() {
    let shell = ShellState::new_with_username_and_weather(
        Default::default(),
        None,
        None,
        None,
        true,
        None,
        None,
        WeatherUnit::Celsius,
        Some(BatterySnapshot {
            percent: 12,
            charging: true,
        }),
    );

    let battery = shell.battery.as_ref().expect("battery widget");
    assert_eq!(battery.icon, BatteryIcon::Charging);
}

#[test]
fn updating_now_playing_snapshot_starts_transition_without_static_scene_revision_change() {
    let mut shell = ShellState::new(
        ShellTheme {
            backdrops: Vec::new(),
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );
    let original = shell.static_scene_revision();

    shell.set_now_playing_snapshot(Some(NowPlayingSnapshot {
        title: String::from("Track"),
        artist: Some(String::from("Artist")),
        artwork_path: None,
        fetched_at_unix: 1,
    }));

    assert_eq!(shell.static_scene_revision(), original);
    assert!(shell.now_playing_transition.is_some());
    assert_eq!(
        shell
            .now_playing
            .as_ref()
            .map(|widget| widget.title.as_str()),
        Some("Track")
    );
}

#[test]
fn conditional_now_playing_backdrop_appearing_keeps_static_scene_revision() {
    let mut shell = ShellState::new(
        ShellTheme {
            now_playing: crate::NowPlayingTheme {
                enabled: true,
                ..ShellTheme::default().now_playing
            },
            backdrops: vec![Backdrop {
                mode: BackdropMode::Solid,
                show_when: BackdropShowWhen::NowPlaying,
                color: veila_renderer::ClearColor::opaque(0, 0, 0),
                blur_strength: 0,
                radius: 0,
                border_color: None,
                border_width: 0,
                full_width: false,
                full_height: false,
                inset_top: 0,
                inset_bottom: 0,
                inset_left: 0,
                inset_right: 0,
                width: 120,
                height: 80,
                rotate: 0,
                position: WidgetPosition {
                    halign: HorizontalAlign::Center,
                    valign: VerticalAlign::Center,
                    x: 0,
                    y: 0,
                    target: WidgetPositionTarget::Screen,
                },
                z: 0,
            }],
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );
    let original = shell.static_scene_revision();

    shell.set_now_playing_snapshot(Some(NowPlayingSnapshot {
        title: String::from("Track"),
        artist: Some(String::from("Artist")),
        artwork_path: None,
        fetched_at_unix: 1,
    }));

    assert_eq!(shell.static_scene_revision(), original);
}

#[test]
fn static_scene_cache_variant_ignores_conditional_backdrop_visibility() {
    let mut shell = ShellState::new(
        ShellTheme {
            now_playing: crate::NowPlayingTheme {
                enabled: true,
                ..ShellTheme::default().now_playing
            },
            backdrops: vec![Backdrop {
                mode: BackdropMode::Solid,
                show_when: BackdropShowWhen::NowPlaying,
                color: veila_renderer::ClearColor::opaque(0, 0, 0),
                blur_strength: 0,
                radius: 0,
                border_color: None,
                border_width: 0,
                full_width: false,
                full_height: false,
                inset_top: 0,
                inset_bottom: 0,
                inset_left: 0,
                inset_right: 0,
                width: 120,
                height: 80,
                rotate: 0,
                position: WidgetPosition {
                    halign: HorizontalAlign::Center,
                    valign: VerticalAlign::Center,
                    x: 0,
                    y: 0,
                    target: WidgetPositionTarget::Screen,
                },
                z: 0,
            }],
            layers: vec![VisualLayer {
                kind: LayerKind::Text,
                text: String::from("test"),
                color: veila_renderer::ClearColor::opaque(255, 255, 255),
                background_color: None,
                font_family: None,
                font_weight: None,
                font_style: None,
                font_size: 16,
                width: None,
                height: None,
                padding: 0,
                radius: 0,
                position: WidgetPosition {
                    halign: HorizontalAlign::Center,
                    valign: VerticalAlign::Center,
                    x: 0,
                    y: 0,
                    target: WidgetPositionTarget::Screen,
                },
                z: 0,
            }],
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );
    let hidden_variant = shell
        .static_scene_cache_variant(1)
        .expect("static scene variant");

    shell.set_now_playing_snapshot(Some(NowPlayingSnapshot {
        title: String::from("Track"),
        artist: Some(String::from("Artist")),
        artwork_path: None,
        fetched_at_unix: 1,
    }));

    let visible_variant = shell
        .static_scene_cache_variant(1)
        .expect("static scene variant");
    assert_eq!(visible_variant, hidden_variant);

    shell.focused = false;
    shell.bump_static_scene_revision();
    let unfocused_variant = shell
        .static_scene_cache_variant(1)
        .expect("static scene variant");
    assert_ne!(unfocused_variant, visible_variant);
}

#[test]
fn backdrop_cache_variant_includes_rotation() {
    let mut theme = ShellTheme {
        backdrops: vec![Backdrop {
            mode: BackdropMode::Solid,
            show_when: BackdropShowWhen::Always,
            color: veila_renderer::ClearColor::opaque(0, 0, 0),
            blur_strength: 0,
            radius: 0,
            border_color: None,
            border_width: 0,
            full_width: false,
            full_height: false,
            inset_top: 0,
            inset_bottom: 0,
            inset_left: 0,
            inset_right: 0,
            width: 120,
            height: 80,
            rotate: 0,
            position: WidgetPosition {
                halign: HorizontalAlign::Center,
                valign: VerticalAlign::Center,
                x: 0,
                y: 0,
                target: WidgetPositionTarget::Screen,
            },
            z: 0,
        }],
        ..ShellTheme::default()
    };
    let unrotated = ShellState::new(theme.clone(), None, None, true).backdrop_cache_variant();

    theme.backdrops[0].rotate = 12;
    let rotated = ShellState::new(theme, None, None, true).backdrop_cache_variant();

    assert_ne!(unrotated, rotated);
}

#[test]
fn now_playing_transition_clears_after_fade_duration() {
    let mut shell = ShellState::default();
    shell.set_now_playing_snapshot(Some(NowPlayingSnapshot {
        title: String::from("Track"),
        artist: Some(String::from("Artist")),
        artwork_path: None,
        fetched_at_unix: 1,
    }));

    assert!(shell.now_playing_transition.is_some());
    thread::sleep(Duration::from_millis(500));

    assert!(shell.advance_animated_state());
    assert!(shell.now_playing_transition.is_none());
}

#[test]
fn conditional_now_playing_backdrop_disappearing_after_fade_keeps_static_scene_revision() {
    let mut shell = ShellState::new_with_username_and_widgets(
        ShellTheme {
            now_playing: crate::NowPlayingTheme {
                enabled: true,
                fade_duration_ms: Some(10),
                ..ShellTheme::default().now_playing
            },
            backdrops: vec![Backdrop {
                mode: BackdropMode::Solid,
                show_when: BackdropShowWhen::NowPlaying,
                color: veila_renderer::ClearColor::opaque(0, 0, 0),
                blur_strength: 0,
                radius: 0,
                border_color: None,
                border_width: 0,
                full_width: false,
                full_height: false,
                inset_top: 0,
                inset_bottom: 0,
                inset_left: 0,
                inset_right: 0,
                width: 120,
                height: 80,
                rotate: 0,
                position: WidgetPosition {
                    halign: HorizontalAlign::Center,
                    valign: VerticalAlign::Center,
                    x: 0,
                    y: 0,
                    target: WidgetPositionTarget::Screen,
                },
                z: 0,
            }],
            ..ShellTheme::default()
        },
        None,
        None,
        None,
        true,
        None,
        None,
        WeatherUnit::default(),
        None,
        Some(NowPlayingSnapshot {
            title: String::from("Track"),
            artist: Some(String::from("Artist")),
            artwork_path: None,
            fetched_at_unix: 1,
        }),
    );

    shell.set_now_playing_snapshot(None);
    let after_clear = shell.static_scene_revision();
    thread::sleep(Duration::from_millis(20));

    assert!(shell.advance_animated_state());
    assert_eq!(shell.static_scene_revision(), after_clear);
}

#[test]
fn now_playing_transition_uses_configured_fade_duration() {
    let theme = ShellTheme {
        now_playing: crate::NowPlayingTheme {
            fade_duration_ms: Some(10),
            ..ShellTheme::default().now_playing
        },
        ..ShellTheme::default()
    };
    let mut shell = ShellState::new(theme, None, None, true);
    shell.set_now_playing_snapshot(Some(NowPlayingSnapshot {
        title: String::from("Track"),
        artist: Some(String::from("Artist")),
        artwork_path: None,
        fetched_at_unix: 1,
    }));

    assert!(shell.now_playing_transition.is_some());
    thread::sleep(Duration::from_millis(20));

    assert!(shell.advance_animated_state());
    assert!(shell.now_playing_transition.is_none());
}

#[test]
fn now_playing_transition_requests_active_animation_timer() {
    let mut shell = ShellState::default();
    shell.set_now_playing_snapshot(Some(NowPlayingSnapshot {
        title: String::from("Track"),
        artist: Some(String::from("Artist")),
        artwork_path: None,
        fetched_at_unix: 1,
    }));

    assert!(matches!(
        shell.next_animation_in(Instant::now()),
        Some(timeout) if timeout <= Duration::from_millis(80)
    ));
}

#[test]
fn media_fade_ignores_unrelated_event_wakes_between_animation_phases() {
    let mut shell = ShellState::default();
    shell.theme.clock.enabled = false;
    shell.theme.date.enabled = false;
    shell.set_now_playing_snapshot(Some(NowPlayingSnapshot {
        title: String::from("Track"),
        artist: None,
        artwork_path: None,
        fetched_at_unix: 1,
    }));
    assert_eq!(
        shell.advance_animated_state_update(),
        ShellAnimationUpdate::None
    );
    assert_eq!(
        shell.advance_animated_state_update(),
        ShellAnimationUpdate::None
    );

    let transition = shell.now_playing_transition.as_mut().unwrap();
    transition.started_at -= Duration::from_millis(90);
    assert_eq!(
        shell.advance_animated_state_update(),
        ShellAnimationUpdate::Widget(super::WidgetKind::Media)
    );
    assert_eq!(
        shell.advance_animated_state_update(),
        ShellAnimationUpdate::None
    );
}

#[test]
fn disabled_clock_and_date_leave_idle_shell_without_deadline() {
    let mut shell = ShellState::default();
    shell.theme.clock.enabled = false;
    shell.theme.date.enabled = false;

    assert_eq!(shell.next_animation_in(Instant::now()), None);
}

#[test]
fn weather_updates_keep_the_static_scene_reusable() {
    let mut shell = ShellState::default();
    shell.theme.weather.enabled = true;
    let weather = veila_common::WeatherSnapshot {
        temperature_celsius: 10,
        condition: veila_common::WeatherCondition::ClearDay,
        fetched_at_unix: 0,
    };
    let before = shell.static_scene_revision();
    assert!(shell.set_weather_snapshot(
        Some("Riga".into()),
        Some(weather.clone()),
        veila_common::WeatherUnit::Celsius,
    ));
    assert!(!shell.set_weather_snapshot(
        Some("Riga".into()),
        Some(veila_common::WeatherSnapshot {
            fetched_at_unix: 1,
            ..weather
        }),
        veila_common::WeatherUnit::Celsius,
    ));
    assert!(shell.set_weather_snapshot(None, None, veila_common::WeatherUnit::Celsius));
    assert_eq!(before, shell.static_scene_revision());
}

#[test]
fn battery_snapshots_invalidate_only_when_data_changes() {
    let mut shell = ShellState::default();
    let battery = Some(veila_common::BatterySnapshot {
        percent: 90,
        charging: false,
    });
    let before = shell.static_scene_revision();
    shell.set_battery_snapshot(battery.clone());
    assert!(shell.static_scene_revision() > before);
    let before = shell.static_scene_revision();
    shell.set_battery_snapshot(battery);
    assert_eq!(before, shell.static_scene_revision());
}

#[test]
fn pointer_motion_reveals_hidden_auth_stack_when_enabled() {
    let mut shell = ShellState::new(
        ShellTheme {
            input: InputTheme {
                reveal_on_interaction: true,
                reveal_on_motion: true,
                ..ShellTheme::default().input
            },
            ..ShellTheme::default()
        },
        None,
        None,
        true,
    );
    let original = shell.static_scene_revision();

    assert!(shell.handle_pointer_motion(1280, 720, 40.0, 40.0));

    assert!(shell.input_visible());
    assert_ne!(shell.static_scene_revision(), original);
}
