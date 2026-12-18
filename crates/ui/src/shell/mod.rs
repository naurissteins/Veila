mod animation;
mod avatar;
#[cfg(test)]
mod backdrop_cache_tests;
mod backdrops;
pub use backdrops::StaticBackdrops;
mod battery;
mod clock;
mod emergency;
mod input;
mod now_playing;
mod pointer;
mod render;
mod state;
#[cfg(test)]
mod tests;
mod theme;
mod weather;

// four bytes per character keeps typed secrets inside their reserved buffer
const MAX_SECRET_CHARACTERS: usize = veila_common::SECRET_CAPACITY / 4;

pub use avatar::{has_avatar_candidate, load_avatar, load_cached_avatar};
pub use theme::{
    AvatarTheme, CapsLockTheme, ClockTheme, DateTheme, EyeTheme, InputTheme, NowPlayingTheme,
    PlaceholderTheme, RevealTheme, ShellTheme, StatusTheme, UsernameTheme, WeatherTheme,
};

use std::{cell::RefCell, collections::HashMap, time::Instant};

use battery::BatteryWidgetData;
use clock::ClockState;
use now_playing::NowPlayingWidgetData;
use render::{ScaledRenderCache, TextLayoutCache};
pub use render::{WidgetDamage, WidgetKind, WidgetRegions};
use veila_common::{FingerprintStatus, PowerAction, Secret};
use veila_renderer::avatar::AvatarAsset;
use weather::WeatherWidgetData;

#[derive(Debug, PartialEq, Eq)]
pub enum ShellAction {
    None,
    Submit(Secret),
    CancelAuthentication,
    Power(PowerAction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellAnimationUpdate {
    None,
    AuthDirty,
    Full,
    Widget(WidgetKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellKey {
    Character(char),
    Backspace,
    Enter,
    Escape,
    Clear,
    SelectAll,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ShellStatus {
    Idle,
    Challenge {
        text: String,
        echo: bool,
    },
    Notice {
        text: String,
    },
    Pending {
        started_at: Instant,
        visible_after: Instant,
        shown: bool,
        displayed_phase: u8,
    },
    Rejected {
        retry_until: Option<Instant>,
        displayed_retry_seconds: Option<u64>,
        failed_attempts: Option<u8>,
        message: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShellMode {
    Rich,
    Emergency,
}

#[derive(Debug, Clone)]
struct NowPlayingTransition {
    previous: Option<NowPlayingWidgetData>,
    started_at: Instant,
    displayed_phase: u128,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AuthFade {
    from: u8,
    to: u8,
    started_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PowerConfirmation {
    action: PowerAction,
    expires_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewGrid {
    pub cell_size: i32,
    pub color: veila_renderer::ClearColor,
    pub major_every: i32,
    pub major_color: veila_renderer::ClearColor,
}

#[derive(Debug)]
pub struct ShellState {
    mode: ShellMode,
    secret: Secret,
    submitted_secret_len: usize,
    input_limit_reached: bool,
    secret_selected: bool,
    caps_lock_active: bool,
    keyboard_layout_label: Option<String>,
    battery: Option<BatteryWidgetData>,
    power_status_text: Option<String>,
    fingerprint_status: Option<FingerprintStatus>,
    reveal_secret: bool,
    auth_revealed: bool,
    auth_opacity: u8,
    auth_fade: Option<AuthFade>,
    hide_after: Option<std::time::Duration>,
    auth_hide_deadline: Option<std::time::Instant>,
    reveal_on_motion: bool,
    reveal_toggle_hovered: bool,
    reveal_toggle_pressed: bool,
    power_button_hovered: Option<PowerAction>,
    power_button_pressed: Option<PowerAction>,
    power_confirmation: Option<PowerConfirmation>,
    requested_power_action: Option<PowerAction>,
    static_scene_revision: u64,
    static_scene_variant_cache: RefCell<HashMap<u32, String>>,
    focused: bool,
    status: ShellStatus,
    clock: ClockState,
    theme: ShellTheme,
    hint_text: String,
    reveal_hint_text: String,
    username_text: Option<String>,
    weather: Option<WeatherWidgetData>,
    now_playing: Option<NowPlayingWidgetData>,
    now_playing_transition: Option<NowPlayingTransition>,
    avatar: AvatarAsset,
    preview_grid_enabled: bool,
    text_layout_cache: RefCell<TextLayoutCache>,
    scaled_render_cache: RefCell<ScaledRenderCache>,
}

impl Default for ShellState {
    fn default() -> Self {
        Self::new(ShellTheme::default(), None, None, true)
    }
}
