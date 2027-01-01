//! Native lighting effects. An effect is sampled lazily at a canvas point: `u`, `v` in 0..1
//! (left→right, top→bottom across a device) and effect time `t` (seconds scaled by the speed
//! setting, see `Clock`). No canvas buffer exists, so a frame costs exactly one sample per LED.
//!
//! LEDs are linear emitters: a channel at 128 puts out half the light of 255, which the eye reads
//! as far more than half. So brightness envelopes here are squared (a cheap gamma) to make fades
//! look even, and the rainbow keeps its total light output roughly level instead of flaring at
//! yellow, cyan and magenta the way plain HSV does.

use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

/// How hot the PC runs, 0 (at or below the cool end of the range) to 1 (at or above the hot end),
/// for the temperature effect. One value for the whole process, so `sample` stays a plain
/// function of position and time: the engine's heat thread writes it, the app copies the
/// service's value for its preview.
static HEAT: AtomicU32 = AtomicU32::new(0);

pub fn heat() -> f32 {
    f32::from_bits(HEAT.load(Ordering::Relaxed))
}

pub fn set_heat(h: f32) {
    HEAT.store(if h.is_finite() { h.clamp(0.0, 1.0) } else { 0.0 }.to_bits(), Ordering::Relaxed);
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Static,
    Breathing,
    Spectrum,
    Rainbow,
    Gradient,
    Aurora,
    Ripple,
    Ember,
    Comet,
    Starlight,
    Thermal,
    Hotaru,
    Yoake,
    Tsukiyo,
    Momiji,
    Shinkai,
    Hanabi,
    Sakura,
    Chochin,
}

impl Kind {
    pub const ALL: [Kind; 19] = [
        Kind::Static,
        Kind::Breathing,
        Kind::Spectrum,
        Kind::Rainbow,
        Kind::Gradient,
        Kind::Aurora,
        Kind::Ripple,
        Kind::Ember,
        Kind::Comet,
        Kind::Starlight,
        Kind::Thermal,
        Kind::Hotaru,
        Kind::Yoake,
        Kind::Tsukiyo,
        Kind::Momiji,
        Kind::Shinkai,
        Kind::Hanabi,
        Kind::Sakura,
        Kind::Chochin,
    ];

    /// The name used in the config file and on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Breathing => "breathing",
            Self::Spectrum => "spectrum",
            Self::Rainbow => "rainbow",
            Self::Gradient => "gradient",
            Self::Aurora => "aurora",
            Self::Ripple => "ripple",
            Self::Ember => "ember",
            Self::Comet => "comet",
            Self::Starlight => "starlight",
            Self::Thermal => "thermal",
            Self::Hotaru => "hotaru",
            Self::Yoake => "yoake",
            Self::Tsukiyo => "tsukiyo",
            Self::Momiji => "momiji",
            Self::Shinkai => "shinkai",
            Self::Hanabi => "hanabi",
            Self::Sakura => "sakura",
            Self::Chochin => "chochin",
        }
    }

    /// One of the eight that belong to a theme of the window. They keep their Japanese names in every language.
    pub fn is_theme(self) -> bool {
        matches!(self, Self::Hotaru | Self::Yoake | Self::Tsukiyo | Self::Momiji | Self::Shinkai | Self::Hanabi | Self::Sakura | Self::Chochin)
    }

    /// The name shown in the app and the tray menu, in English: `words::tr` knows the others.
    pub fn label(self) -> &'static str {
        match self {
            Self::Static => "Static",
            Self::Breathing => "Breathing",
            Self::Spectrum => "Spectrum",
            Self::Rainbow => "Rainbow",
            Self::Gradient => "Gradient",
            Self::Aurora => "Aurora",
            Self::Ripple => "Ripple",
            Self::Ember => "Ember",
            Self::Comet => "Comet",
            Self::Starlight => "Starlight",
            Self::Thermal => "Temperature",
            Self::Hotaru => "Hotaru",
            Self::Yoake => "Yoake",
            Self::Tsukiyo => "Tsukiyo",
            Self::Momiji => "Momiji",
            Self::Shinkai => "Shinkai",
            Self::Hanabi => "Hanabi",
            Self::Sakura => "Sakura",
            Self::Chochin => "Chōchin",
        }
    }

    /// One line on what the effect does, for the app.
    pub fn about(self) -> &'static str {
        match self {
            Self::Static => "One steady color. Sent once, then costs nothing.",
            Self::Breathing => "The color swells out from the middle of each device and drains back, quick in, slow out.",
            Self::Spectrum => "Everything drifts through the color wheel together, each device leaning a little ahead at one end.",
            Self::Rainbow => "A rainbow flows across each device, stretching and easing as it goes.",
            Self::Gradient => "The two colors flow through each other in long, uneven waves.",
            Self::Aurora => "Slow curtains of the two colors, with bright ribbons drifting through darker sky.",
            Self::Ripple => "Rings spread out from the middle of each device; the second color rides the crests.",
            Self::Ember => "A bed of coals in the first color, flaring to the second where it runs hot.",
            Self::Comet => "A comet in the second color crosses each device, trailing the first.",
            Self::Starlight => "A dim sky in the first color with stars glinting in the second.",
            Self::Thermal => "The first color while the PC is cool, fading to the second as it heats up. Costs nothing while the temperature holds.",
            Self::Hotaru => "Fireflies over dark grass: each light wakes, glows and fades in its own time.",
            Self::Yoake => "First light: indigo warms to rose and gold, and the horizon wanders.",
            Self::Tsukiyo => "Moonlight on still water: silver ripples pass over deep blue.",
            Self::Momiji => "Maple leaves: reds and oranges drift past each other, with gold between.",
            Self::Shinkai => "The deep sea: something glows teal, then violet, and is gone again.",
            Self::Hanabi => "Fireworks: one after another bursts somewhere on each device and spreads out.",
            Self::Sakura => "Cherry petals: soft pinks in the wind, with a pale one now and then.",
            Self::Chochin => "Paper lanterns: red and amber by turns, flickering like candles.",
        }
    }

    /// How many of the two colors the effect uses: 0 (it makes its own), 1 or 2.
    pub fn colors(self) -> u8 {
        match self {
            Self::Spectrum | Self::Rainbow => 0,
            Self::Hotaru | Self::Yoake | Self::Tsukiyo | Self::Momiji => 0,
            Self::Shinkai | Self::Hanabi | Self::Sakura | Self::Chochin => 0,
            Self::Static | Self::Breathing => 1,
            _ => 2,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "static" | "solid" => Self::Static,
            "breathing" | "breathe" => Self::Breathing,
            "spectrum" | "cycle" => Self::Spectrum,
            "rainbow" | "wave" => Self::Rainbow,
            "gradient" => Self::Gradient,
            "aurora" => Self::Aurora,
            "ripple" | "pulse" => Self::Ripple,
            "ember" | "fire" => Self::Ember,
            "comet" | "chase" => Self::Comet,
            "starlight" | "twinkle" | "stars" => Self::Starlight,
            "thermal" | "temperature" | "temp" | "heat" => Self::Thermal,
            other => return Self::ALL.into_iter().find(|k| k.name() == other),
        })
    }
}

/// Effect time: seconds scaled by the speed setting, accumulated so a speed change bends the
/// motion instead of making it jump. Kept in f64: the service runs for weeks, and after a few
/// days an f32 count of seconds can no longer tell one frame from the next.
#[derive(Debug, Clone)]
pub struct Clock {
    at: Instant,
    t: f64,
    speed: f32,
}

impl Clock {
    pub fn new(speed: f32) -> Self {
        Self { at: Instant::now(), t: 0.0, speed }
    }

    pub fn now(&self) -> f64 {
        self.t + self.at.elapsed().as_secs_f64() * self.speed as f64
    }

    pub fn set_speed(&mut self, speed: f32) {
        if speed != self.speed {
            self.t = self.now();
            self.at = Instant::now();
            self.speed = speed;
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    pub kind: Kind,
    pub color: [u8; 3],
    pub color2: [u8; 3],
    /// Multiplier on the base rate; 1.0 is one cycle every few seconds. Applied by `Clock`,
    /// not by `sample`.
    pub speed: f32,
    /// 0..1, applied to every sample.
    pub brightness: f32,
}

impl Effect {
    /// Whether what the effect shows can change by itself.
    pub fn animated(&self) -> bool {
        self.kind != Kind::Static
    }

    /// Whether the effect moves with the clock and so needs frames at the frame cap. The
    /// temperature effect doesn't: it changes only when the heat value does.
    pub fn timed(&self) -> bool {
        !matches!(self.kind, Kind::Static | Kind::Thermal)
    }

    /// The color at canvas point (`u`, `v`) at effect time `t` (from a `Clock`).
    pub fn sample(&self, u: f32, v: f32, t: f64) -> [u8; 3] {
        let (c1, c2) = (to_f(self.color), to_f(self.color2));
        let rgb = match self.kind {
            Kind::Static => c1,
            Kind::Breathing => {
                // A 4 s breath: quick in, slow out, never fully dark. It blooms from the middle of
                // the device, whose edges follow about half a second later.
                let d = (u - 0.5).abs() + 0.35 * (v - 0.5).abs();
                let p = (cycle(t, 4.0) - 0.28 * d).rem_euclid(1.0);
                let k = if p < 0.42 { smooth(p / 0.42) } else { 1.0 - smooth((p - 0.42) / 0.58) };
                scale(c1, 0.06 + 0.94 * k * k)
            }
            // The whole setup moves through the wheel together; one end of each device runs a
            // little ahead of the other, so a strip shows a soft lean instead of a flat color.
            Kind::Spectrum => hue(cycle(t, 10.0) + 0.08 * (u - 0.5) + 0.04 * (v - 0.5)),
            Kind::Rainbow => {
                // A slow swell stretches and squeezes the bands as they travel.
                let swell = 0.05 * (TAU * (0.5 * u + cycle(t, 13.0))).sin();
                hue(u + 0.25 * v + swell - cycle(t, 5.0))
            }
            Kind::Gradient => {
                // A long wave one way and a shorter, slower one the other: the boundary between
                // the colors wanders instead of marching.
                let a = (TAU * (u + 0.25 * v - cycle(t, 5.0))).sin();
                let b = (TAU * (1.6 * u - 0.4 * v + cycle(t, 8.5)) + 1.3).sin();
                mix(c1, c2, smooth(0.5 + 0.36 * a + 0.14 * b))
            }
            Kind::Aurora => {
                // Two warped waves: one picks the color, the other is the light itself, so bright
                // ribbons of either color drift through a dim sky.
                let warp = 1.2 * (TAU * (0.45 * u + cycle(t, 9.0))).sin();
                let m = 0.5 + 0.5 * (TAU * (0.9 * u + 0.3 * v - cycle(t, 6.0)) + warp).sin();
                let fold = 1.9 * (TAU * (0.6 * u - cycle(t, 11.0))).sin();
                let r = 0.5 + 0.5 * (TAU * (1.7 * u - 0.5 * v + cycle(t, 7.3)) + fold).sin();
                scale(mix(c1, c2, smooth(m)), 0.14 + 0.86 * r * r)
            }
            Kind::Ripple => {
                // Rings leave the middle of the device every 3 s and fade a little on the way out.
                let d = 2.0 * ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
                let w = 0.5 + 0.5 * (TAU * (1.25 * d - cycle(t, 3.0))).cos();
                let crest = w.powi(4) * (1.0 - 0.35 * d.min(1.0));
                mix(scale(c1, 0.16 + 0.84 * w * w), c2, crest)
            }
            Kind::Ember => {
                // Slow, broad heat plus a quicker, finer flicker. Cold coals stay dim in the first
                // color; only the hottest spots turn to the second.
                let x = u + 0.4 * v;
                let heat = 0.65 * noise(4.0 * x, 0.5 * t) + 0.35 * noise(11.0 * x + 7.3, 1.3 * t);
                let h = ((heat - 0.2) / 0.7).clamp(0.0, 1.0);
                scale(mix(c1, c2, smooth((h - 0.68) / 0.32)), 0.10 + 0.90 * h * h)
            }
            Kind::Comet => {
                // The head crosses in 1.75 s and stays off the far end for as long again, so the
                // tail has burnt out before the next pass.
                let head = -0.1 + 2.0 * cycle(t, 3.5);
                let behind = head - (u + 0.15 * (v - 0.5));
                let k = if behind >= 0.0 { (-behind / 0.22).exp() } else { smooth(1.0 + behind / 0.04) };
                scale(mix(c1, c2, k * k), 0.08 + 0.92 * k)
            }
            Kind::Starlight => {
                // Every LED keeps its own slow clock; on some of its turns it glints.
                let sky = scale(c1, 0.20 + 0.06 * (TAU * (1.3 * u + cycle(t, 12.0))).sin());
                let id = hash((u * 1021.0) as u32, (v * 1019.0) as u32);
                let turn = t / (2.4 + 2.4 * unit(id) as f64) + unit(hash(id, 1)) as f64;
                let n = hash(id, turn.floor() as i64 as u32);
                if unit(n) < 0.4 {
                    let glint = (PI * turn.fract() as f32).sin().powi(6) * (0.55 + 0.45 * unit(hash(n, 2)));
                    mix(sky, mix(c2, [1.0; 3], 0.25), glint)
                } else {
                    sky
                }
            }
            // One color for the whole setup, set by the heat value; the far end of each device
            // reads a touch warmer, so a strip shows a soft lean instead of a flat fill.
            Kind::Thermal => mix(c1, c2, smooth(heat() + 0.08 * (u - 0.5) + 0.04 * (v - 0.5))),
            // The eight themes. Their colors are deeper than in the window: what is a soft pink on a
            // screen is nearly white on a light.
            Kind::Hotaru => {
                let id = hash((u * 1021.0) as u32, (v * 1019.0) as u32);
                let turn = t / (2.6 + 2.5 * unit(id) as f64) + unit(hash(id, 1)) as f64;
                let lit = unit(hash(id, turn.floor() as i64 as u32)) < 0.35;
                let glow = if lit { (PI * turn.fract() as f32).sin().powi(4) } else { 0.0 };
                let grass = scale([0.0, 0.10, 0.02], 0.7 + 0.3 * (TAU * (u + cycle(t, 9.0))).sin());
                mix(grass, [0.80, 0.72, 0.03], glow)
            }
            Kind::Yoake => {
                let x = (u + 0.2 * (v - 0.5) + 0.18 * (TAU * (0.48 * u + cycle(t, 12.6))).sin()).clamp(0.0, 1.0);
                let (night, rose, gold) = ([0.05, 0.02, 0.36], [0.72, 0.06, 0.14], [1.0, 0.44, 0.04]);
                if x < 0.5 { mix(night, rose, smooth(2.0 * x)) } else { mix(rose, gold, smooth(2.0 * x - 1.0)) }
            }
            Kind::Tsukiyo => {
                let sway = 1.6 * (TAU * (0.64 * u + cycle(t, 18.0))).sin();
                let r = 0.5 + 0.5 * (TAU * (2.2 * u + 0.5 * v - cycle(t, 7.0)) + sway).sin();
                mix([0.0, 0.015, 0.11], [0.46, 0.60, 0.95], r.powi(4))
            }
            Kind::Momiji => {
                let a = 0.5 + 0.5 * (TAU * (1.43 * u + 0.4 * v - cycle(t, 7.9))).sin();
                let b = 0.5 + 0.5 * (TAU * (0.8 * u - 0.5 * v + cycle(t, 11.4)) + 2.0).sin();
                mix(mix([0.24, 0.0, 0.0], [0.90, 0.13, 0.0], a), [1.0, 0.42, 0.02], 0.75 * b * b * b)
            }
            Kind::Shinkai => {
                let a = 0.5 + 0.5 * (TAU * (1.1 * u + 0.3 * v - cycle(t, 10.5))).sin();
                let b = 0.5 + 0.5 * (TAU * (1.75 * u - 0.4 * v + cycle(t, 7.9)) + 1.0).sin();
                mix(mix([0.0, 0.02, 0.10], [0.0, 0.70, 0.55], a.powi(6)), [0.28, 0.10, 1.0], 0.8 * b.powi(8))
            }
            Kind::Hanabi => {
                // One after another: where and in what color comes from its number.
                const SPARKS: [[f32; 3]; 4] = [[1.0, 0.06, 0.20], [1.0, 0.50, 0.06], [0.06, 0.42, 1.0], [0.45, 0.10, 1.0]];
                let n = (t / 2.2).floor() as i64 as u32;
                let f = cycle(t, 2.2);
                let (cu, cv) = (0.15 + 0.7 * unit(hash(n, 3)), 0.25 + 0.5 * unit(hash(n, 5)));
                let d = ((u - cu).powi(2) + 0.3 * (v - cv).powi(2)).sqrt();
                let flash = smooth(f / 0.12) * (1.0 - smooth(f / 0.34)) * (1.0 - d / 0.10).max(0.0);
                let ring = smooth(f / 0.18) * (1.0 - f).powi(2) * (1.0 - (d - 0.6 * f).abs() / 0.14).max(0.0);
                mix([0.01, 0.0, 0.03], SPARKS[(n % 4) as usize], (flash + 1.3 * ring).min(1.0))
            }
            Kind::Sakura => {
                let a = 0.5 + 0.5 * (TAU * (1.27 * u + 0.4 * v - cycle(t, 9.0))).sin();
                let b = 0.5 + 0.5 * (TAU * (2.7 * u - 0.6 * v + cycle(t, 12.6))).sin();
                mix(mix([0.74, 0.05, 0.20], [0.98, 0.27, 0.42], a), [1.0, 0.66, 0.60], 0.9 * b.powi(5))
            }
            Kind::Chochin => {
                // Five lanterns across a device, a gap between two, each with a candle of its own.
                let x = 5.0 * u.clamp(0.0, 0.999);
                let n = x as u32;
                let paper = smooth((0.5 - (x.fract() - 0.5).abs()) / 0.22);
                let candle = 0.62 + 0.38 * noise(n as f32 * 9.0 + 0.5, 2.3 * t + 31.0 * n as f64);
                let color = if n % 2 == 1 { [1.0, 0.34, 0.03] } else { [0.85, 0.05, 0.01] };
                mix([0.03, 0.004, 0.0], color, paper * candle * candle)
            }
        };
        let b = self.brightness.clamp(0.0, 1.0);
        rgb.map(|c| (c * b * 255.0).round().clamp(0.0, 255.0) as u8)
    }
}

/// `#RRGGBB` (or `RRGGBB`) to bytes.
pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    let n = u32::from_str_radix(s, 16).ok().filter(|_| s.len() == 6)?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

pub fn to_hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

fn to_f(c: [u8; 3]) -> [f32; 3] {
    c.map(|x| x as f32 / 255.0)
}

fn scale(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|x| x * k)
}

fn mix(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
}

/// Where `t` is within a cycle of `period` seconds, 0..1. The division happens in f64, so the
/// result is as fine after a month as in the first second.
fn cycle(t: f64, period: f64) -> f32 {
    (t / period).rem_euclid(1.0) as f32
}

/// Smoothstep: 0 below 0, 1 above 1, eased in between.
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A full-saturation color wheel for LEDs, `h` in turns. Eight evenly spaced anchors give orange
/// and yellow as much room as the other colors (plain HSV squeezes them into a sliver), and the
/// mixed colors are held near the light output of the pure ones.
fn hue(h: f32) -> [f32; 3] {
    const WHEEL: [[f32; 3]; 8] = [
        [1.0, 0.0, 0.0],    // red
        [0.70, 0.30, 0.0],  // orange
        [0.70, 0.70, 0.0],  // yellow
        [0.0, 1.0, 0.0],    // green
        [0.0, 0.70, 0.35],  // aqua
        [0.0, 0.0, 1.0],    // blue
        [0.35, 0.0, 0.70],  // purple
        [0.70, 0.0, 0.35],  // pink
    ];
    let x = h.rem_euclid(1.0) * 8.0;
    let i = (x as usize).min(7);
    mix(WHEEL[i], WHEEL[(i + 1) % 8], x - i as f32)
}

fn hash(a: u32, b: u32) -> u32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77).rotate_left(13);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// A hash as a number in 0..1.
fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / 16_777_216.0
}

/// Smooth value noise in 0..1 over position `x` and time `t`. The time lattice is indexed in f64,
/// so it never coarsens or repeats visibly.
fn noise(x: f32, t: f64) -> f32 {
    let (xi, ti) = (x.floor(), t.floor());
    let (sx, st) = (smooth(x - xi), smooth((t - ti) as f32));
    let (xi, ti) = (xi as i32 as u32, ti as i64 as u32);
    let at = |dx: u32, dt: u32| unit(hash(xi.wrapping_add(dx), ti.wrapping_add(dt)));
    let (a, b) = (at(0, 0) + (at(1, 0) - at(0, 0)) * sx, at(0, 1) + (at(1, 1) - at(0, 1)) * sx);
    a + (b - a) * st
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> impl Iterator<Item = Effect> {
        Kind::ALL.into_iter().map(|kind| Effect { kind, color: [155, 48, 255], color2: [59, 130, 255], speed: 1.0, brightness: 1.0 })
    }

    #[test]
    fn every_name_finds_its_effect() {
        for k in Kind::ALL {
            assert_eq!(Kind::parse(k.name()), Some(k));
            assert!(!k.label().is_empty() && !k.about().is_empty());
        }
        assert_eq!((Kind::parse("Hanabi"), Kind::parse("off"), Kind::parse("")), (Some(Kind::Hanabi), None, None));
    }

    /// Nothing flashes: between two pictures at 30 a second no light jumps, neither at the start,
    /// nor where a cycle ends, nor after a year. And each effect really moves and is never all black.
    #[test]
    fn effects_move_softly_and_never_stand_dark() {
        set_heat(0.5);
        for e in all().filter(|e| e.timed()) {
            for start in [0.0, 86_400.0 * 365.0] {
                let (mut moved, mut most, mut dark) = (0u8, 0u8, 0);
                let at = |i: usize, f: usize| e.sample(i as f32 / 29.0, (i % 3) as f32 / 2.0, start + f as f64 / 30.0);
                for f in 1..1200 {
                    let mut light = 0;
                    for i in 0..30 {
                        let (a, b) = (at(i, f - 1), at(i, f));
                        let d = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap();
                        (moved, most) = (moved.max(a[0].abs_diff(at(i, 0)[0])).max(a[2].abs_diff(at(i, 0)[2])), most.max(d));
                        light = light.max(*b.iter().max().unwrap());
                    }
                    dark = if light < 8 { dark + 1 } else { 0 };
                    assert!(dark < 60, "{:?} is dark for two seconds", e.kind);
                }
                assert!(moved > 40, "{:?} hardly moves: {moved}", e.kind);
                assert!(most <= if e.kind == Kind::Comet { 255 } else { 90 }, "{:?} jumps by {most}", e.kind);
            }
        }
    }

    #[test]
    fn brightness_counts_for_every_effect() {
        for e in all() {
            let black = Effect { brightness: 0.0, ..e };
            assert!((0..30).all(|i| black.sample(i as f32 / 29.0, 0.5, i as f64) == [0; 3]), "{:?}", black.kind);
        }
    }
}
