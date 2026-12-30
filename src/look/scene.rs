//! What moves in the visualiser from one frame to the next, which `drawing`
//! then paints. Like that, it is the desktop app's: with nothing changed in
//! the settings, the same sound gives the same drawing on both.

use std::f32::consts::TAU;

use gpui_kit::{Bounds, Pixels, Window};
use symphh_engine::config::Visualizer;
use symphh_engine::visualizer::{Analyzer, Beats, Peaks, Trail, pairs, scope_layer};

use super::drawing::{
    Drawing, HALO_LAG, HALO_LAYERS, Ink, Motion, RIDGE_EVERY, RIDGES, STYLES, WAVE_LAYERS, WAVE_POINTS, has_flow, is_ring,
    ring_turn,
};
use super::material::Palette;
use super::tall::{self, paint_tunnel};
use crate::session::own::{Own, Tall};

/// How many bands of pitch the sound is taken apart into.
const BANDS: usize = 48;

/// What is drawn: one of the desktop app's styles, or one of the phone's own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Shared(Visualizer),
    Own(Tall),
}

/// Where the cover is while a style shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cover {
    None,
    Round,
    Square,
}

impl Style {
    /// The one that is set.
    pub fn chosen(shared: Visualizer, own: &Own) -> Self {
        own.visual_tall.map_or(Self::Shared(shared), Self::Own)
    }

    /// All of them with their names, the phone's own beside what they are like.
    pub fn all() -> Vec<(Self, &'static str)> {
        let mut all: Vec<_> = STYLES.iter().map(|&(style, name)| (Self::Shared(style), name)).collect();
        let after = |all: &[(Self, &str)], style| all.iter().position(|(at, _)| *at == Self::Shared(style)).map_or(0, |at| at + 1);
        all.insert(after(&all, Visualizer::Wave), (Self::Own(Tall::Wave), "Tall wave"));
        all.insert(after(&all, Visualizer::Led), (Self::Own(Tall::Tunnel), "Tunnel"));
        all
    }

    pub fn cover(self) -> Cover {
        match self {
            Self::Shared(style) if is_ring(style) => Cover::Round,
            Self::Own(Tall::Tunnel) => Cover::Square,
            _ => Cover::None,
        }
    }

    /// Whether it has the whole screen, and words stand over it.
    pub fn fills_screen(self) -> bool {
        matches!(self, Self::Own(_))
    }

    /// Whether it can be drawn in colours that flow along it.
    pub fn has_flow(self) -> bool {
        match self {
            Self::Shared(style) => has_flow(style),
            Self::Own(_) => true,
        }
    }

    /// Room at the sides, for what looks cut off at the screen's edge.
    pub fn beside(self) -> f32 {
        use Visualizer::*;
        match self {
            Self::Shared(Bars | Led | Dots | AsciiBars | AsciiWave) => 14.,
            _ => 0.,
        }
    }
}

/// How it is to answer to the sound. `AS_IT_IS` is the desktop app's way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    pub strength: f32,
    /// 0..=1. More, and it follows more slowly.
    pub smoothness: f32,
}

impl Feel {
    #[cfg(test)]
    pub const AS_IT_IS: Self = Self { strength: 1., smoothness: 0. };
}

pub struct Scene {
    analyzer: Analyzer,
    levels: Vec<f32>,
    strength: f32,
    wave: Vec<f32>,
    /// The recent high of each layer of the wave.
    wave_peaks: [f32; WAVE_LAYERS.len()],
    /// How far the styles round the cover have turned, in radians.
    turn: f32,
    halo: Trail,
    ridges: Trail,
    peaks: Peaks,
    beats: Beats,
    /// How many frames of the tunnel have set out, and the way of the next.
    flight: f32,
}

impl Scene {
    pub fn new() -> Self {
        Self {
            analyzer: Analyzer::new(BANDS),
            levels: vec![0.; BANDS],
            strength: 1.,
            wave: vec![0.; WAVE_POINTS * WAVE_LAYERS.len()],
            wave_peaks: [0.; WAVE_LAYERS.len()],
            turn: 0.,
            halo: Trail::new(1. / 60., HALO_LAYERS * HALO_LAG),
            ridges: Trail::new(RIDGE_EVERY, RIDGES),
            peaks: Peaks::default(),
            beats: Beats::default(),
            // As if it had been flying for a while.
            flight: tall::FRAMES as f32,
        }
    }

    /// How lively the music is, 0..=1.
    pub fn energy(&self) -> f32 {
        self.levels.iter().sum::<f32>() / self.levels.len().max(1) as f32
    }

    /// Whether anything of the last sound is still to be seen going.
    pub fn restless(&self) -> bool {
        self.levels.iter().any(|level| *level > 0.002) || self.wave.iter().any(|value| value.abs() > 0.002)
    }

    /// `seconds` have passed, and these are the latest `samples`: none when
    /// nothing plays, and it falls away on its own.
    pub fn step(&mut self, style: Style, samples: &[f32], rate: u32, playing: bool, seconds: f32, feel: Feel) {
        // The styles round the cover look slow with the smoothing that suits bars.
        self.analyzer.set_quick(style.cover() != Cover::None);
        self.analyzer.step(samples, rate, seconds);
        self.strength = feel.strength;
        let share = match feel.smoothness > 0. {
            true => 1. - (-seconds * (26. - 22. * feel.smoothness.min(1.))).exp(),
            false => 1.,
        };
        for (shown, level) in self.levels.iter_mut().zip(self.analyzer.levels()) {
            let level = (level * feel.strength).min(1.);
            *shown = if share < 1. { *shown + (level - *shown) * share } else { level };
        }
        if matches!(style, Style::Shared(Visualizer::Wave) | Style::Own(Tall::Wave)) {
            self.step_wave(samples, seconds);
        } else {
            self.wave.fill(0.);
        }
        if playing {
            // A full turn about every 50 seconds, a little quicker when it is loud.
            self.turn = (self.turn + seconds.min(0.1) * (0.08 + 0.25 * self.energy())) % TAU;
        }
        match style {
            Style::Shared(Visualizer::Halo) => self.halo.step(&self.levels, seconds),
            Style::Shared(Visualizer::Ridges) => self.ridges.step(&self.levels, seconds),
            Style::Shared(Visualizer::Led) => self.peaks.step(&pairs(&self.levels), seconds),
            Style::Shared(Visualizer::Dots) => self.beats.step(self.bass(), seconds),
            Style::Own(Tall::Tunnel) if playing => self.flight += seconds.min(0.1) * (0.5 + 5. * self.bass().powi(2)),
            _ => {}
        }
    }

    /// How strong the lowest pitches are.
    fn bass(&self) -> f32 {
        self.levels.iter().take(6).sum::<f32>() / 6.
    }

    /// Each layer eases towards its newest waveform at its own pace, and all
    /// of them settle back to a flat line when nothing plays. A layer is
    /// scaled by its own recent peak, so loud and quiet music fill the same
    /// height and nothing is ever clipped flat.
    fn step_wave(&mut self, samples: &[f32], seconds: f32) {
        let fade = (-seconds.min(0.1) * 0.8).exp();
        let layers = WAVE_LAYERS.iter().zip(self.wave.chunks_mut(WAVE_POINTS)).zip(self.wave_peaks.iter_mut());
        for ((layer, shown), peak) in layers {
            let target = scope_layer(samples, WAVE_POINTS, layer.span, layer.back, layer.blur, layer.lock);
            let pull = 1. - (-seconds.min(0.1) * layer.pull).exp();
            for (shown, new) in shown.iter_mut().zip(target) {
                *shown += (new - *shown) * pull;
            }
            // Measured after easing, which itself flattens busy sound.
            let loudest = shown.iter().fold(0f32, |top, v| top.max(v.abs()));
            *peak = (*peak * fade).max(loudest);
        }
    }

    /// The picture of this moment, for a place `width` wide. `half` is half
    /// the side of the cover that the tunnel begins at.
    pub fn picture(&self, style: Style, rotate: bool, ink: Ink, p: Palette, width: f32, half: f32) -> Picture {
        let style = match style {
            Style::Shared(style) => style,
            Style::Own(Tall::Wave) => return Picture::Wave { wave: self.scaled_wave(), ink, p },
            Style::Own(Tall::Tunnel) => {
                return Picture::Tunnel { levels: self.levels.clone(), flight: self.flight, half, ink };
            }
        };
        let levels = match style {
            Visualizer::Wave => self.scaled_wave(),
            _ => for_width(style, self.levels.clone(), width),
        };
        let motion = match style {
            Visualizer::Halo => Motion::Halo(self.halo.frames().cloned().collect()),
            Visualizer::Ridges => Motion::Ridges {
                past: self.ridges.frames().cloned().collect(),
                part: self.ridges.part(),
                number: self.ridges.taken(),
            },
            Visualizer::Dots => Motion::Beats(self.beats.ages().to_vec()),
            Visualizer::Led => Motion::Peaks(self.peaks.marks()),
            _ => Motion::None,
        };
        Picture::Shared(Drawing { style, levels, motion, ink, turn: ring_turn(rotate, self.turn), p })
    }

    /// Scale each layer to its height; near silence stays near flat instead of
    /// being blown up.
    fn scaled_wave(&self) -> Vec<f32> {
        let mut wave = self.wave.clone();
        for ((layer, shown), peak) in WAVE_LAYERS.iter().zip(wave.chunks_mut(WAVE_POINTS)).zip(self.wave_peaks) {
            let scale = layer.height * self.strength / peak.max(0.01);
            shown.iter_mut().for_each(|value| *value *= scale);
        }
        wave
    }
}

/// One moment of the visualiser, ready to be painted.
pub enum Picture {
    Shared(Drawing),
    Wave { wave: Vec<f32>, ink: Ink, p: Palette },
    Tunnel { levels: Vec<f32>, flight: f32, half: f32, ink: Ink },
}

impl Picture {
    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        match self {
            Self::Shared(drawing) => drawing.paint(bounds, window),
            Self::Wave { wave, ink, p } => tall::paint_wave(wave, bounds, ink, *p, window),
            Self::Tunnel { levels, flight, half, ink } => paint_tunnel(levels, *flight, *half, bounds, ink, window),
        }
    }

    /// How large the cover in the middle is, as a share of the drawing, from
    /// its middle to its edge.
    pub fn cover_radius(&self) -> f32 {
        match self {
            Self::Shared(drawing) => drawing.cover_radius(),
            _ => 0.,
        }
    }
}

/// Dots and characters stand in columns, and on a screen as narrow as a
/// phone's each of the 48 would be too small to see. There two make one, the
/// louder of them, as they do for the LEDs everywhere.
fn for_width(style: Visualizer, levels: Vec<f32>, width: f32) -> Vec<f32> {
    let columns = matches!(style, Visualizer::Dots | Visualizer::AsciiBars | Visualizer::AsciiWave);
    if columns && width / (levels.len().max(1) as f32) < 12. { pairs(&levels) } else { levels }
}

/// A style as the menu shows it, caught in the middle of a song.
pub fn sample(style: Style, rotate: bool, ink: Ink, p: Palette, width: f32, half: f32) -> Picture {
    let wave = || {
        let wave = |(n, layer): (usize, &super::drawing::WaveLayer)| {
            let height = layer.height;
            (0..WAVE_POINTS).map(move |i| {
                let x = i as f32 / WAVE_POINTS as f32 * TAU;
                let ends = (x / 2.).sin();
                height * ends * ((x * 3. + n as f32).sin() * 0.7 + (x * 7. + n as f32 * 2.).sin() * 0.3)
            })
        };
        WAVE_LAYERS.iter().enumerate().flat_map(wave).collect()
    };
    let mut levels = super::drawing::sample_levels(0.);
    if matches!(style, Style::Shared(Visualizer::Ring | Visualizer::RingBands)) {
        // Their lines are as wide in a small picture as in a large one, and
        // there is little room between the cover and the edge.
        levels.iter_mut().for_each(|level| *level *= 0.3);
    }
    match style {
        Style::Shared(style) => Picture::Shared(Drawing {
            style,
            // The Wave style draws waveforms, not levels.
            levels: if style == Visualizer::Wave { wave() } else { for_width(style, levels, width) },
            motion: Motion::sample(style),
            ink,
            // A little way round, as it would be caught while turning.
            turn: ring_turn(rotate, 0.4),
            p,
        }),
        Style::Own(Tall::Wave) => Picture::Wave { wave: wave(), ink, p },
        Style::Own(Tall::Tunnel) => Picture::Tunnel { levels, flight: tall::FRAMES as f32 + 0.4, half, ink },
    }
}

#[cfg(test)]
mod tests {
    use symphh_engine::config::Visualizer;
    use symphh_engine::visualizer::Analyzer;

    use super::{Feel, Scene, Style, for_width};

    /// A little of a song: a few tones that come and go.
    fn song(frame: usize) -> Vec<f32> {
        let at = |i: usize| (frame * 800 + i) as f32 / 48_000.;
        let tone = |t: f32, pitch: f32, beat: f32| (t * pitch * std::f32::consts::TAU).sin() * (t * beat).sin().abs();
        (0..4096).map(|i| 0.3 * (tone(at(i), 80., 9.) + tone(at(i), 700., 5.) + tone(at(i), 5_000., 3.))).collect()
    }

    #[test]
    fn untouched_it_moves_as_the_desktops_does() {
        for style in [Visualizer::Ring, Visualizer::Bars] {
            let (mut scene, mut desktop) = (Scene::new(), Analyzer::new(48));
            desktop.set_quick(style == Visualizer::Ring);
            for frame in 0..90 {
                scene.step(Style::Shared(style), &song(frame), 48_000, true, 1. / 60., Feel::AS_IT_IS);
                desktop.step(&song(frame), 48_000, 1. / 60.);
                assert_eq!(scene.levels, desktop.levels(), "{style:?}, frame {frame}");
            }
            assert!(scene.energy() > 0.01, "there was something to compare");
        }
    }

    #[test]
    fn smoothness_slows_it_and_strength_lifts_it() {
        let after = |feel: Feel| {
            let mut scene = Scene::new();
            (0..4).for_each(|frame| scene.step(Style::Shared(Visualizer::Bars), &song(frame), 48_000, true, 1. / 60., feel));
            scene.energy()
        };
        let plain = after(Feel::AS_IT_IS);
        assert!(after(Feel { strength: 1.5, smoothness: 0. }) > plain);
        assert!(after(Feel { strength: 1., smoothness: 1. }) < plain);
    }

    #[test]
    fn every_style_can_be_picked_once() {
        let all = Style::all();
        assert_eq!(all.len(), 14);
        assert!(all.iter().enumerate().all(|(n, (style, _))| all[..n].iter().all(|(other, _)| other != style)));
    }

    #[test]
    fn columns_are_never_too_thin_to_see() {
        assert_eq!(for_width(Visualizer::Dots, vec![0.; 48], 390.).len(), 24);
        assert_eq!(for_width(Visualizer::Dots, vec![0.; 48], 1200.).len(), 48);
        assert_eq!(for_width(Visualizer::Ring, vec![0.; 48], 390.).len(), 48);
    }
}
