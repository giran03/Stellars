//! Freeverb-style stereo reverb with pre-delay.
//! Parameters are lock-free atomics written by the control thread; all delay buffers are
//! allocated once in `Reverb::new()` so `process()` never allocates or locks.

use crate::dsp::biquad::DEFAULT_SAMPLE_RATE;
use crate::state::config::ReverbConfig;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

const SCALE: f32 = DEFAULT_SAMPLE_RATE / 44_100.0;
const STEREO_SPREAD: usize = 23;
const MAX_PRE_DELAY_SAMPLES: usize = (DEFAULT_SAMPLE_RATE * 0.1) as usize + 1;

// Jezar's classic Freeverb tunings at 44.1 kHz.
const COMB_TUNINGS_44K: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNINGS_44K: [usize; 4] = [556, 441, 341, 225];
const ALLPASS_FEEDBACK: f32 = 0.5;
const WET_GAIN: f32 = 0.018;

#[inline(always)]
fn load_f32(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}

#[inline(always)]
fn undenormalize(v: f32) -> f32 {
    if v.abs() < 1.0e-20 { 0.0 } else { v }
}

/// Lock-free parameter block shared between the control thread and audio render thread.
pub struct AtomicReverbParams {
    enabled: AtomicBool,
    mix: AtomicU32,
    room_size: AtomicU32,
    damping: AtomicU32,
    pre_delay_samples: AtomicU32,
}

impl AtomicReverbParams {
    pub fn new(cfg: &ReverbConfig) -> Arc<Self> {
        let params = Arc::new(Self {
            enabled: AtomicBool::new(false),
            mix: AtomicU32::new(0.25_f32.to_bits()),
            room_size: AtomicU32::new(0.5_f32.to_bits()),
            damping: AtomicU32::new(0.4_f32.to_bits()),
            pre_delay_samples: AtomicU32::new(0),
        });
        params.update(cfg);
        params
    }

    pub fn update(&self, cfg: &ReverbConfig) {
        let cfg = cfg.normalized();
        let pre_delay = ((cfg.pre_delay_ms * 0.001) * DEFAULT_SAMPLE_RATE)
            .round()
            .clamp(0.0, (MAX_PRE_DELAY_SAMPLES - 1) as f32) as u32;
        self.mix.store(cfg.mix.to_bits(), Ordering::Relaxed);
        self.room_size.store(cfg.room_size.to_bits(), Ordering::Relaxed);
        self.damping.store(cfg.damping.to_bits(), Ordering::Relaxed);
        self.pre_delay_samples.store(pre_delay, Ordering::Relaxed);
        self.enabled.store(cfg.enabled, Ordering::Release);
    }
}

struct CombFilter {
    buf: Box<[f32]>,
    idx: usize,
    filter_store: f32,
}

impl CombFilter {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)].into_boxed_slice(), idx: 0, filter_store: 0.0 }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
        self.filter_store = 0.0;
    }

    #[inline(always)]
    fn process(&mut self, input: f32, feedback: f32, damp1: f32, damp2: f32) -> f32 {
        let output = self.buf[self.idx];
        self.filter_store = undenormalize(output * damp2 + self.filter_store * damp1);
        self.buf[self.idx] = undenormalize(input + self.filter_store * feedback);
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        output
    }
}

struct AllpassFilter {
    buf: Box<[f32]>,
    idx: usize,
}

impl AllpassFilter {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)].into_boxed_slice(), idx: 0 }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
    }

    #[inline(always)]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buf[self.idx];
        let output = -input + buf_out;
        self.buf[self.idx] = undenormalize(input + buf_out * ALLPASS_FEEDBACK);
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        output
    }
}

struct ReverbChannel {
    combs: [CombFilter; 8],
    allpasses: [AllpassFilter; 4],
    pre_delay: Box<[f32]>,
    pre_idx: usize,
    pre_delay_smooth: f32,
}

impl ReverbChannel {
    fn new(spread: usize) -> Self {
        let combs = std::array::from_fn(|i| {
            let len = ((COMB_TUNINGS_44K[i] + spread) as f32 * SCALE).round() as usize;
            CombFilter::new(len)
        });
        let allpasses = std::array::from_fn(|i| {
            let len = ((ALLPASS_TUNINGS_44K[i] + spread) as f32 * SCALE).round() as usize;
            AllpassFilter::new(len)
        });
        Self {
            combs,
            allpasses,
            pre_delay: vec![0.0; MAX_PRE_DELAY_SAMPLES].into_boxed_slice(),
            pre_idx: 0,
            pre_delay_smooth: 0.0,
        }
    }

    fn reset(&mut self) {
        for c in &mut self.combs {
            c.reset();
        }
        for a in &mut self.allpasses {
            a.reset();
        }
        self.pre_delay.fill(0.0);
        self.pre_idx = 0;
        self.pre_delay_smooth = 0.0;
    }

    #[inline]
    fn process(&mut self, input: f32, pre_delay_samples: f32, feedback: f32, damp1: f32, damp2: f32) -> f32 {
        // Smooth pre-delay changes with linear interpolation to prevent clicks during live drags.
        self.pre_delay_smooth += (pre_delay_samples - self.pre_delay_smooth) * 0.002;
        let delay = self.pre_delay_smooth.clamp(0.0, (MAX_PRE_DELAY_SAMPLES - 2) as f32);
        let delayed = if delay < 0.5 && pre_delay_samples < 0.5 {
            input
        } else {
            let n = MAX_PRE_DELAY_SAMPLES;
            let d0 = delay.floor() as usize;
            let frac = delay - d0 as f32;
            let r0 = (self.pre_idx + n - d0) % n;
            let r1 = (self.pre_idx + n - d0 - 1) % n;
            let out = self.pre_delay[r0] * (1.0 - frac) + self.pre_delay[r1] * frac;
            self.pre_delay[self.pre_idx] = input;
            self.pre_idx += 1;
            if self.pre_idx >= n {
                self.pre_idx = 0;
            }
            out
        };

        let mut acc = 0.0_f32;
        for comb in &mut self.combs {
            acc += comb.process(delayed, feedback, damp1, damp2);
        }
        for ap in &mut self.allpasses {
            acc = ap.process(acc);
        }
        acc * WET_GAIN
    }
}

/// Stereo Freeverb processor owned by the audio thread.
pub struct Reverb {
    params: Arc<AtomicReverbParams>,
    left: ReverbChannel,
    right: ReverbChannel,
    was_enabled: bool,
}

impl Reverb {
    pub fn new(cfg: &ReverbConfig) -> (Self, Arc<AtomicReverbParams>) {
        let params = AtomicReverbParams::new(cfg);
        (
            Self {
                params: Arc::clone(&params),
                left: ReverbChannel::new(0),
                right: ReverbChannel::new(STEREO_SPREAD),
                was_enabled: false,
            },
            params,
        )
    }

    /// Processes interleaved stereo samples in place.
    #[inline]
    pub fn process(&mut self, buf: &mut [f32]) {
        if !self.params.enabled.load(Ordering::Acquire) {
            self.was_enabled = false;
            return;
        }
        if !self.was_enabled {
            self.left.reset();
            self.right.reset();
            self.was_enabled = true;
        }
        let mix = load_f32(&self.params.mix);
        if mix <= 0.0001 {
            return;
        }
        let room = load_f32(&self.params.room_size);
        let damp = load_f32(&self.params.damping);
        let pre_delay = self.params.pre_delay_samples.load(Ordering::Relaxed) as f32;

        // Map 0..1 room size to stable feedback range 0.70..0.955.
        let feedback = 0.70 + room * 0.255;
        let damp1 = damp * 0.65;
        let damp2 = 1.0 - damp1;
        let dry = 1.0 - mix * 0.5;
        let wet = mix;

        for frame in buf.chunks_exact_mut(2) {
            let in_l = frame[0];
            let in_r = frame[1];
            let mono = (in_l + in_r) * 0.5;
            let rev_l = self.left.process(mono, pre_delay, feedback, damp1, damp2);
            let rev_r = self.right.process(mono, pre_delay, feedback, damp1, damp2);
            frame[0] = in_l * dry + rev_l * wet;
            frame[1] = in_r * dry + rev_r * wet;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_reverb_passes_through() {
        let (mut rev, _) = Reverb::new(&ReverbConfig::default());
        let mut buf = vec![0.5, -0.5, 0.25, -0.25];
        let orig = buf.clone();
        rev.process(&mut buf);
        assert_eq!(buf, orig);
    }

    #[test]
    fn enabled_reverb_produces_decaying_tail() {
        let cfg = ReverbConfig { enabled: true, mix: 0.5, room_size: 0.6, damping: 0.3, pre_delay_ms: 0.0 };
        let (mut rev, _) = Reverb::new(&cfg);
        let mut buf = vec![0.0; 4800 * 2];
        buf[0] = 0.8;
        buf[1] = 0.8;
        rev.process(&mut buf);
        let tail_energy: f32 = buf[2000..].iter().map(|s| s * s).sum();
        assert!(tail_energy > 1e-4, "expected reverb tail, got energy {tail_energy}");
        assert!(buf.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn zero_mix_is_dry() {
        let cfg = ReverbConfig { enabled: true, mix: 0.0, room_size: 0.8, damping: 0.2, pre_delay_ms: 10.0 };
        let (mut rev, _) = Reverb::new(&cfg);
        let mut buf = vec![0.3, -0.2, 0.1, 0.4];
        let orig = buf.clone();
        rev.process(&mut buf);
        assert_eq!(buf, orig);
    }
}
