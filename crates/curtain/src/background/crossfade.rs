use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use veila_renderer::{FrameSize, SoftwareBuffer};

pub(crate) enum SlideshowTransition {
    Loading(PendingSlide),
    Fading(SlideshowCrossfade),
}

pub(crate) struct PendingSlide {
    pub(crate) request: Arc<PathBuf>,
    pub(crate) duration: Duration,
    pub(crate) buffers: Vec<(FrameSize, SoftwareBuffer)>,
}

impl PendingSlide {
    pub(crate) fn matches(&self, request: &Arc<PathBuf>) -> bool {
        // A later reload or rotation may request the same file.
        Arc::ptr_eq(&self.request, request)
    }

    pub(crate) fn ready_for(&self, mut sizes: impl Iterator<Item = FrameSize>) -> bool {
        sizes.all(|size| self.buffers.iter().any(|(candidate, _)| *candidate == size))
    }
}

pub(crate) struct OutputFade {
    pub(crate) index: usize,
    pub(crate) from: SoftwareBuffer,
    pub(crate) to: SoftwareBuffer,
}

pub(crate) struct SlideshowCrossfade {
    pub(crate) outputs: Vec<OutputFade>,
    pub(crate) duration: Duration,
    pub(crate) started_at: Instant,
    pub(crate) next_tick: Instant,
    pub(crate) progress: u8,
}

impl SlideshowCrossfade {
    pub(crate) fn new(outputs: Vec<OutputFade>, duration: Duration) -> Self {
        let now = Instant::now();
        Self {
            outputs,
            duration,
            started_at: now,
            next_tick: now,
            progress: 0,
        }
    }

    pub(crate) fn output(&self, index: usize, size: FrameSize) -> Option<&OutputFade> {
        self.outputs
            .iter()
            .find(|output| output.index == index && output.to.size() == size)
    }

    pub(crate) fn update_progress(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.started_at);
        if elapsed >= self.duration {
            return true;
        }

        let linear = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        let eased = linear * linear * (3.0 - 2.0 * linear);
        self.progress = (eased * 255.0).round() as u8;
        self.next_tick = now + Duration::from_millis(33);
        false
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_slide_rejects_an_earlier_request_for_the_same_path() {
        let earlier = Arc::new(PathBuf::from("wallpaper.png"));
        let pending = PendingSlide {
            request: Arc::new(earlier.as_ref().clone()),
            duration: Duration::from_secs(1),
            buffers: Vec::new(),
        };

        assert!(!pending.matches(&earlier));
        assert!(pending.matches(&Arc::clone(&pending.request)));
    }

    #[test]
    fn pending_slide_waits_for_every_output_size() {
        let small = FrameSize::new(1, 1);
        let large = FrameSize::new(2, 2);
        let mut pending = PendingSlide {
            request: Arc::new(PathBuf::from("wallpaper.png")),
            duration: Duration::from_secs(1),
            buffers: vec![(small, SoftwareBuffer::new(small).expect("small buffer"))],
        };

        assert!(!pending.ready_for([small, large].into_iter()));
        pending
            .buffers
            .push((large, SoftwareBuffer::new(large).expect("large buffer")));
        assert!(pending.ready_for([small, large].into_iter()));
    }
}
