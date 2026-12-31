//! What is done to the equaliser as a whole: its two kinds, the bands of the
//! free one, profiles for headphones, and the curves the person keeps.

use gpui_kit::Context;
use symphh_engine::autoeq::{self, Profile};
use symphh_engine::equaliser::{Band, HZ, MOST, Shape};
use symphh_engine::player::Effects;

use super::Session;
use super::own::Curve;
use crate::phone;

/// The bands that the free equaliser begins with. They change nothing yet.
fn first_bands() -> Vec<Band> {
    let peak = |hz| Band::peak(hz, 0., 1.);
    let shelf = |shape, hz| Band { shape, hz, gain: 0., q: 0.7 };
    vec![shelf(Shape::LowShelf, 100.), peak(300.), peak(1000.), peak(3000.), shelf(Shape::HighShelf, 10_000.)]
}

/// Where a new band is of most use: in the middle of the widest gap, by how
/// far apart frequencies sound.
fn widest_gap(bands: &[Band]) -> f32 {
    let mut at: Vec<f32> = bands.iter().map(|band| band.hz).chain([HZ.0, HZ.1]).collect();
    at.sort_by(f32::total_cmp);
    let gap = at.windows(2).max_by(|a, b| (a[1] / a[0]).total_cmp(&(b[1] / b[0])));
    let hz = gap.map_or(1000., |gap| (gap[0] * gap[1]).sqrt());
    // To two digits: 1,300 and not 1,284.
    let step = 10f32.powf(hz.log10().floor() - 1.);
    (hz / step).round() * step
}

impl Curve {
    /// What is set now, under this name.
    pub fn of(name: String, effects: &Effects) -> Self {
        match effects.parametric {
            true => Self { name, gains: [0.; 10], bands: effects.bands.clone(), preamp: Some(effects.preamp) },
            false => Self { name, gains: effects.eq, bands: Vec::new(), preamp: None },
        }
    }

    /// It has bands that stand anywhere, and not the ten fixed ones.
    pub fn is_free(&self) -> bool {
        !self.bands.is_empty()
    }

    pub fn is_on(&self, effects: &Effects) -> bool {
        match self.is_free() {
            true => effects.parametric && self.bands == effects.bands,
            false => !effects.parametric && self.gains == effects.eq,
        }
    }

    /// A curve is picked to be heard, so the equaliser goes on with it.
    fn set(&self, effects: &mut Effects) {
        effects.parametric = self.is_free();
        match self.is_free() {
            true => effects.bands = self.bands.clone(),
            false => effects.eq = self.gains,
        }
        effects.preamp = self.preamp.unwrap_or(effects.preamp);
        effects.eq_on = true;
    }
}

/// Put it among the others, in the place of one of the same name.
fn keep(curves: &mut Vec<Curve>, new: Curve) {
    match curves.iter_mut().find(|curve| curve.name == new.name) {
        Some(old) => *old = new,
        None => curves.push(new),
    }
}

impl Session {
    fn effects(&mut self, change: impl FnOnce(&mut Effects), cx: &mut Context<Self>) {
        self.change_settings(|settings| change(&mut settings.playback.effects), cx);
    }

    /// Bands that stand anywhere, or the ten fixed ones.
    pub fn free_bands(&mut self, free: bool, cx: &mut Context<Self>) {
        self.effects(
            |effects| {
                effects.parametric = free;
                if free && effects.bands.is_empty() {
                    effects.bands = first_bands();
                }
            },
            cx,
        );
    }

    /// `done`: the finger was lifted, so it is time to save it.
    pub fn set_band(&mut self, n: usize, to: Band, done: bool, cx: &mut Context<Self>) {
        self.try_settings(
            |settings| {
                let effects = &mut settings.playback.effects;
                if let Some(band) = effects.bands.get_mut(n) {
                    // Whoever moves a band wants to hear it.
                    effects.eq_on |= *band != to;
                    *band = to.tidied();
                }
            },
            cx,
        );
        if done {
            self.write_settings(cx);
        }
    }

    /// Its place among the bands. `None` when there are as many as can be.
    pub fn add_band(&mut self, cx: &mut Context<Self>) -> Option<usize> {
        let bands = &self.settings.playback.effects.bands;
        let new = Band::peak(widest_gap(bands), 0., 1.);
        let n = bands.len();
        if n >= MOST {
            self.say(format!("{MOST} bands are the most there can be"), cx);
            return None;
        }
        self.effects(|effects| effects.bands.push(new), cx);
        Some(n)
    }

    pub fn drop_band(&mut self, n: usize, cx: &mut Context<Self>) {
        self.effects(
            |effects| {
                if n < effects.bands.len() {
                    effects.bands.remove(n);
                }
            },
            cx,
        );
    }

    pub fn save_curve(&mut self, name: String, cx: &mut Context<Self>) {
        let curve = Curve::of(name, &self.settings.playback.effects);
        self.change_own(|own| keep(&mut own.curves, curve), cx);
    }

    pub fn use_curve(&mut self, curve: &Curve, cx: &mut Context<Self>) {
        self.effects(|effects| curve.set(effects), cx);
    }

    pub fn drop_curve(&mut self, curve: &Curve, cx: &mut Context<Self>) {
        self.change_own(|own| own.curves.retain(|one| one != curve), cx);
    }

    /// Set the equaliser to a profile. `name`: whose it is, to keep it under.
    pub fn use_profile(&mut self, profile: Profile, name: Option<String>, cx: &mut Context<Self>) {
        let Profile { preamp, mut bands } = profile;
        bands.sort_by(|a, b| a.hz.total_cmp(&b.hz));
        let curve = Curve { name: name.unwrap_or_default(), gains: [0.; 10], bands, preamp: Some(preamp) };
        self.use_curve(&curve, cx);
        if curve.name.is_empty() {
            return self.say("The profile is set. Save it to keep it.", cx);
        }
        self.say(format!("Set for {}", curve.name), cx);
        self.change_own(|own| keep(&mut own.curves, curve), cx);
    }

    /// Ask for a file with a profile in it.
    pub fn open_profile(&mut self, cx: &mut Context<Self>) {
        let opened = phone::open_text();
        cx.spawn(async move |this, cx| {
            let Ok(Some(text)) = opened.await else { return };
            this.update(cx, |this, cx| match autoeq::read(&text) {
                Some(profile) => this.use_profile(profile, None, cx),
                None => this.say("There is no equaliser profile in this file", cx),
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Band, Curve, Effects, first_bands, keep, widest_gap};

    fn free(name: &str, gain: f32) -> Curve {
        Curve { name: name.into(), gains: [0.; 10], bands: vec![Band::peak(1000., gain, 1.)], preamp: Some(-gain) }
    }

    #[test]
    fn a_new_band_goes_where_there_is_none() {
        assert_eq!(widest_gap(&[]), 630.);
        assert_eq!(widest_gap(&[Band::peak(630., 0., 1.)]), 3500.);
        let mut bands = first_bands();
        let new = widest_gap(&bands);
        assert!(bands.iter().all(|band| band.hz != new));
        bands.push(Band::peak(new, 0., 1.));
        assert_ne!(widest_gap(&bands), new);
    }

    #[test]
    fn a_curve_of_either_kind_is_set_and_known_again() {
        let mut effects = Effects { preamp: -2., ..Default::default() };
        let (profile, ten) = (free("IEM", 5.), Curve { name: "Warm".into(), gains: [2.; 10], bands: vec![], preamp: None });
        profile.set(&mut effects);
        assert!(profile.is_on(&effects) && !ten.is_on(&effects) && effects.eq_on);
        assert_eq!(effects.preamp, -5.);
        assert_eq!(Curve::of("IEM".into(), &effects), profile);
        ten.set(&mut effects);
        assert!(ten.is_on(&effects) && !profile.is_on(&effects));
        assert_eq!(effects.preamp, -5., "ten bands say nothing of it");
        assert_eq!(Curve::of("Warm".into(), &effects), ten);
    }

    #[test]
    fn a_curve_takes_the_place_of_its_namesake() {
        let mut curves = vec![free("A", 1.), free("B", 2.)];
        keep(&mut curves, free("A", 3.));
        keep(&mut curves, free("C", 4.));
        assert_eq!(curves, [free("A", 3.), free("B", 2.), free("C", 4.)]);
    }

    #[test]
    fn a_curve_saved_before_there_were_free_bands_is_read() {
        let curve: Curve = serde_json::from_str(r#"{"name":"Warm","gains":[1,1,1,1,1,1,1,1,1,1]}"#).unwrap();
        assert_eq!(curve, Curve { name: "Warm".into(), gains: [1.; 10], bands: vec![], preamp: None });
    }
}
