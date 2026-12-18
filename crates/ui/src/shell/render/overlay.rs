use veila_renderer::{
    ClearColor, FrameSize, PixelBuffer,
    icon::IconStyle,
    shape::{PillStyle, Rect, fill_rect},
    text::{TextBlock, TextStyle},
};

use super::super::ShellStatus;
use super::{
    RenderContext, SceneLayout,
    layers::STARTUP_TEXT_BUDGET,
    layout::{SceneMetrics, hero_block_x},
    model::{AuthGroup, LayoutRole, SceneSection, SceneWidget},
    widgets::{
        InputRightAdornment, InputWidget, draw_avatar_widget, draw_block, draw_centered_block,
        draw_clock_widget, draw_input_content, draw_input_shell, draw_weather_icon,
        input_toggle_hitbox,
    },
};

impl RenderContext<'_> {
    pub(super) fn render_auth_dirty_overlay(&self, buffer: &mut impl PixelBuffer) {
        if self.shell.emergency_active() {
            self.render_emergency_dynamic_overlay(buffer);
            return;
        }
        let layout = self.scene_layout(buffer.size());
        self.render_auth_or_input_group(buffer, &layout, true);
        self.render_floating_input_widgets(buffer, &layout, true);
    }

    pub(super) fn render_header_widget_group(&self, buffer: &mut impl PixelBuffer) {
        let layout = self.scene_layout(buffer.size());
        self.render_role(
            buffer,
            &layout,
            LayoutRole::Hero,
            layout.anchors.hero_y,
            true,
        );
        self.render_floating_header_widgets(buffer, &layout);
    }

    pub fn render(&self, buffer: &mut impl PixelBuffer) {
        if self.shell.emergency_active() {
            self.render_emergency(buffer);
            return;
        }

        buffer.clear(self.theme.background);
        self.render_overlay(buffer);
    }

    pub fn render_overlay(&self, buffer: &mut impl PixelBuffer) {
        if self.shell.emergency_active() {
            self.render_emergency_overlay(buffer);
            return;
        }

        self.render_static_backdrops(buffer);
        self.render_static_overlay(buffer);
        self.render_dynamic_overlay(buffer);
    }

    pub fn render_static_overlay(&self, buffer: &mut impl PixelBuffer) {
        self.render_static_overlay_with_layer_budget(buffer, None);
    }

    pub(super) fn render_startup_static_overlay(&self, buffer: &mut impl PixelBuffer) -> bool {
        self.render_static_overlay_with_layer_budget(buffer, Some(STARTUP_TEXT_BUDGET))
    }

    pub fn render_static_overlay_without_layers(&self, buffer: &mut impl PixelBuffer) {
        self.render_static_overlay_with_layer_budget(buffer, Some(0));
    }

    fn render_static_overlay_with_layer_budget(
        &self,
        buffer: &mut impl PixelBuffer,
        startup_budget: Option<usize>,
    ) -> bool {
        if self.shell.emergency_active() {
            self.render_emergency_static_overlay(buffer);
            return true;
        }

        let complete = self.render_layers(buffer, startup_budget);
        let layout = self.scene_layout(buffer.size());
        self.render_identity_group(buffer, &layout, false);
        self.render_floating_identity_widgets(buffer, &layout);
        self.render_floating_input_widgets(buffer, &layout, false);
        self.render_role(
            buffer,
            &layout,
            LayoutRole::Hero,
            layout.anchors.hero_y,
            false,
        );
        self.render_auth_or_input_group(buffer, &layout, false);
        self.render_role(
            buffer,
            &layout,
            LayoutRole::Footer,
            layout.anchors.footer_y,
            false,
        );
        complete
    }

    pub fn render_dynamic_overlay(&self, buffer: &mut impl PixelBuffer) {
        if self.shell.emergency_active() {
            self.render_emergency_dynamic_overlay(buffer);
            return;
        }

        self.render_dynamic_backdrops(buffer);
        let layout = self.scene_layout(buffer.size());
        self.render_identity_group(buffer, &layout, true);
        self.render_role(
            buffer,
            &layout,
            LayoutRole::Hero,
            layout.anchors.hero_y,
            true,
        );
        self.render_auth_or_input_group(buffer, &layout, true);
        self.render_role(
            buffer,
            &layout,
            LayoutRole::Footer,
            layout.anchors.footer_y,
            true,
        );
        self.render_floating_header_widgets(buffer, &layout);
        self.render_floating_input_widgets(buffer, &layout, true);
        self.render_floating_weather_widgets(buffer, &layout);
        self.render_now_playing_widget(buffer, &layout);
        self.render_top_right_indicators(buffer);
        self.render_preview_grid_overlay(buffer);
    }

    fn render_role(
        &self,
        buffer: &mut impl PixelBuffer,
        layout: &SceneLayout,
        role: LayoutRole,
        start_y: i32,
        dynamic: bool,
    ) {
        let mut y = start_y;

        for section in layout.model.sections_for_role(role) {
            self.render_section(buffer, layout.metrics, section, y, dynamic);
            y += section.height(layout.metrics, &self.shell.status) + section.gap_after;
        }
    }

    fn render_identity_group(
        &self,
        buffer: &mut impl PixelBuffer,
        layout: &SceneLayout,
        dynamic: bool,
    ) {
        let Some(start_y) = layout.anchors.identity_y else {
            return;
        };

        let mut y = start_y;
        for section in layout.model.sections_for_auth_group(AuthGroup::Identity) {
            self.render_section(buffer, layout.metrics, section, y, dynamic);
            y += section.height(layout.metrics, &self.shell.status) + section.gap_after;
        }
    }

    fn render_auth_or_input_group(
        &self,
        buffer: &mut impl PixelBuffer,
        layout: &SceneLayout,
        dynamic: bool,
    ) {
        if layout.anchors.identity_y.is_some() {
            let mut y = layout.anchors.auth_y;
            for section in layout.model.sections_for_auth_group(AuthGroup::Input) {
                self.render_section(buffer, layout.metrics, section, y, dynamic);
                y += section.height(layout.metrics, &self.shell.status) + section.gap_after;
            }
        } else {
            self.render_role(
                buffer,
                layout,
                LayoutRole::Auth,
                layout.anchors.auth_y,
                dynamic,
            );
        }
    }

    fn render_floating_header_widgets(&self, buffer: &mut impl PixelBuffer, layout: &SceneLayout) {
        if let Some((rect, clock)) = layout.floating_clock.as_ref() {
            draw_clock_widget(buffer, rect.x, rect.y, clock);
        }
        if let Some((rect, date)) = layout.floating_date.as_ref() {
            draw_block(buffer, rect.x, rect.y, date);
        }
    }

    fn render_floating_identity_widgets(
        &self,
        buffer: &mut impl PixelBuffer,
        layout: &SceneLayout,
    ) {
        if let Some(rect) = layout.floating_avatar {
            let size = layout.metrics.avatar_size;
            draw_avatar_widget(
                buffer,
                &self.shell.avatar,
                rect.x + size / 2,
                rect.y,
                size as u32,
                self.avatar_style(),
            );
        }
        if let Some((rect, username)) = layout.floating_username.as_ref() {
            draw_block(buffer, rect.x, rect.y, username);
        }
    }

    fn render_floating_input_widgets(
        &self,
        buffer: &mut impl PixelBuffer,
        layout: &SceneLayout,
        dynamic: bool,
    ) {
        if let Some(rect) = layout.floating_input {
            let placeholder = layout.floating_input_placeholder.clone();
            self.render_input_widget(buffer, rect, placeholder, dynamic);
        }
        if dynamic && let Some((rect, status)) = layout.floating_status.as_ref() {
            draw_block(buffer, rect.x, rect.y, status);
        }
    }

    pub(super) fn render_floating_weather_widgets(
        &self,
        buffer: &mut impl PixelBuffer,
        layout: &SceneLayout,
    ) {
        let Some(weather) = layout.floating_weather.as_ref() else {
            return;
        };

        if let Some(icon) = weather.icon
            && let Some(position) = self.theme.weather.icon_position
        {
            let rect = self.positioned_rect(buffer.size(), position, icon.size, icon.size);
            draw_weather_icon(buffer, rect.x, rect.y, icon.asset, icon.size, icon.opacity);
        }

        if let Some(temperature) = weather.temperature.as_ref()
            && let Some(position) = self.theme.weather.temperature_position
        {
            let rect = self.positioned_rect(
                buffer.size(),
                position,
                temperature.width as i32,
                temperature.height as i32,
            );
            draw_block(buffer, rect.x, rect.y, temperature);
        }

        if let Some(location) = weather.location.as_ref()
            && let Some(position) = self.theme.weather.location_position
        {
            let rect = self.positioned_rect(
                buffer.size(),
                position,
                location.width as i32,
                location.height as i32,
            );
            draw_block(buffer, rect.x, rect.y, location);
        }
    }

    fn render_preview_grid_overlay(&self, buffer: &mut impl PixelBuffer) {
        if !self.shell.preview_grid_enabled {
            return;
        }

        let Some(grid) = self.theme.grid else {
            return;
        };

        let width = buffer.size().width as i32;
        let height = buffer.size().height as i32;
        let center_x = width / 2;
        let center_y = height / 2;

        let mut x = center_x;
        let mut index = 0;
        while x < width {
            self.draw_grid_vertical_line(buffer, x, height, index, grid);
            index += 1;
            x += grid.cell_size;
        }

        let mut x = center_x - grid.cell_size;
        let mut index = 1;
        while x >= 0 {
            self.draw_grid_vertical_line(buffer, x, height, index, grid);
            index += 1;
            x -= grid.cell_size;
        }

        let mut y = center_y;
        let mut index = 0;
        while y < height {
            self.draw_grid_horizontal_line(buffer, y, width, index, grid);
            index += 1;
            y += grid.cell_size;
        }

        let mut y = center_y - grid.cell_size;
        let mut index = 1;
        while y >= 0 {
            self.draw_grid_horizontal_line(buffer, y, width, index, grid);
            index += 1;
            y -= grid.cell_size;
        }
    }

    fn draw_grid_vertical_line(
        &self,
        buffer: &mut impl PixelBuffer,
        x: i32,
        height: i32,
        index: i32,
        grid: crate::shell::PreviewGrid,
    ) {
        fill_rect(
            buffer,
            Rect::new(x, 0, 1, height),
            if index % grid.major_every == 0 {
                grid.major_color
            } else {
                grid.color
            },
        );
    }

    fn draw_grid_horizontal_line(
        &self,
        buffer: &mut impl PixelBuffer,
        y: i32,
        width: i32,
        index: i32,
        grid: crate::shell::PreviewGrid,
    ) {
        fill_rect(
            buffer,
            Rect::new(0, y, width, 1),
            if index % grid.major_every == 0 {
                grid.major_color
            } else {
                grid.color
            },
        );
    }

    pub(super) fn auth_dirty_rect(&self, size: FrameSize) -> Option<Rect> {
        let layout = self.scene_layout(size);
        let mut dirty = None;

        dirty = union_rect(dirty, layout.floating_input.map(auth_dirty_padding));
        if let Some((rect, _)) = layout.floating_status.as_ref() {
            dirty = union_rect(dirty, Some(*rect));
        }

        let sections = if layout.anchors.identity_y.is_some() {
            layout
                .model
                .sections_for_auth_group(AuthGroup::Input)
                .collect::<Vec<_>>()
        } else {
            layout
                .model
                .sections_for_role(LayoutRole::Auth)
                .collect::<Vec<_>>()
        };
        let mut y = layout.anchors.auth_y;
        for section in sections {
            match &section.widget {
                SceneWidget::Input(_) => {
                    dirty = union_rect(
                        dirty,
                        Some(auth_dirty_padding(layout.metrics.input_rect(y))),
                    );
                }
                SceneWidget::Status(block) => {
                    dirty = union_rect(
                        dirty,
                        Some(Rect::new(
                            layout.metrics.auth_center_x - block.width as i32 / 2,
                            y,
                            block.width as i32,
                            block.height as i32,
                        )),
                    );
                }
                _ => {}
            }
            y += section.height(layout.metrics, &self.shell.status) + section.gap_after;
        }

        dirty
            .map(|rect| rect.inflated(12))
            .map(|rect| rect.clipped_to(size.width as i32, size.height as i32))
            .filter(|rect| !rect.is_empty())
    }

    fn render_section(
        &self,
        buffer: &mut impl PixelBuffer,
        metrics: SceneMetrics,
        section: &SceneSection,
        y: i32,
        dynamic: bool,
    ) {
        match &section.widget {
            SceneWidget::Clock(block) if dynamic => {
                let backdrop_center_x = self
                    .theme
                    .clock
                    .center_in_layer
                    .then(|| self.first_backdrop_center_x(buffer.size()))
                    .flatten();
                let x = hero_block_x(
                    buffer.size().width as i32,
                    block.width(),
                    self.theme.clock.alignment,
                    backdrop_center_x,
                    self.theme.clock.offset_x,
                );
                draw_clock_widget(buffer, x, y, block);
            }
            SceneWidget::Date(block) | SceneWidget::Status(block) if dynamic => {
                if matches!(section.widget, SceneWidget::Status(_)) {
                    draw_centered_block(buffer, metrics.auth_center_x, y, block);
                } else {
                    let backdrop_center_x = self
                        .theme
                        .clock
                        .center_in_layer
                        .then(|| self.first_backdrop_center_x(buffer.size()))
                        .flatten();
                    let x = hero_block_x(
                        buffer.size().width as i32,
                        block.width as i32,
                        self.theme.clock.alignment,
                        backdrop_center_x,
                        self.theme.clock.offset_x,
                    );
                    draw_block(buffer, x, y, block);
                }
            }
            SceneWidget::Username(block) if !dynamic => {
                draw_centered_block(
                    buffer,
                    metrics.auth_center_x,
                    y + self.theme.username.offset_y.unwrap_or(0),
                    block,
                );
            }
            SceneWidget::Avatar if !dynamic && self.theme.avatar.enabled => {
                draw_avatar_widget(
                    buffer,
                    &self.shell.avatar,
                    metrics.auth_center_x,
                    y + self.theme.avatar.offset_y.unwrap_or(0),
                    metrics.avatar_size as u32,
                    self.avatar_style(),
                );
            }
            SceneWidget::Input(placeholder) => {
                self.render_input_widget(
                    buffer,
                    metrics.input_rect(y),
                    placeholder.clone(),
                    dynamic,
                );
            }
            _ => {}
        }
    }

    fn render_input_widget(
        &self,
        buffer: &mut impl PixelBuffer,
        rect: Rect,
        placeholder: Option<veila_renderer::text::TextBlock>,
        dynamic: bool,
    ) {
        if !dynamic {
            return;
        }
        let fade = self.shell.auth_fade_opacity();
        if fade == 0 {
            return;
        }
        let revealed_secret = if (self.shell.reveal_secret || self.shell.challenge_echo_on())
            && !self.shell.secret.is_empty()
        {
            Some(self.text_layout_cache.borrow().revealed_secret_block(
                self.shell.secret.expose(),
                fade_text_style(self.revealed_secret_text_style(), fade),
                rect.width.saturating_sub(92) as u32,
            ))
        } else {
            None
        };
        let inline_status = self.inline_input_status_text().map(|text| {
            self.text_layout_cache.borrow_mut().input_status_block(
                &text,
                fade_text_style(self.input_status_text_style(), fade),
                rect.width.saturating_sub(92) as u32,
            )
        });
        let right_adornment = if matches!(self.shell.status, ShellStatus::Challenge { .. }) {
            InputRightAdornment::None
        } else if let Some(phase) = self.shell.pending_spinner_phase() {
            InputRightAdornment::Spinner {
                phase,
                style: self.toggle_style(),
            }
        } else if self.shell.caps_lock_active && self.theme.caps_lock.enabled {
            InputRightAdornment::CapsLock {
                style: self.caps_lock_icon_style(),
            }
        } else if self.theme.eye.enabled {
            InputRightAdornment::Toggle {
                hovered: self.shell.reveal_toggle_hovered,
                pressed: self.shell.reveal_toggle_pressed,
                reveal_secret: self.shell.reveal_secret,
                style: self.toggle_style(),
            }
        } else {
            InputRightAdornment::None
        };
        let right_adornment = fade_right_adornment(right_adornment, fade);
        let placeholder = placeholder.map(|mut block| {
            fade_text_block(&mut block, fade);
            block
        });
        let mut shell_style = self.input_style();
        let mut mask_style = self.mask_style();
        if fade < 100 {
            shell_style = fade_pill_style(shell_style, fade);
            mask_style.bullet = fade_color(mask_style.bullet, fade);
        }
        let widget = InputWidget {
            rect,
            secret_len: self.shell.displayed_secret_len(),
            focused: self.shell.focused,
            shell_style,
            mask_style,
            placeholder,
            revealed_secret,
            inline_status,
            right_adornment,
        };
        draw_input_shell(buffer, widget.rect, widget.shell_style);
        draw_input_content(buffer, &widget, fade);
    }

    pub(crate) fn reveal_toggle_rect_for_frame(
        &self,
        frame_width: i32,
        frame_height: i32,
    ) -> veila_renderer::shape::Rect {
        let layout = self.scene_layout(FrameSize::new(
            frame_width.max(1) as u32,
            frame_height.max(1) as u32,
        ));
        if let Some(rect) = layout.floating_input {
            return if self.theme.eye.enabled {
                input_toggle_hitbox(rect)
            } else {
                veila_renderer::shape::Rect::new(0, 0, 0, 0)
            };
        }
        let mut y = layout.anchors.auth_y;

        if layout.anchors.identity_y.is_some() {
            for section in layout.model.sections_for_auth_group(AuthGroup::Input) {
                if matches!(section.widget, SceneWidget::Input(_)) {
                    return if self.theme.eye.enabled {
                        input_toggle_hitbox(layout.metrics.input_rect(y))
                    } else {
                        veila_renderer::shape::Rect::new(0, 0, 0, 0)
                    };
                }
                y += section.height(layout.metrics, &self.shell.status) + section.gap_after;
            }
        } else {
            for section in layout.model.sections_for_role(LayoutRole::Auth) {
                if matches!(section.widget, SceneWidget::Input(_)) {
                    return if self.theme.eye.enabled {
                        input_toggle_hitbox(layout.metrics.input_rect(y))
                    } else {
                        veila_renderer::shape::Rect::new(0, 0, 0, 0)
                    };
                }
                y += section.height(layout.metrics, &self.shell.status) + section.gap_after;
            }
        }

        veila_renderer::shape::Rect::new(0, 0, 0, 0)
    }

    pub(crate) fn status_text(&self) -> Option<String> {
        match &self.shell.status {
            ShellStatus::Idle => self.fingerprint_status_text(),
            ShellStatus::Challenge { text, .. } | ShellStatus::Notice { text } => {
                Some(text.clone())
            }
            ShellStatus::Pending { shown, .. } => {
                shown.then(|| self.shell.theme.status.pending_auth_text.clone())
            }
            ShellStatus::Rejected {
                displayed_retry_seconds,
                failed_attempts,
                message,
                ..
            } => message.clone().or_else(|| {
                Some(rejected_status_text(
                    *failed_attempts,
                    *displayed_retry_seconds,
                ))
            }),
        }
    }

    pub(crate) fn inline_input_status_text(&self) -> Option<String> {
        if self.shell.input_visible()
            && let Some(message) = self.shell.input_limit_message()
        {
            return Some(message);
        }
        if let ShellStatus::Challenge { text, .. } | ShellStatus::Notice { text } =
            &self.shell.status
        {
            return self.shell.input_visible().then(|| text.clone());
        }
        if !self.shell.input_visible()
            || !self.theme.status.enabled
            || self.theme.status.mode != veila_common::StatusDisplayMode::Inline
        {
            return None;
        }

        match &self.shell.status {
            ShellStatus::Idle => None,
            ShellStatus::Challenge { .. } | ShellStatus::Notice { .. } => None,
            ShellStatus::Pending { shown, .. } => {
                shown.then(|| self.shell.theme.status.pending_text.clone())
            }
            ShellStatus::Rejected {
                displayed_retry_seconds,
                message,
                ..
            } => match displayed_retry_seconds {
                Some(retry_seconds) if *retry_seconds > 0 => {
                    Some(format!("Try again in {retry_seconds}s"))
                }
                _ => message
                    .clone()
                    .or_else(|| Some(String::from("Authentication failed"))),
            },
        }
    }

    fn fingerprint_status_text(&self) -> Option<String> {
        match self.shell.fingerprint_status.as_ref()? {
            veila_common::FingerprintStatus::Ready => {
                Some(String::from("Touch fingerprint reader"))
            }
            veila_common::FingerprintStatus::Scanning => Some(String::from("Reading fingerprint")),
            veila_common::FingerprintStatus::Accepted => Some(String::from("Fingerprint accepted")),
            veila_common::FingerprintStatus::NotRecognized => {
                Some(String::from("Fingerprint not recognized"))
            }
            veila_common::FingerprintStatus::AttemptLimitReached => {
                Some(String::from("Use your password to unlock"))
            }
            veila_common::FingerprintStatus::NoEnrolledFingers => {
                Some(String::from("No enrolled fingerprints"))
            }
            veila_common::FingerprintStatus::Unavailable => {
                Some(String::from("Fingerprint unavailable"))
            }
            veila_common::FingerprintStatus::Error => Some(String::from("Fingerprint error")),
        }
    }
}

fn fade_color(color: ClearColor, fade: u8) -> ClearColor {
    if fade >= 100 {
        return color;
    }
    color.with_alpha(((u16::from(color.alpha) * u16::from(fade)) / 100) as u8)
}

fn fade_text_style(mut style: TextStyle, fade: u8) -> TextStyle {
    if fade < 100 {
        style.color = fade_color(style.color, fade);
    }
    style
}

fn fade_text_block(block: &mut TextBlock, fade: u8) {
    if fade < 100 {
        block.style.color = fade_color(block.style.color, fade);
    }
}

fn fade_pill_style(mut style: PillStyle, fade: u8) -> PillStyle {
    if fade >= 100 {
        return style;
    }
    style.fill = fade_color(style.fill, fade);
    if let Some(border) = style.border.as_mut() {
        border.color = fade_color(border.color, fade);
    }
    if let Some(shadow) = style.shadow.as_mut() {
        shadow.color = fade_color(shadow.color, fade);
    }
    style
}

fn fade_icon_style(mut style: IconStyle, fade: u8) -> IconStyle {
    style.color = fade_color(style.color, fade);
    style
}

fn fade_right_adornment(adornment: InputRightAdornment, fade: u8) -> InputRightAdornment {
    if fade >= 100 {
        return adornment;
    }
    match adornment {
        InputRightAdornment::None => InputRightAdornment::None,
        InputRightAdornment::Toggle {
            hovered,
            pressed,
            reveal_secret,
            style,
        } => InputRightAdornment::Toggle {
            hovered,
            pressed,
            reveal_secret,
            style: fade_icon_style(style, fade),
        },
        InputRightAdornment::Spinner { phase, style } => InputRightAdornment::Spinner {
            phase,
            style: fade_icon_style(style, fade),
        },
        InputRightAdornment::CapsLock { style } => InputRightAdornment::CapsLock {
            style: fade_icon_style(style, fade),
        },
    }
}

fn rejected_status_text(failed_attempts: Option<u8>, retry_seconds: Option<u64>) -> String {
    let count_text = failed_attempts.map(|failed_attempts| {
        let suffix = if failed_attempts == 1 { "" } else { "s" };
        format!("{failed_attempts} failed attempt{suffix}")
    });

    match (count_text, retry_seconds) {
        (Some(count_text), Some(retry_seconds)) if retry_seconds > 0 => {
            format!("Authentication failed ({count_text}), retry in {retry_seconds}s")
        }
        (Some(count_text), Some(_)) | (Some(count_text), None) => {
            format!("Authentication failed ({count_text})")
        }
        (None, Some(retry_seconds)) if retry_seconds > 0 => {
            format!("Authentication failed, retry in {retry_seconds}s")
        }
        (None, Some(_)) | (None, None) => String::from("Authentication failed"),
    }
}

fn union_rect(current: Option<Rect>, next: Option<Rect>) -> Option<Rect> {
    match (current, next) {
        (Some(current), Some(next)) => Some(current.union(next)),
        (Some(current), None) => Some(current),
        (None, Some(next)) => Some(next),
        (None, None) => None,
    }
}

fn auth_dirty_padding(rect: Rect) -> Rect {
    rect.inflated(8)
}
