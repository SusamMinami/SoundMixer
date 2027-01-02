//! Session-local, lock-free speaker identification and post-fader peak metering.
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};

#[derive(Default)]
pub struct PlaybackFeedback {
    peaks: [AtomicU32; 6],
    quad: bool,
    // At most one pending click. A stalled callback must never play a stale click.
    request: AtomicU8,
}

impl PlaybackFeedback {
    pub fn for_pcm(channels: usize) -> Self {
        Self {
            quad: channels == 4,
            ..Self::default()
        }
    }

    pub fn request(&self, channel: usize) -> bool {
        channel < 6
            && !(self.quad && matches!(channel, 2 | 3))
            && self
                .request
                .compare_exchange(0, channel as u8 + 1, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
    }

    pub fn cancel_pending(&self) -> bool {
        self.request.swap(0, Ordering::AcqRel) != 0
    }

    pub fn pending(&self) -> bool {
        self.request.load(Ordering::Acquire) != 0
    }

    pub fn take_peaks(&self) -> [f32; 6] {
        std::array::from_fn(|i| f32::from_bits(self.peaks[i].swap(0, Ordering::Relaxed)))
    }

    pub(crate) fn publish(&self, peaks: [f32; 6]) {
        for (dst, value) in self.peaks.iter().zip(peaks) {
            if value > 0.0 {
                dst.fetch_max(value.min(1.0).to_bits(), Ordering::Relaxed);
            }
        }
    }
}

#[derive(Default)]
pub struct ToneMixer {
    elapsed: u32,
    remaining: u32,
    slot: usize,
    next: Option<usize>,
}

impl ToneMixer {
    pub(crate) fn begin(&mut self, feedback: &PlaybackFeedback, rate: u32) {
        if let Some(slot) = feedback.request.swap(0, Ordering::AcqRel).checked_sub(1) {
            self.next = Some(slot as usize);
            // Fade the old click out before changing channel.
            self.remaining = self.remaining.min(rate / 100);
        }
    }

    pub(crate) fn frame(&mut self, frame: &mut [f32], rate: u32, peaks: &mut [f32; 6]) {
        if self.remaining == 0 {
            if let Some(slot) = self.next.take() {
                self.slot = slot;
                self.elapsed = 0;
                self.remaining = rate * 3 / 5;
            }
        }
        if self.remaining > 0 {
            let edge = (self.elapsed.min(self.remaining) as f32 / (rate as f32 * 0.01)).min(1.0);
            let hz = if self.slot == 3 { 70.0 } else { 880.0 };
            let phase = std::f32::consts::TAU * hz * self.elapsed as f32 / rate as f32;
            // Smoothly duck the programme and add only one quiet (-42 dBFS) cue.
            for value in frame.iter_mut() {
                *value *= 1.0 - 0.8 * edge;
            }
            let index = if frame.len() == 4 && self.slot >= 4 {
                self.slot - 2
            } else {
                self.slot
            };
            frame[index] += phase.sin() * 0.00794 * edge;
            self.remaining -= 1;
            self.elapsed += 1;
        }
        for (i, value) in frame.iter().enumerate() {
            let slot = if frame.len() == 4 && i >= 2 { i + 2 } else { i };
            peaks[slot] = peaks[slot].max(value.abs());
        }
    }

    pub fn process(
        &mut self,
        feedback: &PlaybackFeedback,
        output: &mut [f32],
        channels: usize,
        rate: u32,
    ) {
        if !matches!(channels, 4 | 6) || rate == 0 {
            return;
        }
        self.begin(feedback, rate);
        let mut peaks = [0.; 6];
        for frame in output.chunks_exact_mut(channels) {
            self.frame(frame, rate, &mut peaks);
        }
        feedback.publish(peaks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cue_is_bounded_channel_specific_and_meter_expires() {
        let feedback = PlaybackFeedback::default();
        let mut mixer = ToneMixer::default();
        for channels in [4, 6] {
            for slot in 0..6 {
                if channels == 4 && (slot == 2 || slot == 3) {
                    continue;
                }
                assert!(feedback.request(slot));
                let mut output = vec![0.; channels * 32000];
                mixer.process(&feedback, &mut output, channels, 48000);
                let peaks = feedback.take_peaks();
                assert!(peaks[slot] > 0.007 && peaks[slot] < 0.008);
                assert_eq!(peaks.iter().filter(|p| **p != 0.).count(), 1);
                assert_eq!(feedback.take_peaks(), [0.; 6]);
                assert!(output[channels * 28800..].iter().all(|v| *v == 0.));
            }
        }
        let quad = PlaybackFeedback::for_pcm(4);
        assert!(!quad.request(2));
        assert!(!quad.request(3));
        assert!(!feedback.request(6));
        assert!(feedback.request(0));
        assert!(feedback.cancel_pending());
        let mut sample = [0.5; 6];
        mixer.process(&feedback, &mut sample, 6, 48000);
        assert_eq!(sample, [0.5; 6]);
    }
}
