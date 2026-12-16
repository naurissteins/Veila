use super::{
    BackgroundSlideshow, SlideshowCrossfade, blend_buffers, cache,
    loader::{spawn_generated_loader, spawn_loader, spawn_preloader},
};
use crate::state::CurtainApp;
use smithay_client_toolkit::reexports::client::QueueHandle;
use veila_renderer::FrameSize;

impl CurtainApp {
    pub(crate) fn maybe_start_background_render(&mut self) {
        if !self.ready_notified || self.background_render_started {
            return;
        }

        let Some(specs) = self.background_render_specs() else {
            return;
        };

        let generated_sizes: Vec<_> = self
            .generated_pending_sizes
            .iter()
            .copied()
            .filter(|size| {
                self.lock_surfaces
                    .iter()
                    .enumerate()
                    .any(|(index, surface)| {
                        self.background_path_for_surface(index).is_none()
                            && surface.size.is_some_and(|s| s.buffer == *size)
                    })
            })
            .collect();

        if specs.is_empty() && generated_sizes.is_empty() {
            return;
        }

        self.background_render_started = true;
        self.generated_pending_sizes.clear();
        for spec in specs {
            if let Err(error) = spawn_loader(
                spec.path,
                self.background_color,
                self.background_treatment,
                spec.sizes,
                self.backdrop_job(),
                self.background_sender.clone(),
            ) {
                tracing::warn!(%error, "failed to start deferred wallpaper worker");
            }
        }
        if let Some(generated) = self.background_generated
            && !generated_sizes.is_empty()
            && let Err(error) = spawn_generated_loader(
                generated,
                self.background_color,
                self.background_treatment,
                generated_sizes,
                self.backdrop_job(),
                self.background_sender.clone(),
            )
        {
            tracing::warn!(%error, "failed to start generated background worker");
        }
        self.preload_next_slideshow_background();
    }

    fn background_render_specs(&self) -> Option<Vec<BackgroundRenderSpec>> {
        let mut specs: Vec<BackgroundRenderSpec> = Vec::new();

        for (index, surface) in self.lock_surfaces.iter().enumerate() {
            let Some(path) = self
                .background_path_for_surface(index)
                .map(ToOwned::to_owned)
            else {
                continue;
            };
            let size = surface.size?.buffer;

            if let Some(spec) = specs.iter_mut().find(|spec| spec.path == path) {
                if !spec.sizes.contains(&size) {
                    spec.sizes.push(size);
                }
                continue;
            }

            specs.push(BackgroundRenderSpec {
                path,
                sizes: vec![size],
            });
        }

        Some(specs)
    }

    pub(crate) fn preload_next_slideshow_background(&self) {
        let Some(path) = self
            .slideshow
            .as_ref()
            .and_then(BackgroundSlideshow::next_preload_path)
        else {
            return;
        };

        let sizes: Vec<_> = self
            .lock_surfaces
            .iter()
            .filter_map(|surface| surface.size.map(|size| size.buffer))
            .collect();
        if sizes.is_empty() {
            return;
        }

        if let Err(error) = spawn_preloader(
            path,
            self.background_color,
            self.background_treatment,
            sizes,
            self.backdrop_job(),
        ) {
            tracing::debug!(%error, "failed to start slideshow preload worker");
        }
    }

    fn backdrop_job(&self) -> cache::BackdropJob {
        cache::BackdropJob::new(
            self.ui_shell.static_backdrops(),
            self.lock_surfaces
                .iter()
                .filter(|surface| !surface.backdrop_cache_hit)
                .filter_map(|surface| surface.size.map(|size| (size.buffer, size.render_scale)))
                .collect(),
        )
    }

    pub(crate) fn reset_background_source_state(&mut self) {
        self.background_render_started = false;
        self.startup_wallpaper_cache = None;
        self.generated_pending_sizes.clear();
        for surface in &mut self.lock_surfaces {
            surface.background_path = None;
            surface.background = None;
            surface.wallpaper_fallback = false;
            surface.scene_base = None;
            surface.scene_base_revision = 0;
            surface.scene_base_has_layers = false;
            surface.backdrop_cache_hit = false;
        }
    }

    /// Enregistre le nouveau wallpaper préparé comme cible du crossfade et
    /// remplace immédiatement l'image finale par le blend courant, pour éviter
    /// d'afficher la nouvelle image une frame avant le début du fondu.
    pub(crate) fn record_crossfade_target(&mut self, index: usize) {
        let Some(target) = self
            .lock_surfaces
            .get(index)
            .and_then(|surface| surface.background.as_ref())
            .cloned()
        else {
            return;
        };
        let blended = {
            let Some(crossfade) = self.slideshow_crossfade.as_mut() else {
                return;
            };
            crossfade.record_target(index, &target);
            let progress = crossfade.progress(std::time::Instant::now()).unwrap_or(0);
            crossfade
                .from
                .get(index)
                .and_then(|buffer| buffer.as_ref())
                .and_then(|from| blend_buffers(from, &target, progress))
        };
        if let Some(buffer) = blended
            && let Some(surface) = self.lock_surfaces.get_mut(index)
        {
            surface.background = Some(buffer);
            surface.scene_base = None;
            surface.scene_base_revision = 0;
            surface.scene_base_has_layers = false;
        }
    }

    /// Avance le crossfade de wallpaper en cours, s'il y en a un.
    pub(crate) fn advance_slideshow_crossfade(&mut self, queue_handle: &QueueHandle<Self>) {
        let now = std::time::Instant::now();
        if self.slideshow_crossfade.is_none() {
            return;
        }
        if let Some(crossfade) = self.slideshow_crossfade.as_ref()
            && now < crossfade.next_tick
        {
            return;
        }

        let mut updates: Vec<(usize, veila_renderer::SoftwareBuffer)> = Vec::new();
        let mut finished = false;
        if let Some(crossfade) = self.slideshow_crossfade.as_ref()
            && let Some(progress) = crossfade.progress(now)
        {
            finished = crossfade.is_done(now);
            for index in 0..self.lock_surfaces.len() {
                let (Some(from), Some(to)) = (
                    crossfade.from.get(index).and_then(|buffer| buffer.as_ref()),
                    crossfade.to.get(index).and_then(|buffer| buffer.as_ref()),
                ) else {
                    continue;
                };
                let buffer = if finished {
                    Some(to.clone())
                } else {
                    blend_buffers(from, to, progress)
                };
                if let Some(buffer) = buffer {
                    updates.push((index, buffer));
                }
            }
        }

        if finished {
            tracing::debug!("wallpaper crossfade finished");
            self.slideshow_crossfade = None;
        } else if let Some(crossfade) = self.slideshow_crossfade.as_mut() {
            crossfade.next_tick = now + std::time::Duration::from_millis(33);
        }

        for (index, buffer) in updates {
            let surface = &mut self.lock_surfaces[index];
            surface.background = Some(buffer);
            surface
                .pending_redraw
                .request(crate::state::RedrawKind::Full);
            surface.scene_base = None;
            surface.scene_base_revision = 0;
            surface.scene_base_has_layers = false;
        }
        self.render_all_surfaces(queue_handle);
    }

    pub(crate) fn advance_background_slideshow(&mut self, queue_handle: &QueueHandle<Self>) {
        if self.outputs_powered_off() {
            return;
        }

        let Some(path) = self
            .slideshow
            .as_mut()
            .and_then(|slideshow| slideshow.advance(std::time::Instant::now()))
        else {
            return;
        };

        tracing::info!(path = %path.display(), "advanced lockscreen slideshow background");
        if let Some(duration) = self
            .slideshow
            .as_ref()
            .map(BackgroundSlideshow::transition_duration)
            && !duration.is_zero()
        {
            // Le buffer de fond est consommé dans `scene_base` après rendu :
            // on reconstruit l'image de départ depuis l'asset encore courant.
            let from: Vec<Option<veila_renderer::SoftwareBuffer>> = self
                .lock_surfaces
                .iter()
                .map(|surface| surface.last_background.clone())
                .collect();
            if from.iter().any(Option::is_some) {
                tracing::debug!(
                    duration_ms = duration.as_millis() as u64,
                    surfaces = from.iter().filter(|buffer| buffer.is_some()).count(),
                    "wallpaper crossfade armed"
                );
                self.slideshow_crossfade = Some(SlideshowCrossfade::new(from, duration));
            }
        }
        self.background_path = Some(path);
        self.reset_background_source_state();
        self.render_all_surfaces(queue_handle);
        self.maybe_start_background_render();
    }
}

struct BackgroundRenderSpec {
    path: std::path::PathBuf,
    sizes: Vec<FrameSize>,
}
