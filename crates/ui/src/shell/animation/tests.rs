use super::*;
use crate::{ClockTheme, DateTheme, InputTheme, ShellKey, ShellTheme};

fn pending_shell() -> (ShellState, Instant) {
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
    shell.handle_key(ShellKey::Enter);
    let ShellStatus::Pending { started_at, .. } = shell.status else {
        panic!("submitting must start authentication");
    };
    (shell, started_at)
}

#[test]
fn spinner_keeps_advancing_before_and_after_delayed_status() {
    let (mut shell, started_at) = pending_shell();

    for step in 1..=25 {
        let now = started_at + Duration::from_millis(step * 80);
        assert_eq!(
            shell.advance_animated_state_at(now),
            ShellAnimationUpdate::AuthDirty,
            "spinner stalled at step {step}"
        );
        assert_eq!(
            shell.next_animation_in(now),
            Some(if step == 12 {
                Duration::from_millis(40)
            } else {
                Duration::from_millis(80)
            })
        );
        assert!(matches!(
            shell.status,
            ShellStatus::Pending { shown, .. } if shown == (step >= 13)
        ));
        assert_eq!(
            shell.advance_animated_state_at(now),
            ShellAnimationUpdate::None
        );
    }
}

#[test]
fn delayed_status_appears_between_spinner_frames() {
    let (mut shell, started_at) = pending_shell();
    shell.advance_animated_state_at(started_at + Duration::from_millis(960));

    let now = started_at + Duration::from_secs(1);
    assert_eq!(
        shell.advance_animated_state_at(now),
        ShellAnimationUpdate::AuthDirty
    );
    assert_eq!(
        shell.render_context().inline_input_status_text().as_deref(),
        Some("Checking...")
    );
    assert_eq!(
        shell.next_animation_in(now),
        Some(Duration::from_millis(40))
    );
}

fn fade_shell(duration_ms: u64) -> ShellState {
    let theme = ShellTheme {
        clock: ClockTheme {
            enabled: false,
            ..ShellTheme::default().clock
        },
        date: DateTheme {
            enabled: false,
            ..ShellTheme::default().date
        },
        input: InputTheme {
            reveal_on_interaction: true,
            fade_duration: Duration::from_millis(duration_ms),
            ..ShellTheme::default().input
        },
        ..ShellTheme::default()
    };
    ShellState::new(theme, None, None, true)
}

#[test]
fn idle_auth_hide_deadline_wakes_the_event_loop() {
    let mut shell = fade_shell(100);
    let now = Instant::now();
    let deadline = now + Duration::from_secs(1);
    shell.auth_hide_deadline = Some(deadline);

    assert_eq!(shell.next_animation_in(now), Some(Duration::from_secs(1)));
    assert_eq!(shell.next_animation_in(deadline), Some(Duration::ZERO));

    let (mut pending, started_at) = pending_shell();
    pending.auth_hide_deadline = Some(started_at);
    assert_eq!(
        pending.next_animation_in(started_at),
        Some(Duration::from_millis(80))
    );
}

#[test]
fn auth_fade_in_and_out_interpolate_opacity_and_schedule_frames() {
    let mut shell = fade_shell(100);
    shell.handle_key(ShellKey::Character('a'));
    let fade = shell.auth_fade.expect("reveal starts a fade");
    assert_eq!((fade.from, fade.to), (0, 100));
    assert_eq!(shell.auth_fade_opacity(), 0);
    let started_at = fade.started_at;

    assert_eq!(
        shell.next_animation_in(started_at),
        Some(Duration::from_millis(16))
    );
    assert_eq!(
        shell.advance_animated_state_at(started_at),
        ShellAnimationUpdate::None
    );
    assert_eq!(
        shell.advance_animated_state_at(started_at + Duration::from_millis(50)),
        ShellAnimationUpdate::AuthDirty
    );
    assert_eq!(shell.auth_fade_opacity(), 50);
    assert!(shell.input_present());
    assert_eq!(
        shell.next_animation_in(started_at + Duration::from_millis(50)),
        Some(Duration::from_millis(16))
    );
    assert_eq!(
        shell.advance_animated_state_at(started_at + Duration::from_millis(100)),
        ShellAnimationUpdate::AuthDirty
    );
    assert_eq!(shell.auth_fade_opacity(), 100);
    assert!(shell.auth_fade.is_none());
    assert!(shell.input_present());
    assert!(
        shell
            .next_animation_in(started_at + Duration::from_millis(100))
            .is_none()
    );

    let revision = shell.static_scene_revision();
    assert!(shell.hide_auth());
    assert!(!shell.input_visible());
    assert!(shell.input_present());
    assert_eq!(shell.static_scene_revision(), revision);
    assert_eq!(shell.auth_fade_opacity(), 100);
    let fade = shell.auth_fade.expect("hide starts a fade");
    assert_eq!((fade.from, fade.to), (100, 0));
    let hide_started_at = fade.started_at;

    assert_eq!(
        shell.advance_animated_state_at(hide_started_at + Duration::from_millis(50)),
        ShellAnimationUpdate::AuthDirty
    );
    assert_eq!(shell.auth_fade_opacity(), 50);
    assert!(shell.input_present());
    assert_eq!(
        shell.advance_animated_state_at(hide_started_at + Duration::from_millis(100)),
        ShellAnimationUpdate::Full
    );
    assert_eq!(shell.auth_fade_opacity(), 0);
    assert!(shell.auth_fade.is_none());
    assert!(!shell.input_present());
    assert!(shell.static_scene_revision() > revision);
}

#[test]
fn zero_fade_duration_keeps_input_changes_instant() {
    let mut shell = fade_shell(0);
    shell.handle_key(ShellKey::Character('a'));
    assert_eq!(shell.auth_fade_opacity(), 100);
    assert!(shell.auth_fade.is_none());

    let revision = shell.static_scene_revision();
    assert!(shell.hide_auth());
    assert_eq!(shell.auth_fade_opacity(), 0);
    assert!(shell.auth_fade.is_none());
    assert!(!shell.input_present());
    assert!(shell.static_scene_revision() > revision);
}

#[test]
fn rejected_password_stops_spinner_and_keeps_retry_timer() {
    let (mut shell, started_at) = pending_shell();
    shell.advance_animated_state_at(started_at + Duration::from_millis(80));
    shell.authentication_rejected(Some(2_000), Some(1));
    let ShellStatus::Rejected {
        retry_until: Some(retry_until),
        ..
    } = shell.status
    else {
        panic!("rejected authentication must retain backoff");
    };

    assert!(shell.pending_spinner_phase().is_none());
    assert_eq!(
        shell.next_animation_in(retry_until - Duration::from_millis(1_500)),
        Some(Duration::from_millis(500))
    );
}
