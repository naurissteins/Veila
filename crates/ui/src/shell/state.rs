use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    time::Instant,
};

use veila_common::{
    BatterySnapshot, InputRevealMode, NowPlayingSnapshot, Secret, WeatherSnapshot, WeatherUnit,
};
use veila_renderer::{RenderScale, avatar::AvatarAsset, cover::CoverArtAsset};

use super::{
    AuthFade, ClockState, NowPlayingTransition, ShellMode, ShellState, ShellStatus, ShellTheme,
    TextLayoutCache,
    avatar::{load_avatar, username_text},
    battery::widget_data as battery_widget_data,
    now_playing::{same_widget_data, widget_data as now_playing_widget_data},
    weather::widget_data,
};

impl ShellState {
    pub fn static_backdrops(&self) -> super::StaticBackdrops {
        super::StaticBackdrops::new(if self.emergency_active() {
            Vec::new()
        } else {
            self.theme.backdrops.clone()
        })
    }

    pub fn backdrop_cache_variant(&self) -> Option<String> {
        self.static_backdrops().variant()
    }

    pub fn backdrop_cache_variant_scaled(&self, scale: u32) -> Option<String> {
        self.backdrop_cache_variant_at_scale(RenderScale::from_integer(scale))
    }

    pub fn backdrop_cache_variant_at_scale(&self, scale: RenderScale) -> Option<String> {
        self.static_backdrops().variant_at_scale(scale)
    }

    pub fn has_visual_layers(&self) -> bool {
        if self.emergency_active() {
            return false;
        }

        !self.theme.layers.is_empty()
    }

    pub fn keyboard_enabled(&self) -> bool {
        if self.emergency_active() {
            return false;
        }

        self.theme.keyboard_enabled
    }

    pub fn static_scene_cache_variant(&self, scale: u32) -> Option<String> {
        self.static_scene_cache_variant_at_scale(RenderScale::from_integer(scale))
    }

    pub fn static_scene_cache_variant_at_scale(&self, scale: RenderScale) -> Option<String> {
        if self.emergency_active() {
            return None;
        }

        if !self.has_visual_layers() {
            return None;
        }
        if let Some(variant) = self.static_scene_variant_cache.borrow().get(&scale.units()) {
            return Some(variant.clone());
        }
        let variant = format!(
            "static-scene:v5:fonts:{}:scale:{}:theme:{:?}:hint:{:?}:reveal-hint:{:?}:username:{:?}:auth-revealed:{}:identity-present:{}:input-present:{}:focused:{}:avatar:{}",
            veila_renderer::text::font_cache_key(),
            if scale.is_integer() {
                format!("{}", scale.units() / 120)
            } else {
                format!("{}/120", scale.units())
            },
            self.theme,
            self.hint_text,
            self.reveal_hint_text,
            self.username_text,
            self.auth_revealed,
            self.identity_present(),
            self.input_present(),
            self.focused,
            self.avatar.cache_key(),
        );
        self.static_scene_variant_cache
            .borrow_mut()
            .insert(scale.units(), variant.clone());
        Some(variant)
    }

    pub(super) fn backdrop_visible(&self, backdrop: &crate::shell::theme::Backdrop) -> bool {
        match backdrop.show_when {
            veila_common::BackdropShowWhen::Always => true,
            veila_common::BackdropShowWhen::Battery => self.battery_data_available(),
            veila_common::BackdropShowWhen::NowPlaying => self.now_playing_widget_visible(),
            veila_common::BackdropShowWhen::Weather => self.weather_widget_visible(),
        }
    }

    pub(super) fn weather_widget_visible(&self) -> bool {
        self.theme.weather.enabled && self.weather.is_some()
    }

    pub(super) fn now_playing_widget_visible(&self) -> bool {
        self.theme.now_playing.enabled
            && (self.now_playing.is_some()
                || self
                    .now_playing_transition
                    .as_ref()
                    .and_then(|transition| transition.previous.as_ref())
                    .is_some())
    }

    pub(super) fn battery_data_available(&self) -> bool {
        self.battery.is_some()
    }

    pub fn new(
        theme: ShellTheme,
        input_placeholder: Option<String>,
        avatar_path: Option<PathBuf>,
        username_enabled: bool,
    ) -> Self {
        Self::new_with_weather(
            theme,
            input_placeholder,
            None,
            avatar_path,
            username_enabled,
            None,
            None,
            WeatherUnit::default(),
            None,
            None,
        )
    }

    pub fn new_with_username(
        theme: ShellTheme,
        input_placeholder: Option<String>,
        username_override: Option<String>,
        avatar_path: Option<PathBuf>,
        username_enabled: bool,
    ) -> Self {
        Self::new_with_weather(
            theme,
            input_placeholder,
            username_override,
            avatar_path,
            username_enabled,
            None,
            None,
            WeatherUnit::default(),
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_username_and_weather(
        theme: ShellTheme,
        input_placeholder: Option<String>,
        username_override: Option<String>,
        avatar_path: Option<PathBuf>,
        username_enabled: bool,
        weather_location: Option<String>,
        weather_snapshot: Option<WeatherSnapshot>,
        weather_unit: WeatherUnit,
        battery_snapshot: Option<BatterySnapshot>,
    ) -> Self {
        Self::new_with_username_and_widgets(
            theme,
            input_placeholder,
            username_override,
            avatar_path,
            username_enabled,
            weather_location,
            weather_snapshot,
            weather_unit,
            battery_snapshot,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_username_and_widgets(
        theme: ShellTheme,
        input_placeholder: Option<String>,
        username_override: Option<String>,
        avatar_path: Option<PathBuf>,
        username_enabled: bool,
        weather_location: Option<String>,
        weather_snapshot: Option<WeatherSnapshot>,
        weather_unit: WeatherUnit,
        battery_snapshot: Option<BatterySnapshot>,
        now_playing_snapshot: Option<NowPlayingSnapshot>,
    ) -> Self {
        Self::new_with_weather(
            theme,
            input_placeholder,
            username_override,
            avatar_path,
            username_enabled,
            weather_location,
            weather_snapshot,
            weather_unit,
            battery_snapshot,
            now_playing_snapshot,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_avatar_and_widgets(
        theme: ShellTheme,
        input_placeholder: Option<String>,
        username_override: Option<String>,
        username_enabled: bool,
        weather_location: Option<String>,
        weather_snapshot: Option<WeatherSnapshot>,
        weather_unit: WeatherUnit,
        battery_snapshot: Option<BatterySnapshot>,
        now_playing_snapshot: Option<NowPlayingSnapshot>,
        avatar: AvatarAsset,
    ) -> Self {
        Self::new_with_weather_and_avatar(
            theme,
            input_placeholder,
            username_override,
            username_enabled,
            weather_location,
            weather_snapshot,
            weather_unit,
            battery_snapshot,
            now_playing_snapshot,
            avatar,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn new_with_weather(
        theme: ShellTheme,
        input_placeholder: Option<String>,
        username_override: Option<String>,
        avatar_path: Option<PathBuf>,
        username_enabled: bool,
        weather_location: Option<String>,
        weather_snapshot: Option<WeatherSnapshot>,
        weather_unit: WeatherUnit,
        battery_snapshot: Option<BatterySnapshot>,
        now_playing_snapshot: Option<NowPlayingSnapshot>,
    ) -> Self {
        Self::new_with_weather_and_avatar(
            theme,
            input_placeholder,
            username_override,
            username_enabled,
            weather_location,
            weather_snapshot,
            weather_unit,
            battery_snapshot,
            now_playing_snapshot,
            load_avatar(avatar_path),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn new_with_weather_and_avatar(
        theme: ShellTheme,
        input_placeholder: Option<String>,
        username_override: Option<String>,
        username_enabled: bool,
        weather_location: Option<String>,
        weather_snapshot: Option<WeatherSnapshot>,
        weather_unit: WeatherUnit,
        battery_snapshot: Option<BatterySnapshot>,
        now_playing_snapshot: Option<NowPlayingSnapshot>,
        avatar: AvatarAsset,
    ) -> Self {
        let reveal_hint_text = theme.reveal.text.clone();
        let auth_revealed = !theme.input.reveal_on_interaction;
        let auth_opacity = if auth_revealed { 100 } else { 0 };
        Self {
            mode: ShellMode::Rich,
            secret: Secret::new(),
            submitted_secret_len: 0,
            input_limit_reached: false,
            secret_selected: false,
            caps_lock_active: false,
            keyboard_layout_label: None,
            battery: battery_widget_data(battery_snapshot),
            power_status_text: None,
            fingerprint_status: None,
            reveal_secret: false,
            auth_revealed,
            auth_opacity,
            auth_fade: None,
            hide_after: theme.input.hide_after,
            auth_hide_deadline: None,
            reveal_on_motion: theme.input.reveal_on_motion,
            reveal_toggle_hovered: false,
            reveal_toggle_pressed: false,
            power_button_hovered: None,
            power_button_pressed: None,
            power_confirmation: None,
            requested_power_action: None,
            static_scene_revision: 1,
            static_scene_variant_cache: RefCell::new(std::collections::HashMap::new()),
            focused: true,
            status: ShellStatus::Idle,
            clock: ClockState::current(theme.clock.format, theme.date.format),
            theme,
            hint_text: input_placeholder
                .filter(|hint| !hint.trim().is_empty())
                .unwrap_or_else(|| String::from("Type your password to unlock")),
            reveal_hint_text,
            username_text: username_text(username_enabled, username_override),
            weather: widget_data(weather_location, weather_snapshot, weather_unit),
            now_playing: now_playing_widget_data(now_playing_snapshot),
            now_playing_transition: None,
            avatar,
            preview_grid_enabled: false,
            text_layout_cache: RefCell::new(TextLayoutCache::default()),
            scaled_render_cache: RefCell::default(),
        }
    }

    pub fn set_avatar(&mut self, avatar: AvatarAsset) -> bool {
        if self.avatar.cache_key() == avatar.cache_key() {
            return false;
        }
        self.avatar = avatar;
        self.bump_static_scene_revision();
        true
    }

    pub fn set_focus(&mut self, focused: bool) {
        if self.focused != focused {
            self.bump_static_scene_revision();
        }
        self.focused = focused;
    }

    pub fn set_caps_lock_active(&mut self, active: bool) -> bool {
        if self.caps_lock_active == active {
            return false;
        }

        self.caps_lock_active = active;
        true
    }

    pub fn set_keyboard_layout_label(&mut self, label: Option<String>) -> bool {
        if self.keyboard_layout_label == label {
            return false;
        }

        self.keyboard_layout_label = label;
        true
    }

    pub fn set_power_status_text(&mut self, text: Option<String>) -> bool {
        if self.power_status_text == text {
            return false;
        }

        self.power_status_text = text;
        true
    }

    pub fn set_fingerprint_status(
        &mut self,
        status: Option<veila_common::FingerprintStatus>,
    ) -> bool {
        if self.fingerprint_status == status {
            return false;
        }

        self.fingerprint_status = status;
        true
    }

    pub fn set_preview_grid_enabled(&mut self, enabled: bool) {
        self.preview_grid_enabled = enabled;
    }

    pub fn set_weather_snapshot(
        &mut self,
        location: Option<String>,
        snapshot: Option<veila_common::WeatherSnapshot>,
        unit: veila_common::WeatherUnit,
    ) -> bool {
        let next = super::weather::widget_data(location, snapshot, unit);
        if self.weather == next {
            return false;
        }
        self.weather = next;
        self.theme.weather.enabled && !self.emergency_active()
    }
    pub fn set_battery_snapshot(&mut self, snapshot: Option<veila_common::BatterySnapshot>) {
        let next = super::battery::widget_data(snapshot);
        if self.battery != next {
            self.battery = next;
            self.bump_static_scene_revision();
        }
    }

    pub fn set_initial_now_playing_snapshot(&mut self, snapshot: NowPlayingSnapshot) -> bool {
        self.now_playing = now_playing_widget_data(Some(snapshot));
        self.now_playing_transition = None;
        self.now_playing.is_some() && self.theme.now_playing.enabled
    }

    pub fn set_now_playing_snapshot(&mut self, snapshot: Option<NowPlayingSnapshot>) {
        let mut next = now_playing_widget_data(snapshot);
        if let (Some(current), Some(next)) = (self.now_playing.as_ref(), next.as_mut())
            && current.artwork_path == next.artwork_path
            && current.title == next.title
            && current.artist == next.artist
        {
            next.artwork = current.artwork.clone();
        }
        if same_widget_data(self.now_playing.as_ref(), next.as_ref()) {
            return;
        }

        self.now_playing_transition = Some(NowPlayingTransition {
            previous: self.now_playing.clone(),
            started_at: std::time::Instant::now(),
            displayed_phase: 0,
        });
        self.now_playing = next;
    }

    pub fn pending_now_playing_artwork_path(&self) -> Option<&Path> {
        if !self.theme.now_playing.enabled
            || !self.theme.now_playing.artwork_enabled
            || self.theme.now_playing.artwork_position.is_none()
        {
            return None;
        }
        let now_playing = self.now_playing.as_ref()?;
        if now_playing.artwork.is_some() {
            return None;
        }
        now_playing.artwork_path.as_deref()
    }

    pub fn set_now_playing_artwork(&mut self, path: &Path, artwork: CoverArtAsset) -> bool {
        let Some(now_playing) = self.now_playing.as_mut() else {
            return false;
        };
        if now_playing.artwork_path.as_deref() != Some(path) || now_playing.artwork.is_some() {
            return false;
        }
        now_playing.artwork = Some(artwork);
        true
    }

    pub fn apply_theme(
        &mut self,
        theme: ShellTheme,
        input_placeholder: Option<String>,
        avatar_path: Option<PathBuf>,
        username_enabled: bool,
    ) {
        self.apply_theme_with_username(
            theme,
            input_placeholder,
            None,
            avatar_path,
            username_enabled,
        );
    }

    pub fn apply_theme_with_username(
        &mut self,
        theme: ShellTheme,
        input_placeholder: Option<String>,
        username_override: Option<String>,
        avatar_path: Option<PathBuf>,
        username_enabled: bool,
    ) {
        self.apply_theme_with_username_and_weather(
            theme,
            input_placeholder,
            username_override,
            avatar_path,
            username_enabled,
            None,
            None,
            WeatherUnit::default(),
            None,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_theme_with_username_and_weather(
        &mut self,
        theme: ShellTheme,
        input_placeholder: Option<String>,
        username_override: Option<String>,
        avatar_path: Option<PathBuf>,
        username_enabled: bool,
        weather_location: Option<String>,
        weather_snapshot: Option<WeatherSnapshot>,
        weather_unit: WeatherUnit,
        battery_snapshot: Option<BatterySnapshot>,
        now_playing_snapshot: Option<NowPlayingSnapshot>,
    ) {
        let reveal_on_interaction = theme.input.reveal_on_interaction;
        self.theme = theme;
        self.hide_after = self.theme.input.hide_after;
        self.reveal_on_motion = self.theme.input.reveal_on_motion;
        self.auth_hide_deadline = None;
        self.scaled_render_cache.get_mut().clear();
        *self.text_layout_cache.get_mut() = TextLayoutCache::default();
        self.clock = ClockState::current(self.theme.clock.format, self.theme.date.format);
        self.hint_text = input_placeholder
            .filter(|hint| !hint.trim().is_empty())
            .unwrap_or_else(|| String::from("Type your password to unlock"));
        self.reveal_hint_text = self.theme.reveal.text.clone();
        self.auth_fade = None;
        if !reveal_on_interaction {
            self.auth_revealed = true;
            self.auth_opacity = 100;
        } else {
            self.auth_opacity = if self.auth_revealed { 100 } else { 0 };
        }
        if !self.theme.eye.enabled {
            self.reveal_secret = false;
            self.reveal_toggle_hovered = false;
            self.reveal_toggle_pressed = false;
        }
        self.username_text = username_text(username_enabled, username_override);
        self.weather = widget_data(weather_location, weather_snapshot, weather_unit);
        self.battery = battery_widget_data(battery_snapshot);
        self.now_playing = now_playing_widget_data(now_playing_snapshot);
        self.now_playing_transition = None;
        self.avatar = load_avatar(avatar_path);
        self.bump_static_scene_revision();
    }

    pub fn static_scene_revision(&self) -> u64 {
        self.static_scene_revision
    }

    pub fn emergency_active(&self) -> bool {
        self.mode == ShellMode::Emergency
    }

    pub fn activate_emergency(&mut self) {
        if self.emergency_active() {
            return;
        }

        self.mode = ShellMode::Emergency;
        self.auth_revealed = true;
        self.auth_opacity = 100;
        self.auth_fade = None;
        self.reveal_secret = false;
        self.reveal_toggle_hovered = false;
        self.reveal_toggle_pressed = false;
        self.bump_static_scene_revision();
    }

    pub(super) fn identity_visible(&self) -> bool {
        self.auth_revealed
            || !self.theme.input.reveal_on_interaction
            || self.theme.input.reveal_mode == InputRevealMode::Input
    }

    pub(super) fn identity_present(&self) -> bool {
        self.identity_visible() || self.auth_fade.is_some()
    }

    pub(super) fn input_visible(&self) -> bool {
        self.auth_revealed || !self.theme.input.reveal_on_interaction
    }

    pub(super) fn input_present(&self) -> bool {
        self.input_visible() || self.auth_fade.is_some()
    }

    pub(super) fn auth_fade_opacity(&self) -> u8 {
        self.auth_opacity
    }

    pub(super) fn set_secret_selected(&mut self, selected: bool) -> bool {
        if self.secret_selected == selected {
            return false;
        }

        self.secret_selected = selected;
        self.bump_static_scene_revision();
        true
    }

    pub(super) fn hidden_reveal_hint(&self) -> Option<&str> {
        (self.theme.reveal.enabled
            && !self.input_visible()
            && matches!(self.status, super::ShellStatus::Idle))
        .then_some(self.reveal_hint_text.as_str())
    }

    pub(super) fn reveal_auth(&mut self) -> bool {
        if let Some(after) = self.hide_after {
            self.auth_hide_deadline = std::time::Instant::now().checked_add(after);
        }
        if self.auth_revealed || !self.theme.input.reveal_on_interaction {
            return false;
        }

        self.auth_revealed = true;
        self.start_auth_fade(100, Instant::now());
        self.bump_static_scene_revision();
        true
    }

    fn start_auth_fade(&mut self, to: u8, now: Instant) {
        if self.theme.input.fade_duration.is_zero() || self.auth_opacity == to {
            self.auth_opacity = to;
            self.auth_fade = None;
            return;
        }

        self.auth_fade = Some(AuthFade {
            from: self.auth_opacity,
            to,
            started_at: now,
        });
    }

    pub(super) fn hide_auth(&mut self) -> bool {
        self.auth_hide_deadline = None;
        if !self.auth_revealed || !self.theme.input.reveal_on_interaction {
            return false;
        }

        self.auth_revealed = false;
        self.reveal_secret = false;
        self.reveal_toggle_hovered = false;
        self.reveal_toggle_pressed = false;
        if self.theme.input.fade_duration.is_zero() || self.auth_opacity == 0 {
            self.auth_opacity = 0;
            self.auth_fade = None;
            self.bump_static_scene_revision();
        } else {
            self.auth_fade = Some(AuthFade {
                from: self.auth_opacity,
                to: 0,
                started_at: Instant::now(),
            });
        }
        true
    }

    pub(super) fn note_auth_activity(&mut self) {
        if !self.auth_revealed {
            return;
        }
        if let Some(after) = self.hide_after {
            self.auth_hide_deadline = std::time::Instant::now().checked_add(after);
        }
    }

    /// Masque le champ si le délai d'inactivité est écoulé.
    pub fn maybe_hide_auth(&mut self, now: std::time::Instant) -> bool {
        // Ne pas masquer pendant une tentative d'authentification.
        if !matches!(self.status, super::ShellStatus::Idle) {
            return false;
        }
        let Some(deadline) = self.auth_hide_deadline else {
            return false;
        };
        if now < deadline {
            return false;
        }
        self.hide_auth()
    }
}
