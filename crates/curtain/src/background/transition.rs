use std::{path::PathBuf, sync::Arc, time::Instant};

use smithay_client_toolkit::reexports::client::QueueHandle;
use veila_renderer::{FrameSize, SoftwareBuffer};

use crate::state::{CurtainApp, ManagedLockSurface, RedrawKind};

use super::{
    SlideshowTransition,
    crossfade::{OutputFade, PendingSlide, SlideshowCrossfade},
    loader::{WallpaperLoad, spawn_loader},
};

impl CurtainApp {
    pub(crate) fn slideshow_fade(&self) -> Option<&SlideshowCrossfade> {
        match self.slideshow_crossfade.as_ref()? {
            SlideshowTransition::Fading(fade) => Some(fade),
            SlideshowTransition::Loading(_) => None,
        }
    }

    pub(crate) fn remembers_slideshow_wallpaper(&self) -> bool {
        self.slideshow
            .as_ref()
            .is_some_and(|slideshow| !slideshow.transition_duration().is_zero())
    }

    pub(crate) fn advance_background_slideshow(&mut self, queue_handle: &QueueHandle<Self>) {
        if !self.ready_notified || self.outputs_powered_off() || self.slideshow_fade().is_some() {
            return;
        }

        let Some(slideshow) = self.slideshow.as_mut() else {
            return;
        };
        let Some(path) = slideshow.advance(Instant::now()) else {
            return;
        };
        let duration = slideshow.transition_duration();

        tracing::info!(path = %path.display(), "advanced lockscreen slideshow background");
        if duration.is_zero() {
            self.background_path = Some(path);
            self.reset_background_source_state();
            self.render_all_surfaces(queue_handle);
            self.maybe_start_background_render();
            return;
        }

        if self.background_path.as_deref() == Some(path.as_path()) {
            self.slideshow_crossfade = None;
            return;
        }
        if matches!(&self.slideshow_crossfade, Some(SlideshowTransition::Loading(pending))
            if *pending.request == path)
        {
            return;
        }

        let sizes = self
            .lock_surfaces
            .iter()
            .filter_map(|surface| surface.size.map(|size| size.buffer))
            .collect::<Vec<_>>();
        let request = Arc::new(path);
        self.slideshow_crossfade = None;
        match spawn_loader(
            WallpaperLoad::Slideshow(Arc::clone(&request)),
            self.background_color,
            self.background_treatment,
            sizes,
            self.backdrop_job(),
            self.background_sender.clone(),
        ) {
            Ok(()) => {
                self.slideshow_crossfade = Some(SlideshowTransition::Loading(PendingSlide {
                    request,
                    duration,
                    buffers: Vec::new(),
                }));
            }
            Err(error) => tracing::warn!(%error, "failed to start slideshow wallpaper worker"),
        }
        self.preload_next_slideshow_background();
    }

    pub(super) fn collect_slideshow_wallpaper(
        &mut self,
        request: &Arc<PathBuf>,
        buffers: Vec<(FrameSize, SoftwareBuffer)>,
        queue_handle: &QueueHandle<Self>,
    ) {
        let Some(SlideshowTransition::Loading(pending)) = &mut self.slideshow_crossfade else {
            return;
        };
        if !pending.matches(request) {
            return;
        }
        pending.buffers.extend(buffers);
        let sizes = self
            .lock_surfaces
            .iter()
            .filter_map(|surface| surface.size.map(|size| size.buffer));
        let all_ready = pending.ready_for(sizes);
        if all_ready
            && let Some(SlideshowTransition::Loading(pending)) = self.slideshow_crossfade.take()
        {
            self.start_slideshow_crossfade(pending, queue_handle);
        }
    }

    pub(super) fn cancel_failed_slide(&mut self, request: &Arc<PathBuf>) {
        if matches!(&self.slideshow_crossfade, Some(SlideshowTransition::Loading(pending))
            if pending.matches(request))
        {
            self.slideshow_crossfade = None;
            tracing::debug!(path = %request.display(), "kept current wallpaper after slide load failed");
        }
    }

    fn start_slideshow_crossfade(
        &mut self,
        pending: PendingSlide,
        queue_handle: &QueueHandle<Self>,
    ) {
        let path = (*pending.request).clone();
        let mut outputs = Vec::new();
        for (index, surface) in self.lock_surfaces.iter_mut().enumerate() {
            let Some(size) = surface.size else {
                continue;
            };
            let Some((_, target)) = pending
                .buffers
                .iter()
                .find(|(size_key, _)| *size_key == size.buffer)
            else {
                continue;
            };

            surface.background_path = Some(path.clone());
            surface.wallpaper_fallback = false;
            invalidate_slideshow_frame(surface);
            if let Some(from) = surface
                .last_background
                .take()
                .filter(|from| from.size() == size.buffer)
            {
                outputs.push(OutputFade {
                    index,
                    from,
                    to: target.clone(),
                });
            } else {
                surface.last_background = Some(target.clone());
                surface.background = Some(target.clone());
            }
        }
        self.background_path = Some(path);
        self.background_render_started = true;
        if !outputs.is_empty() {
            tracing::debug!(surfaces = outputs.len(), "wallpaper crossfade started");
            self.slideshow_crossfade = Some(SlideshowTransition::Fading(SlideshowCrossfade::new(
                outputs,
                pending.duration,
            )));
        }
        self.render_all_surfaces(queue_handle);
    }

    pub(crate) fn advance_slideshow_crossfade(&mut self, queue_handle: &QueueHandle<Self>) {
        let Some(SlideshowTransition::Fading(fade)) = &mut self.slideshow_crossfade else {
            return;
        };
        let now = Instant::now();
        if now < fade.next_tick {
            return;
        }
        let finished = fade.update_progress(now);
        for output in &fade.outputs {
            let surface = &mut self.lock_surfaces[output.index];
            if surface
                .size
                .is_some_and(|size| size.buffer == output.to.size())
            {
                invalidate_slideshow_frame(surface);
                if finished {
                    surface.last_background = Some(output.to.clone());
                    surface.background = Some(output.to.clone());
                }
            }
        }
        if finished {
            self.slideshow_crossfade = None;
            tracing::debug!("wallpaper crossfade finished");
        }
        self.render_all_surfaces(queue_handle);
    }
}

fn invalidate_slideshow_frame(surface: &mut ManagedLockSurface) {
    surface.background = None;
    surface.scene_base = None;
    surface.scene_base_revision = 0;
    surface.scene_base_has_layers = false;
    surface.backdrop_cache_hit = false;
    surface.pending_redraw.request(RedrawKind::Full);
}
