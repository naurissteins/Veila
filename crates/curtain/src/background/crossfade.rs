use std::time::{Duration, Instant};

use veila_renderer::SoftwareBuffer;

/// État d'un crossfade entre deux wallpapers.
///
/// `from` est capturé au moment où la slideshow avance ; `to` est renseigné
/// quand la nouvelle image a fini d'être préparée pour chaque surface. La
/// transition démarre dès que toutes les surfaces ont un `to`.
#[derive(Debug)]
pub(crate) struct SlideshowCrossfade {
    pub(crate) from: Vec<Option<SoftwareBuffer>>,
    pub(crate) to: Vec<Option<SoftwareBuffer>>,
    pub(crate) started_at: Option<Instant>,
    pub(crate) duration: Duration,
    pub(crate) next_tick: Instant,
}

impl SlideshowCrossfade {
    pub(crate) fn new(from: Vec<Option<SoftwareBuffer>>, duration: Duration) -> Self {
        let surface_count = from.len();
        Self {
            from,
            to: vec![None; surface_count],
            started_at: None,
            duration: duration.max(Duration::from_millis(1)),
            next_tick: Instant::now(),
        }
    }

    pub(crate) fn record_target(&mut self, index: usize, target: &SoftwareBuffer) {
        if index >= self.to.len() {
            return;
        }
        self.to[index] = Some(target.clone());
        if self.started_at.is_some() {
            return;
        }
        let mut required = 0usize;
        let mut ready = 0usize;
        for (index, from) in self.from.iter().enumerate() {
            if from.is_none() {
                continue;
            }
            required += 1;
            if self.to.get(index).is_some_and(Option::is_some) {
                ready += 1;
            }
        }
        if required > 0 && ready == required {
            tracing::debug!(surfaces = required, "wallpaper crossfade started");
            self.started_at = Some(Instant::now());
            self.next_tick = Instant::now();
        }
    }

    pub(crate) fn progress(&self, now: Instant) -> Option<u8> {
        let started_at = self.started_at?;
        let elapsed = now.saturating_duration_since(started_at).min(self.duration);
        let linear = elapsed.as_secs_f32() / self.duration.as_secs_f32().max(f32::EPSILON);
        // smoothstep : démarrage et fin plus doux qu'un fondu linéaire
        let eased = linear * linear * (3.0 - 2.0 * linear);
        Some((eased.clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    pub(crate) fn is_done(&self, now: Instant) -> bool {
        self.started_at
            .is_some_and(|started_at| now.saturating_duration_since(started_at) >= self.duration)
    }
}

/// Mélange linéaire de deux buffers de même taille (`progress` = 0..=255).
pub(crate) fn blend_buffers(
    from: &SoftwareBuffer,
    to: &SoftwareBuffer,
    progress: u8,
) -> Option<SoftwareBuffer> {
    if from.size() != to.size() {
        return None;
    }
    let progress = u32::from(progress);
    let inverse = 255 - progress;
    let mut pixels = Vec::with_capacity(from.pixels().len());
    for (source, target) in from
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(to.pixels().as_chunks::<4>().0)
    {
        for channel in 0..4 {
            pixels.push(
                ((u32::from(source[channel]) * inverse + u32::from(target[channel]) * progress)
                    / 255) as u8,
            );
        }
    }
    SoftwareBuffer::from_argb8888_pixels(from.size(), pixels).ok()
}
