use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::{ShellAnimationUpdate, ShellState, ShellStatus, avatar::current_retry_seconds};

const DEFAULT_NOW_PLAYING_FADE_DURATION_MS: u64 = 450;
const ACTIVE_ANIMATION_POLL_INTERVAL_MS: u64 = 80;
const AUTH_FADE_FRAME_INTERVAL_MS: u64 = 16;

#[cfg(test)]
mod tests;

impl ShellState {
    pub fn advance_animated_state(&mut self) -> bool {
        self.advance_animated_state_update() != ShellAnimationUpdate::None
    }

    pub fn advance_animated_state_update(&mut self) -> ShellAnimationUpdate {
        self.advance_animated_state_at(Instant::now())
    }

    pub(super) fn advance_animated_state_at(&mut self, now: Instant) -> ShellAnimationUpdate {
        let header_changed =
            (self.theme.clock.enabled || self.theme.date.enabled) && self.clock.refresh();
        let indicators_changed = self.clear_expired_power_confirmation(now);
        let fade_duration = self.now_playing_fade_duration();
        let mut media_changed = false;
        if let Some(transition) = self.now_playing_transition.as_mut() {
            let elapsed = transition.started_at.elapsed();
            if elapsed >= fade_duration {
                self.now_playing_transition = None;
                media_changed = true;
            } else {
                let phase = elapsed.as_millis() / u128::from(ACTIVE_ANIMATION_POLL_INTERVAL_MS);
                if phase != transition.displayed_phase {
                    transition.displayed_phase = phase;
                    media_changed = true;
                }
            }
        }
        let widget_update =
            widget_animation_update(header_changed, media_changed, indicators_changed);
        let auth_update = self.advance_auth_fade_at(now);
        if let ShellStatus::Pending {
            started_at,
            visible_after,
            shown,
            displayed_phase,
            ..
        } = &mut self.status
        {
            let status_became_visible = !*shown && now >= *visible_after;
            if status_became_visible {
                *shown = true;
            }
            // The spinner is visible immediately, independently of the delayed status text.
            let phase = spinner_phase(*started_at, now);
            let phase_changed = phase != *displayed_phase;
            *displayed_phase = phase;
            let status_update = if widget_update != ShellAnimationUpdate::None {
                ShellAnimationUpdate::Full
            } else if phase_changed || status_became_visible {
                ShellAnimationUpdate::AuthDirty
            } else {
                ShellAnimationUpdate::None
            };
            return merge_animation_updates(status_update, auth_update);
        }
        let ShellStatus::Rejected {
            retry_until,
            displayed_retry_seconds,
            ..
        } = &mut self.status
        else {
            return merge_animation_updates(widget_update, auth_update);
        };

        let next_display = retry_until.and_then(current_retry_seconds);
        if *displayed_retry_seconds == next_display {
            return merge_animation_updates(widget_update, auth_update);
        }

        *displayed_retry_seconds = next_display;
        if next_display.is_none() {
            self.clear_rejected_state();
            self.status = ShellStatus::Idle;
        }

        ShellAnimationUpdate::Full
    }

    fn advance_auth_fade_at(&mut self, now: Instant) -> ShellAnimationUpdate {
        let Some(fade) = self.auth_fade else {
            return ShellAnimationUpdate::None;
        };
        let duration = self.theme.input.fade_duration;
        let elapsed = now.saturating_duration_since(fade.started_at);
        if elapsed >= duration {
            self.auth_fade = None;
            self.auth_opacity = fade.to;
            if fade.to == 0 {
                self.bump_static_scene_revision();
                return ShellAnimationUpdate::Full;
            }
            return ShellAnimationUpdate::AuthDirty;
        }
        let progress = ((elapsed.as_micros() * 100) / duration.as_micros()) as i32;
        let from = i32::from(fade.from);
        let to = i32::from(fade.to);
        let opacity = (from + ((to - from) * progress) / 100).clamp(0, 100) as u8;
        if opacity == self.auth_opacity {
            ShellAnimationUpdate::None
        } else {
            self.auth_opacity = opacity;
            ShellAnimationUpdate::AuthDirty
        }
    }

    pub(super) fn pending_spinner_phase(&self) -> Option<u8> {
        let ShellStatus::Pending { started_at, .. } = &self.status else {
            return None;
        };

        Some(spinner_phase(*started_at, Instant::now()))
    }

    pub fn next_animation_in(&self, now: Instant) -> Option<Duration> {
        let next_minute = (self.theme.clock.enabled || self.theme.date.enabled).then(|| {
            let since_epoch = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            Duration::from_secs(60 - since_epoch.as_secs() % 60)
                .saturating_sub(Duration::from_nanos(u64::from(since_epoch.subsec_nanos())))
        });
        let pending = match self.status {
            ShellStatus::Pending {
                started_at,
                visible_after,
                shown,
                ..
            } => {
                let phase_nanos = u128::from(ACTIVE_ANIMATION_POLL_INTERVAL_MS) * 1_000_000;
                let elapsed_nanos = now.saturating_duration_since(started_at).as_nanos();
                let next_phase =
                    Duration::from_nanos((phase_nanos - elapsed_nanos % phase_nanos) as u64);
                Some(if shown {
                    next_phase
                } else {
                    next_phase.min(visible_after.saturating_duration_since(now))
                })
            }
            _ => None,
        };
        let retry = match self.status {
            ShellStatus::Rejected {
                retry_until: Some(retry_until),
                ..
            } => {
                let remaining = retry_until.saturating_duration_since(now);
                let nanosecond_remainder = remaining.subsec_nanos();
                Some(if remaining.is_zero() {
                    Duration::ZERO
                } else if nanosecond_remainder == 0 {
                    Duration::from_secs(1)
                } else {
                    Duration::from_nanos(u64::from(nanosecond_remainder))
                })
            }
            _ => None,
        };
        let fade = self.now_playing_transition.as_ref().map(|transition| {
            let elapsed = now.saturating_duration_since(transition.started_at);
            let phase_nanos = u128::from(ACTIVE_ANIMATION_POLL_INTERVAL_MS) * 1_000_000;
            let phase_remaining =
                Duration::from_nanos((phase_nanos - elapsed.as_nanos() % phase_nanos) as u64);
            self.now_playing_fade_duration()
                .saturating_sub(elapsed)
                .min(phase_remaining)
        });
        let auth_fade = self.auth_fade.as_ref().map(|fade| {
            let remaining =
                (fade.started_at + self.theme.input.fade_duration).saturating_duration_since(now);
            remaining.min(Duration::from_millis(AUTH_FADE_FRAME_INTERVAL_MS))
        });
        let auth_hide = self
            .auth_hide_deadline
            .filter(|_| matches!(self.status, ShellStatus::Idle))
            .map(|deadline| deadline.saturating_duration_since(now));
        let confirmation = self
            .power_confirmation
            .map(|confirmation| confirmation.expires_at.saturating_duration_since(now));

        [
            next_minute,
            pending,
            retry,
            fade,
            auth_fade,
            auth_hide,
            confirmation,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    pub(super) fn now_playing_fade_progress(&self) -> Option<u8> {
        let transition = self.now_playing_transition.as_ref()?;
        let fade_duration = self.now_playing_fade_duration();
        let elapsed = transition.started_at.elapsed();
        let clamped = elapsed.min(fade_duration);
        Some(
            ((clamped.as_millis() * 100) / fade_duration.as_millis()).min(u128::from(u8::MAX))
                as u8,
        )
    }

    fn now_playing_fade_duration(&self) -> Duration {
        Duration::from_millis(
            self.theme
                .now_playing
                .fade_duration_ms
                .unwrap_or(DEFAULT_NOW_PLAYING_FADE_DURATION_MS)
                .clamp(1, 10_000),
        )
    }
}

fn merge_animation_updates(
    first: ShellAnimationUpdate,
    second: ShellAnimationUpdate,
) -> ShellAnimationUpdate {
    use ShellAnimationUpdate::{AuthDirty, Full, None, Widget};
    match (first, second) {
        (None, update) | (update, None) => update,
        (Full, _) | (_, Full) => Full,
        (AuthDirty, AuthDirty) => AuthDirty,
        (Widget(left), Widget(right)) if left == right => Widget(left),
        _ => Full,
    }
}

fn widget_animation_update(header: bool, media: bool, indicators: bool) -> ShellAnimationUpdate {
    match (header, media, indicators) {
        (false, false, false) => ShellAnimationUpdate::None,
        (true, false, false) => ShellAnimationUpdate::Widget(super::WidgetKind::Header),
        (false, true, false) => ShellAnimationUpdate::Widget(super::WidgetKind::Media),
        (false, false, true) => ShellAnimationUpdate::Widget(super::WidgetKind::Indicators),
        _ => ShellAnimationUpdate::Full,
    }
}

fn spinner_phase(started_at: Instant, now: Instant) -> u8 {
    ((now.saturating_duration_since(started_at).as_millis()
        / u128::from(ACTIVE_ANIMATION_POLL_INTERVAL_MS))
        % 8) as u8
}
