use std::sync::Arc;

use anyhow::{Result, anyhow};
use veila_renderer::{
    ClearColor, FrameSize, PixelBuffer, RenderScale, SoftwareBuffer,
    background::{load_cached_generated_render, load_cached_generated_render_variant},
};

use crate::{
    background::blend_buffers,
    state::{CurtainApp, SurfaceSize},
};

impl CurtainApp {
    pub(super) fn prepare_background(
        &mut self,
        index: usize,
        size: SurfaceSize,
        scene_base_revision: Option<u64>,
    ) -> Result<bool> {
        let frame_size = size.buffer;
        let selected_path = self
            .background_path_for_surface(index)
            .map(ToOwned::to_owned);
        if scene_base_revision.is_some_and(|revision| {
            self.scene_base_matches(
                index,
                frame_size,
                size.render_scale,
                revision,
                selected_path.as_deref(),
            )
        }) {
            return Ok(false);
        }
        let needs_refresh = self.lock_surfaces[index]
            .background
            .as_ref()
            .map(|buffer| buffer.size() != frame_size)
            .unwrap_or(true);
        let source_changed = self.lock_surfaces[index].background_path != selected_path;

        if !needs_refresh && !source_changed {
            return Ok(false);
        }

        if let Some(fade) = self.slideshow_fade()
            && let Some(output) = fade.output(index, frame_size)
            && let Some(buffer) = blend_buffers(&output.from, &output.to, fade.progress)
        {
            self.lock_surfaces[index].background = Some(buffer);
            return Ok(true);
        }

        if let Some(path) = selected_path.as_deref() {
            match self.read_file_wallpaper_cache(index, path, frame_size, None) {
                Ok(Some(buffer)) => {
                    tracing::debug!(
                        path = %path.display(),
                        width = frame_size.width,
                        height = frame_size.height,
                        "using cached rendered background for initial lock frame"
                    );
                    if self.remembers_slideshow_wallpaper() {
                        self.lock_surfaces[index].last_background = Some(buffer.clone());
                    }
                    self.lock_surfaces[index].wallpaper_fallback = false;
                    self.lock_surfaces[index].background = Some(buffer);
                    self.lock_surfaces[index].background_path = selected_path;
                    return Ok(true);
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::debug!(
                        path = %path.display(),
                        width = frame_size.width,
                        height = frame_size.height,
                        "failed to load cached rendered background for initial frame: {error:#}"
                    );
                }
            }
        } else if let Some(generated) = self.background_generated {
            match load_cached_generated_render(generated, frame_size, self.background_treatment) {
                Ok(Some(buffer)) => {
                    tracing::debug!(
                        width = frame_size.width,
                        height = frame_size.height,
                        "using cached rendered generated background for initial lock frame"
                    );
                    self.lock_surfaces[index].wallpaper_fallback = false;
                    self.lock_surfaces[index].background = Some(buffer);
                    self.lock_surfaces[index].background_path = None;
                    return Ok(true);
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::debug!(
                        width = frame_size.width,
                        height = frame_size.height,
                        "failed to load cached rendered generated background for initial frame: {error:#}"
                    );
                }
            }
            if !self.generated_pending_sizes.contains(&frame_size) {
                self.generated_pending_sizes.push(frame_size);
            }
        }

        self.lock_surfaces[index].wallpaper_fallback = selected_path.is_some();
        self.lock_surfaces[index].background = Some(
            if self.background_generated.is_some() && selected_path.is_none() {
                SoftwareBuffer::solid(frame_size, self.generated_fallback_color())?
            } else {
                self.background_asset
                    .render(frame_size)
                    .map_err(|error| anyhow!("failed to render background asset: {error}"))?
            },
        );
        self.lock_surfaces[index].background_path = selected_path;

        Ok(true)
    }

    pub(super) fn opaque_generated_preview(&self, size: FrameSize) -> Result<SoftwareBuffer> {
        let preview = self.background_asset.render(size)?;
        let mut opaque = SoftwareBuffer::solid(size, self.background_color.with_alpha(u8::MAX))?;
        opaque.blend_from(&preview)?;
        Ok(opaque)
    }

    fn generated_fallback_color(&self) -> ClearColor {
        let Ok(sample) = self.opaque_generated_preview(FrameSize::new(5, 5)) else {
            return self.background_color.with_alpha(u8::MAX);
        };
        let mut channels = [0u32; 3];
        for pixel in sample.pixels().as_chunks::<4>().0 {
            channels[0] += u32::from(pixel[0]);
            channels[1] += u32::from(pixel[1]);
            channels[2] += u32::from(pixel[2]);
        }
        ClearColor::opaque(
            (channels[2] / 25) as u8,
            (channels[1] / 25) as u8,
            (channels[0] / 25) as u8,
        )
    }

    fn scene_base_matches(
        &self,
        index: usize,
        frame_size: FrameSize,
        scale: RenderScale,
        revision: u64,
        selected_path: Option<&std::path::Path>,
    ) -> bool {
        let surface = &self.lock_surfaces[index];
        surface.scene_base_revision == revision
            && surface.scene_base_scale == scale
            && surface.background_path.as_deref() == selected_path
            && surface
                .scene_base
                .as_ref()
                .is_some_and(|buffer| buffer.size() == frame_size)
    }

    pub(super) fn prepare_scene_base(
        &mut self,
        index: usize,
        size: SurfaceSize,
        background_refreshed: bool,
    ) -> Result<bool> {
        let frame_size = size.buffer;
        let render_scale = size.render_scale;
        let revision = self.ui_shell.static_scene_revision();
        let needs_refresh = background_refreshed
            || self.lock_surfaces[index]
                .scene_base
                .as_ref()
                .map(|buffer| buffer.size() != frame_size)
                .unwrap_or(true)
            || self.lock_surfaces[index].scene_base_revision != revision
            || self.lock_surfaces[index].scene_base_scale != render_scale;

        if !needs_refresh {
            self.lock_surfaces[index].background = None;
            return Ok(false);
        }

        if let Some(refreshed) =
            self.try_prepare_scene_base_without_background(index, size, revision)?
        {
            return Ok(refreshed);
        }

        let Some(background) = self.lock_surfaces[index].background.as_ref() else {
            return Err(anyhow!("background buffer is unavailable"));
        };

        let mut buffer = background.clone();
        self.ui_shell
            .render_static_backdrops_at_scale(&mut buffer, render_scale);
        let has_layers = self.render_static_scene_overlay(&mut buffer, render_scale);
        self.lock_surfaces[index].scene_base = Some(Arc::new(buffer));
        self.lock_surfaces[index].scene_base_revision = revision;
        self.lock_surfaces[index].scene_base_scale = render_scale;
        self.lock_surfaces[index].scene_base_has_layers = has_layers;
        self.lock_surfaces[index].background = None;

        Ok(true)
    }

    pub(super) fn try_prepare_scene_base_without_background(
        &mut self,
        index: usize,
        size: SurfaceSize,
        revision: u64,
    ) -> Result<Option<bool>> {
        let frame_size = size.buffer;
        let scale = size.render_scale;
        let selected_path = self
            .background_path_for_surface(index)
            .map(ToOwned::to_owned);
        let needs_refresh =
            !self.scene_base_matches(index, frame_size, scale, revision, selected_path.as_deref());

        if !needs_refresh {
            return Ok(Some(false));
        }

        let video_base = if self.uses_video_layer(index, size) {
            Some(SoftwareBuffer::new(frame_size)?)
        } else {
            self.video
                .take_scene_buffer(&self.lock_surfaces[index].output, frame_size, scale)
        };
        if let Some(mut buffer) = video_base {
            let has_layers = self.render_static_scene_overlay(&mut buffer, scale);
            let surface = &mut self.lock_surfaces[index];
            surface.scene_base = Some(Arc::new(buffer));
            surface.scene_base_revision = revision;
            surface.scene_base_scale = scale;
            surface.scene_base_has_layers = has_layers;
            surface.background_path = selected_path;
            surface.backdrop_cache_hit = false;
            return Ok(Some(true));
        }

        self.lock_surfaces[index].backdrop_cache_hit = false;

        // A composed cache hit contains the fully switched wallpaper.
        if self
            .slideshow_fade()
            .is_some_and(|fade| fade.output(index, frame_size).is_some())
        {
            return Ok(None);
        }

        if let Some((buffer, has_layers, cache_hit, wallpaper_fallback)) = self
            .lock_surfaces
            .iter()
            .enumerate()
            .find(|(candidate_index, surface)| {
                if self.video.targets(&surface.output) {
                    return false;
                }
                *candidate_index != index
                    && surface.scene_base_revision == revision
                    && surface.scene_base_scale == scale
                    && surface.background_path == selected_path
                    && surface
                        .scene_base
                        .as_ref()
                        .is_some_and(|buffer| buffer.size() == frame_size)
            })
            .and_then(|(_, surface)| {
                surface.scene_base.clone().map(|buffer| {
                    (
                        buffer,
                        surface.scene_base_has_layers,
                        surface.backdrop_cache_hit,
                        surface.wallpaper_fallback,
                    )
                })
            })
        {
            self.lock_surfaces[index].scene_base = Some(buffer);
            self.lock_surfaces[index].scene_base_revision = revision;
            self.lock_surfaces[index].scene_base_scale = scale;
            self.lock_surfaces[index].scene_base_has_layers = has_layers;
            self.lock_surfaces[index].backdrop_cache_hit = cache_hit;
            self.lock_surfaces[index].wallpaper_fallback = wallpaper_fallback;
            self.lock_surfaces[index].background = None;
            self.lock_surfaces[index].background_path = selected_path;
            return Ok(Some(true));
        }

        if let Some(variant) = self.static_scene_cache_variant_for_surface(scale) {
            let cached = if let Some(path) = selected_path.as_deref() {
                self.read_file_wallpaper_cache(index, path, frame_size, Some(&variant))
            } else if let Some(generated) = self.background_generated {
                load_cached_generated_render_variant(
                    generated,
                    frame_size,
                    self.background_treatment,
                    &variant,
                )
            } else {
                Ok(None)
            };
            if let Ok(Some(buffer)) = cached {
                self.lock_surfaces[index].scene_base = Some(Arc::new(buffer));
                self.lock_surfaces[index].scene_base_revision = revision;
                self.lock_surfaces[index].scene_base_scale = scale;
                self.lock_surfaces[index].scene_base_has_layers = true;
                self.lock_surfaces[index].backdrop_cache_hit = true;
                self.lock_surfaces[index].wallpaper_fallback = false;
                self.lock_surfaces[index].background = None;
                self.lock_surfaces[index].background_path = selected_path;
                return Ok(Some(true));
            }
        }

        if let Some(variant) = self.ui_shell.backdrop_cache_variant_at_scale(scale) {
            if let Some(path) = selected_path.as_deref() {
                if let Ok(Some(mut buffer)) =
                    self.read_file_wallpaper_cache(index, path, frame_size, Some(&variant))
                {
                    let has_layers = self.render_static_scene_overlay(&mut buffer, scale);
                    self.lock_surfaces[index].scene_base = Some(Arc::new(buffer));
                    self.lock_surfaces[index].scene_base_revision = revision;
                    self.lock_surfaces[index].scene_base_scale = scale;
                    self.lock_surfaces[index].scene_base_has_layers = has_layers;
                    self.lock_surfaces[index].backdrop_cache_hit = true;
                    self.lock_surfaces[index].wallpaper_fallback = false;
                    self.lock_surfaces[index].background = None;
                    self.lock_surfaces[index].background_path = selected_path;
                    return Ok(Some(true));
                }
            } else if let Some(generated) = self.background_generated
                && let Ok(Some(mut buffer)) = load_cached_generated_render_variant(
                    generated,
                    frame_size,
                    self.background_treatment,
                    &variant,
                )
            {
                let has_layers = self.render_static_scene_overlay(&mut buffer, scale);
                self.lock_surfaces[index].scene_base = Some(Arc::new(buffer));
                self.lock_surfaces[index].scene_base_revision = revision;
                self.lock_surfaces[index].scene_base_scale = scale;
                self.lock_surfaces[index].scene_base_has_layers = has_layers;
                self.lock_surfaces[index].backdrop_cache_hit = true;
                self.lock_surfaces[index].wallpaper_fallback = false;
                self.lock_surfaces[index].background = None;
                self.lock_surfaces[index].background_path = None;
                return Ok(Some(true));
            }
        }

        if selected_path.is_none()
            && self.ui_shell.backdrop_cache_variant().is_some()
            && self.background_generated.is_some()
            && !self.generated_pending_sizes.contains(&frame_size)
        {
            self.generated_pending_sizes.push(frame_size);
        }

        Ok(None)
    }

    fn static_scene_cache_variant_for_surface(&self, scale: RenderScale) -> Option<String> {
        self.ui_shell.static_scene_cache_variant_at_scale(scale)
    }

    fn render_static_scene_overlay(
        &mut self,
        buffer: &mut impl PixelBuffer,
        scale: RenderScale,
    ) -> bool {
        if !self.ready_notified && self.ui_shell.has_visual_layers() {
            if !self.session_locked {
                self.ui_shell
                    .render_static_overlay_without_layers_at_scale(buffer, scale);
                return false;
            }
            let complete = self
                .ui_shell
                .render_startup_static_overlay_at_scale(buffer, scale);
            self.pending_pre_ready_redraw |= !complete;
            return complete;
        }

        self.ui_shell.render_static_overlay_at_scale(buffer, scale);
        self.ui_shell.has_visual_layers()
    }
}
