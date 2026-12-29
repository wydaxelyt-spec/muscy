use crate::Track;
use std::{collections::VecDeque, f32::consts::PI, sync::Arc};

pub const MIN_SPEED: f32 = 0.25;
pub const MAX_SPEED: f32 = 4.0;
pub const MAX_BASS_DB: f32 = 40.0;
pub const MAX_DRIVE_DB: f32 = 30.0;
const CEILING: f32 = 0.98;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub speed: f32,
    pub pitch_follows_speed: bool,
    pub bass_db: f32,
    pub bass_hz: f32,
    /// Gain pushed into a soft clipper: crunchier, at the same volume.
    pub drive_db: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { speed: 1.0, pitch_follows_speed: true, bass_db: 0.0, bass_hz: 100.0, drive_db: 0.0 }
    }
}

/// Turns a track into processed stereo audio, block by block.
/// Used by both preview and export so they sound identical.
pub struct Processor {
    track: Arc<Track>,
    pos: f64,
    settings: Settings,
    stretch: Stretch,
    shelf: LowShelf,
    bass_now: f32,
    drive_now: f32,
    limiter: Limiter,
    /// The same audio without distortion, as the volume to match.
    clean: Limiter,
    /// Recent energy of the clean and distorted audio.
    energy: [f32; 2],
    tail: usize,
}

pub const BLOCK: usize = 512;

impl Processor {
    pub fn new(track: Arc<Track>, settings: Settings, start_frame: usize) -> Self {
        let rate = track.rate as f32;
        Self {
            pos: start_frame as f64,
            stretch: Stretch::new(track.rate),
            shelf: LowShelf::default(),
            bass_now: settings.bass_db,
            drive_now: settings.drive_db,
            limiter: Limiter::new(rate),
            clean: Limiter::new(rate),
            energy: [0.0; 2],
            tail: 0,
            settings,
            track,
        }
    }

    pub fn set(&mut self, s: Settings) {
        if s.pitch_follows_speed != self.settings.pitch_follows_speed {
            self.stretch.reset();
        }
        self.settings = s;
    }

    /// Frames of silence the limiter adds at the start.
    pub fn latency(&self) -> usize {
        self.limiter.delay_len()
    }

    /// Source frame currently being read.
    pub fn position(&self) -> usize {
        (self.pos as usize).min(self.track.frames())
    }

    /// Appends about one block of output. Returns false once finished.
    pub fn render(&mut self, out: &mut Vec<f32>) -> bool {
        let start = out.len();
        let done = self.pos >= self.track.frames() as f64;
        if done {
            // Flush the limiter's look-ahead delay.
            let left = self.limiter.delay_len().saturating_sub(self.tail);
            if left == 0 {
                return false;
            }
            let n = left.min(BLOCK);
            self.tail += n;
            out.resize(start + n * 2, 0.0);
        } else if self.settings.pitch_follows_speed {
            self.resample(out);
        } else {
            self.stretch.render(&self.track, &mut self.pos, self.settings.speed, out);
        }

        // Glide toward the target gain to avoid clicks while dragging.
        self.bass_now += (self.settings.bass_db - self.bass_now) * 0.2;
        self.shelf.tune(self.track.rate as f32, self.settings.bass_hz, self.bass_now);
        self.drive_now += (self.settings.drive_db - self.drive_now) * 0.2;
        let gain = 10f32.powf(self.drive_now / 20.0);
        // Fade the clipper in over the first 3 dB so there's no jump.
        let clip = (self.drive_now / 3.0).clamp(0.0, 1.0);
        // Averages over about 0.3 s, so the match doesn't flatten the beat.
        let keep = (-1.0 / (self.track.rate as f32 * 0.3)).exp();
        for frame in out[start..].chunks_exact_mut(2) {
            let mut boosted = self.shelf.process([frame[0], frame[1]]);
            let clean = self.clean.process(boosted);
            if clip > 0.0 {
                for s in &mut boosted {
                    let crushed = CEILING * (*s * gain / CEILING).tanh();
                    *s += (crushed - *s) * clip;
                }
            }
            let wet = self.limiter.process(boosted);
            for (e, x) in self.energy.iter_mut().zip([clean, wet]) {
                *e = *e * keep + x[0] * x[0] + x[1] * x[1];
            }
            // Only ever turns down.
            let level = ((self.energy[0] + 1e-9) / (self.energy[1] + 1e-9)).sqrt().min(1.0);
            frame.copy_from_slice(&[wet[0] * level, wet[1] * level]);
        }
        true
    }

    /// Windowed-sinc resampling: speed and pitch change together.
    fn resample(&mut self, out: &mut Vec<f32>) {
        let speed = self.settings.speed as f64;
        let half = (12.0 * speed.max(1.0)).ceil() as i64;
        let frames = self.track.frames() as i64;
        // Lower the cutoff when speeding up so high notes don't alias.
        let cutoff = (1.0 / speed).min(1.0) as f32;
        for _ in 0..BLOCK {
            if self.pos >= frames as f64 {
                break;
            }
            let base = self.pos.floor() as i64;
            let frac = (self.pos - base as f64) as f32;
            if frac == 0.0 && cutoff == 1.0 {
                let i = base as usize * 2;
                out.extend_from_slice(&self.track.samples[i..i + 2]);
            } else {
                let (mut l, mut r, mut total) = (0.0, 0.0, 0.0);
                for k in (1 - half)..=half {
                    let x = k as f32 - frac;
                    let t = PI * x * cutoff;
                    let sinc = if t.abs() < 1e-6 { 1.0 } else { t.sin() / t };
                    let w = sinc * (0.5 + 0.5 * (PI * x / half as f32).cos());
                    total += w;
                    let i = base + k;
                    if i >= 0 && i < frames {
                        l += self.track.samples[i as usize * 2] * w;
                        r += self.track.samples[i as usize * 2 + 1] * w;
                    }
                }
                out.extend_from_slice(&[l / total, r / total]);
            }
            self.pos += speed;
        }
    }
}

/// WSOLA time stretch: changes speed but keeps pitch.
struct Stretch {
    window: Vec<f32>,
    overlap: Vec<f32>,
    /// Where the previous grain would naturally continue.
    natural: Option<usize>,
    hop: usize,
    search: usize,
}

impl Stretch {
    fn new(rate: u32) -> Self {
        let hop = (rate as usize * 23 / 1000).max(64);
        let window = (0..hop * 2)
            .map(|i| 0.5 - 0.5 * (PI * i as f32 / hop as f32).cos())
            .collect();
        Self { window, overlap: vec![0.0; hop * 2], natural: None, hop, search: hop / 2 }
    }

    fn reset(&mut self) {
        self.natural = None;
        self.overlap.iter_mut().for_each(|s| *s = 0.0);
    }

    fn render(&mut self, track: &Track, pos: &mut f64, speed: f32, out: &mut Vec<f32>) {
        let data = &track.samples;
        let frames = track.frames();
        let mono = |i: usize| if i < frames { data[i * 2] + data[i * 2 + 1] } else { 0.0 };
        let target = *pos as usize;

        // Pick the grain near `target` that best lines up with the last one.
        let best = match self.natural {
            None => target,
            Some(natural) => {
                let score = |cand: usize| {
                    let (mut dot, mut energy) = (0.0f32, 1e-9f32);
                    for i in (0..self.hop).step_by(2) {
                        let c = mono(cand + i);
                        dot += c * mono(natural + i);
                        energy += c * c;
                    }
                    dot / energy.sqrt()
                };
                let lo = target.saturating_sub(self.search);
                let mut best = (target, score(target));
                for cand in (lo..=target + self.search).step_by(2) {
                    let s = score(cand);
                    if s > best.1 {
                        best = (cand, s);
                    }
                }
                best.0
            }
        };

        // The very first grain has nothing to fade in from.
        let first = self.natural.is_none();
        for i in 0..self.hop {
            for ch in 0..2 {
                let at = |f: usize| if f < frames { data[f * 2 + ch] } else { 0.0 };
                let fade_in = if first { 1.0 } else { self.window[i] };
                out.push(self.overlap[i * 2 + ch] + at(best + i) * fade_in);
                self.overlap[i * 2 + ch] = at(best + self.hop + i) * self.window[self.hop + i];
            }
        }
        self.natural = Some(best + self.hop);
        *pos += self.hop as f64 * speed as f64;
    }
}

/// RBJ low-shelf biquad (bass boost).
#[derive(Default)]
struct LowShelf {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}

impl LowShelf {
    fn tune(&mut self, rate: f32, hz: f32, db: f32) {
        let amp = 10f64.powf(db as f64 / 40.0);
        let w = std::f64::consts::TAU * hz as f64 / rate as f64;
        let (sin, cos) = w.sin_cos();
        let beta = 2.0 * amp.sqrt() * sin / 2.0 * std::f64::consts::SQRT_2;
        let a0 = (amp + 1.0) + (amp - 1.0) * cos + beta;
        self.b = [
            amp * ((amp + 1.0) - (amp - 1.0) * cos + beta) / a0,
            2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cos) / a0,
            amp * ((amp + 1.0) - (amp - 1.0) * cos - beta) / a0,
        ];
        self.a = [
            -2.0 * ((amp - 1.0) + (amp + 1.0) * cos) / a0,
            ((amp + 1.0) + (amp - 1.0) * cos - beta) / a0,
        ];
    }

    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|c| {
            let x = x[c] as f64;
            let y = self.b[0] * x + self.z[c][0];
            self.z[c][0] = self.b[1] * x - self.a[0] * y + self.z[c][1];
            self.z[c][1] = self.b[2] * x - self.a[1] * y;
            y as f32
        })
    }
}

/// Look-ahead peak limiter: turns loud parts down instead of clipping them.
struct Limiter {
    delay: VecDeque<[f32; 2]>,
    /// (sample index, peak), decreasing: gives the loudest sample in the window.
    peaks: VecDeque<(u64, f32)>,
    count: u64,
    gain: f32,
    attack: f32,
    release: f32,
}

impl Limiter {
    fn new(rate: f32) -> Self {
        let len = ((rate * 0.005) as usize).max(1);
        Self {
            delay: std::iter::repeat([0.0; 2]).take(len).collect(),
            peaks: VecDeque::new(),
            count: 0,
            gain: 1.0,
            attack: (-6.0 / len as f32).exp(),
            release: (-1.0 / (rate * 0.15)).exp(),
        }
    }

    fn delay_len(&self) -> usize {
        self.delay.len()
    }

    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        let peak = x[0].abs().max(x[1].abs());
        while self.peaks.back().is_some_and(|p| p.1 <= peak) {
            self.peaks.pop_back();
        }
        self.peaks.push_back((self.count, peak));
        let len = self.delay.len() as u64;
        while self.peaks.front().is_some_and(|p| p.0 + len < self.count) {
            self.peaks.pop_front();
        }
        self.count += 1;

        let loudest = self.peaks.front().map_or(0.0, |p| p.1);
        let want = if loudest > CEILING { CEILING / loudest } else { 1.0 };
        let coeff = if want < self.gain { self.attack } else { self.release };
        self.gain = want + (self.gain - want) * coeff;

        self.delay.push_back(x);
        let y = self.delay.pop_front().unwrap_or([0.0; 2]);
        [(y[0] * self.gain).clamp(-CEILING, CEILING), (y[1] * self.gain).clamp(-CEILING, CEILING)]
    }
}

/// Renders the whole track. `progress` receives 0.0..=1.0.
pub fn render_all(track: Arc<Track>, s: Settings, mut progress: impl FnMut(f32)) -> Vec<f32> {
    let total = track.frames().max(1) as f32;
    let mut p = Processor::new(track, s, 0);
    let skip = p.limiter.delay_len() * 2;
    let mut out = Vec::new();
    let mut blocks = 0u32;
    while p.render(&mut out) {
        blocks += 1;
        if blocks % 64 == 0 {
            progress(p.position() as f32 / total);
        }
    }
    out.drain(..skip.min(out.len()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, amp: f32, secs: f32) -> Arc<Track> {
        let rate = 44100;
        let samples = (0..(rate as f32 * secs) as usize)
            .flat_map(|i| {
                let v = amp * (2.0 * PI * hz * i as f32 / rate as f32).sin();
                [v, v]
            })
            .collect();
        Arc::new(Track { samples, rate })
    }

    /// Frequency estimated from rising zero crossings of the left channel.
    fn pitch(x: &[f32]) -> f32 {
        let l: Vec<f32> = x.chunks_exact(2).map(|f| f[0]).collect();
        let mid = &l[4410..l.len() - 4410];
        let n = mid.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        n as f32 * 44100.0 / mid.len() as f32
    }

    fn peak(x: &[f32]) -> f32 {
        x[8820..x.len() - 8820].iter().fold(0.0, |m, s| m.max(s.abs()))
    }

    fn run(t: &Arc<Track>, speed: f32, follow: bool, bass_db: f32) -> Vec<f32> {
        let s = Settings { speed, pitch_follows_speed: follow, bass_db, bass_hz: 100.0, drive_db: 0.0 };
        render_all(t.clone(), s, |_| {})
    }

    #[test]
    fn speed_changes_length_and_pitch_only_when_asked() {
        let t = sine(440.0, 0.5, 3.0);
        for speed in [0.25, 0.5, 0.8, 1.25, 2.0, 4.0] {
            for follow in [true, false] {
                let out = run(&t, speed, follow, 0.0);
                let secs = out.len() as f32 / 2.0 / 44100.0;
                assert!((secs - 3.0 / speed).abs() < 0.08, "length {secs} at {speed}");
                let want = if follow { 440.0 * speed } else { 440.0 };
                let got = pitch(&out);
                assert!((got - want).abs() < want * 0.02, "pitch {got}, want {want}");
                assert!((peak(&out) - 0.5).abs() < 0.06, "level {}", peak(&out));
            }
        }
    }

    #[test]
    fn unchanged_settings_keep_audio_intact() {
        let t = sine(1000.0, 0.5, 1.0);
        let out = run(&t, 1.0, true, 0.0);
        assert_eq!(out.len(), t.samples.len());
        for (a, b) in out.iter().zip(&t.samples) {
            assert!((a - b).abs() < 1e-3);
        }
    }

    #[test]
    fn bass_boost_lifts_lows_not_highs() {
        let low = run(&sine(40.0, 0.1, 2.0), 1.0, true, 12.0);
        let high = run(&sine(4000.0, 0.1, 2.0), 1.0, true, 12.0);
        assert!(peak(&low) > 0.33, "low {}", peak(&low));
        assert!((peak(&high) - 0.1).abs() < 0.01, "high {}", peak(&high));
    }

    #[test]
    fn distortion_changes_tone_not_volume() {
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        for (amp, bass_db) in [(0.05, 0.0), (0.2, 0.0), (0.8, 0.0), (0.3, 18.0), (0.5, MAX_BASS_DB)] {
            let t = sine(60.0, amp, 3.0);
            let base = Settings { bass_db, ..Default::default() };
            let clean = render_all(t.clone(), base, |_| {});
            let dirty = render_all(t, Settings { drive_db: MAX_DRIVE_DB, ..base }, |_| {});
            // Skip the first second while the levels settle.
            let (a, b) = (rms(&clean[88200..]), rms(&dirty[88200..]));
            assert!(b <= a * 1.03 && b >= a * 0.9, "amp {amp} bass {bass_db}: {a} -> {b}");
            // Squarer wave: its peak sits much closer to its average.
            let crest = peak(&dirty[88200..]) / b;
            assert!(crest < 1.25, "crest {crest}"); // a clean sine is 1.41
        }
    }

    #[test]
    fn loud_boost_never_clips() {
        let out = run(&sine(50.0, 0.95, 2.0), 1.0, true, MAX_BASS_DB);
        assert!(out.iter().all(|s| s.abs() <= CEILING));
        // Turned down smoothly rather than squared off.
        let flat = out.iter().filter(|s| s.abs() >= CEILING - 1e-6).count();
        assert!(flat < out.len() / 100, "{flat} clipped samples");
    }
}
