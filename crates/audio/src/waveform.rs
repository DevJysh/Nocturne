use std::collections::VecDeque;

/// Analyze normalized `f32` PCM samples (`-1.0..=1.0`) into `bins` normalized peak/RMS
/// envelopes (`0.0..=1.0`) for rendering Nocturne's breathing feather-fan waveform.
pub fn analyze_pcm_f32(samples: &[f32], bins: usize) -> Vec<f32> {
    if bins == 0 {
        return Vec::new();
    }
    if samples.is_empty() {
        return vec![0.0; bins];
    }

    let mut out = Vec::with_capacity(bins);
    let len = samples.len();
    for i in 0..bins {
        let start = (i * len) / bins;
        let end = (((i + 1) * len) / bins).max(start + 1).min(len);
        let slice = &samples[start..end];
        let mut peak = 0.0_f32;
        let mut sum_sq = 0.0_f32;
        for &s in slice {
            let a = s.abs().clamp(0.0, 1.0);
            if a > peak {
                peak = a;
            }
            sum_sq += a * a;
        }
        let rms = (sum_sq / slice.len() as f32).sqrt();
        // Blend RMS and peak so constant tones preserve amplitude while transients stay crisp.
        let env = (0.5 * peak + 0.5 * rms).clamp(0.0, 1.0);
        out.push(env);
    }
    out
}

/// Analyze 16-bit signed PCM samples into `bins` normalized (`0.0..=1.0`) waveform peaks.
pub fn analyze_pcm_i16(samples: &[i16], bins: usize) -> Vec<f32> {
    let f32_samples: Vec<f32> = samples
        .iter()
        .map(|&s| (s as f32 / 32768.0).clamp(-1.0, 1.0))
        .collect();
    analyze_pcm_f32(&f32_samples, bins)
}

/// Rolling amplitude envelope for live breathing feather-fan animation during recording/playback.
#[derive(Debug, Clone)]
pub struct WaveformEnvelope {
    capacity: usize,
    bins: VecDeque<f32>,
    smoothed: f32,
    attack: f32,
    release: f32,
}

impl WaveformEnvelope {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            bins: VecDeque::from(vec![0.0; cap]),
            smoothed: 0.0,
            attack: 0.65,
            release: 0.25,
        }
    }

    /// Push a live PCM frame and return the smoothed normalized amplitude (`0.0..=1.0`).
    pub fn push_frame(&mut self, frame: &[f32]) -> f32 {
        let level = if frame.is_empty() {
            0.0
        } else {
            let sum_sq: f32 = frame.iter().map(|&s| {
                let a = s.abs().clamp(0.0, 1.0);
                a * a
            }).sum();
            (sum_sq / frame.len() as f32).sqrt().clamp(0.0, 1.0)
        };

        let coeff = if level > self.smoothed {
            self.attack
        } else {
            self.release
        };
        self.smoothed = (self.smoothed + coeff * (level - self.smoothed)).clamp(0.0, 1.0);

        if self.bins.len() >= self.capacity {
            self.bins.pop_front();
        }
        self.bins.push_back(self.smoothed);
        self.smoothed
    }

    /// Current rolling bins (`0.0..=1.0`), oldest to newest.
    pub fn bins(&self) -> Vec<f32> {
        self.bins.iter().copied().collect()
    }

    pub fn current(&self) -> f32 {
        self.smoothed
    }
}
