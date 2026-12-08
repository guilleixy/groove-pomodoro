//! The chimes that mark the end of a phase.
//!
//! They aren't recordings: each one is a few notes synthesized here, every note a handful of
//! sine partials with their own decay, so there are no audio files to ship or license. A
//! [`SoundTheme`] sets the instrument (which partials, how fast they fade, how high it plays).
//! The samples are played with the Web Audio API on the web and through `cpal` on the desktop.

use std::f32::consts::TAU;

use crate::pomodoro::Phase;

/// Which chime to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chime {
    /// Focus is over: a bright rising arpeggio.
    BreakTime,
    /// The break is over: two calm falling notes.
    FocusTime,
}

impl Chime {
    /// The chime for the end of `finished`.
    pub fn after(finished: Phase) -> Self {
        match finished {
            Phase::Work => Self::BreakTime,
            Phase::ShortBreak | Phase::LongBreak => Self::FocusTime,
        }
    }

    /// The notes: (start in beats, frequency in Hz, loudness). A theme sets the beat's length
    /// and may move the notes up or down by octaves.
    fn notes(self) -> &'static [(f32, f32, f32)] {
        match self {
            // A5, C♯6, E6.
            Self::BreakTime => &[(0.0, 880.0, 0.8), (1.0, 1108.73, 0.75), (2.0, 1318.51, 1.0)],
            // E6, A5.
            Self::FocusTime => &[(0.0, 1318.51, 0.7), (1.7, 880.0, 1.0)],
        }
    }
}

/// The instrument the chimes are played on, picked in the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum SoundTheme {
    /// A small bright bell.
    #[default]
    Bell,
    /// A low singing bowl that hums for a while.
    Bowl,
    /// Soft wooden bars.
    Marimba,
    /// A high, pure glass tone.
    Glass,
    /// Short square-wave blips, like an old console.
    Retro,
}

/// How a theme sounds.
struct Voice {
    /// (frequency ratio, loudness, decay time in seconds).
    partials: &'static [(f32, f32, f32)],
    /// Time to reach full loudness, in seconds.
    attack: f32,
    /// Loudness of a second, slightly detuned copy of each partial, which makes it shimmer.
    shimmer: f32,
    /// How far that copy is detuned (a frequency ratio).
    detune: f32,
    /// Frequency multiplier of the notes (0.5 is an octave down).
    pitch: f32,
    /// The length of a beat, in seconds.
    beat: f32,
}

impl SoundTheme {
    pub const ALL: [Self; 5] = [
        Self::Bell,
        Self::Bowl,
        Self::Marimba,
        Self::Glass,
        Self::Retro,
    ];

    fn voice(self) -> Voice {
        match self {
            Self::Bell => Voice {
                partials: &[
                    (1.0, 1.0, 0.9),
                    (2.0, 0.35, 0.5),
                    (2.76, 0.18, 0.3),
                    (5.4, 0.06, 0.12),
                ],
                attack: 0.004,
                shimmer: 0.5,
                detune: 1.002,
                pitch: 1.0,
                beat: 0.14,
            },
            // The inharmonic partials of a bowl, with a slow beat between the two copies.
            Self::Bowl => Voice {
                partials: &[(1.0, 1.0, 1.8), (2.71, 0.45, 1.2), (5.15, 0.15, 0.6)],
                attack: 0.03,
                shimmer: 0.9,
                detune: 1.004,
                pitch: 0.25,
                beat: 0.32,
            },
            // Tuned bars: a strong fundamental and a quick fourth harmonic.
            Self::Marimba => Voice {
                partials: &[(1.0, 1.0, 0.45), (4.0, 0.3, 0.07), (9.9, 0.06, 0.025)],
                attack: 0.002,
                shimmer: 0.0,
                detune: 1.0,
                pitch: 0.5,
                beat: 0.13,
            },
            Self::Glass => Voice {
                partials: &[(1.0, 1.0, 1.6), (2.0, 0.12, 0.6), (3.0, 0.05, 0.3)],
                attack: 0.01,
                shimmer: 0.35,
                detune: 1.0015,
                pitch: 2.0,
                beat: 0.16,
            },
            // A square wave is the odd harmonics at 1/n loudness; short, so they blip.
            Self::Retro => Voice {
                partials: &[
                    (1.0, 1.0, 0.16),
                    (3.0, 1.0 / 3.0, 0.16),
                    (5.0, 1.0 / 5.0, 0.16),
                    (7.0, 1.0 / 7.0, 0.16),
                ],
                attack: 0.002,
                shimmer: 0.0,
                detune: 1.0,
                pitch: 0.5,
                beat: 0.1,
            },
        }
    }
}

/// The loudest sample at full volume: well under 1, as a chime shouldn't startle.
const PEAK: f32 = 0.5;

/// The chime as mono samples at `rate` Hz, at `volume` (from 0 to 1).
pub fn samples(theme: SoundTheme, chime: Chime, rate: u32, volume: f32) -> Vec<f32> {
    let voice = theme.voice();
    let rate = rate as f32;
    let notes = chime.notes();
    // Until the slowest partial is down to under 0.5%.
    let ring = voice.partials.iter().map(|p| p.2).fold(0.0, f32::max) * 5.5;
    let last = notes.iter().map(|n| n.0).fold(0.0, f32::max) * voice.beat;
    let mut out = vec![0.0_f32; ((last + ring) * rate) as usize];
    for &(beat, freq, loudness) in notes {
        let first = ((beat * voice.beat * rate) as usize).min(out.len());
        let freq = freq * voice.pitch;
        for (i, sample) in out[first..].iter_mut().enumerate() {
            let t = i as f32 / rate;
            let attack = (t / voice.attack).min(1.0);
            let tone: f32 = voice
                .partials
                .iter()
                .map(|&(ratio, gain, decay)| {
                    let f = freq * ratio;
                    let wave =
                        (TAU * f * t).sin() + voice.shimmer * (TAU * f * voice.detune * t).sin();
                    gain * wave * (-t / decay).exp()
                })
                .sum();
            *sample += loudness * attack * tone;
        }
    }
    let peak = out.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        let gain = PEAK * volume.clamp(0.0, 1.0) / peak;
        for s in &mut out {
            *s *= gain;
        }
    }
    out
}

/// Play `chime` on `theme` at `volume` (from 0 to 1), without waiting for it to finish.
pub fn play(theme: SoundTheme, chime: Chime, volume: f32) {
    if volume <= 0.0 {
        return;
    }
    if let Err(err) = backend::play(theme, chime, volume) {
        log::warn!("Can't play the chime: {err}");
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
    use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};

    use super::{Chime, SoundTheme};

    /// Plays on a thread of its own, which keeps the output open only while the chime rings.
    pub fn play(theme: SoundTheme, chime: Chime, volume: f32) -> Result<(), String> {
        std::thread::Builder::new()
            .name("chime".to_owned())
            .spawn(move || {
                if let Err(err) = play_blocking(theme, chime, volume) {
                    log::warn!("Can't play the chime: {err}");
                }
            })
            .map(drop)
            .map_err(|e| e.to_string())
    }

    fn play_blocking(theme: SoundTheme, chime: Chime, volume: f32) -> Result<(), String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("no output device")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let format = config.sample_format();
        let config: StreamConfig = config.into();
        let samples = super::samples(theme, chime, config.sample_rate, volume);
        match format {
            SampleFormat::F32 => run::<f32>(&device, config, samples),
            SampleFormat::F64 => run::<f64>(&device, config, samples),
            SampleFormat::I16 => run::<i16>(&device, config, samples),
            SampleFormat::I32 => run::<i32>(&device, config, samples),
            SampleFormat::U16 => run::<u16>(&device, config, samples),
            SampleFormat::U8 => run::<u8>(&device, config, samples),
            other => Err(format!("unsupported sample format {other}")),
        }
    }

    fn run<T>(device: &cpal::Device, config: StreamConfig, samples: Vec<f32>) -> Result<(), String>
    where
        T: SizedSample + FromSample<f32>,
    {
        let channels = usize::from(config.channels).max(1);
        let seconds = samples.len() as f32 / config.sample_rate as f32;
        let mut next = samples.into_iter();
        let stream = device
            .build_output_stream(
                config,
                move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                    for frame in data.chunks_mut(channels) {
                        let value = T::from_sample(next.next().unwrap_or(0.0));
                        frame.fill(value);
                    }
                },
                |err| log::warn!("Chime output: {err}"),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        // Let it ring out (with a little room for the output's buffer), then close the output.
        std::thread::sleep(std::time::Duration::from_secs_f32(seconds + 0.3));
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
mod backend {
    use std::cell::RefCell;

    use wasm_bindgen::JsValue;
    use web_sys::{AudioContext, AudioContextState};

    use super::{Chime, SoundTheme};

    thread_local! {
        /// One context for the whole page, created on the first chime.
        static CONTEXT: RefCell<Option<AudioContext>> = const { RefCell::new(None) };
    }

    pub fn play(theme: SoundTheme, chime: Chime, volume: f32) -> Result<(), String> {
        CONTEXT
            .with(|cell| {
                let mut cell = cell.borrow_mut();
                let ctx = match cell.as_ref() {
                    Some(ctx) => ctx.clone(),
                    None => cell.insert(AudioContext::new()?).clone(),
                };
                // Browsers start it suspended until the page has been interacted with.
                if ctx.state() == AudioContextState::Suspended {
                    drop(ctx.resume()?);
                }
                let rate = ctx.sample_rate();
                let samples = super::samples(theme, chime, rate as u32, volume);
                let buffer = ctx.create_buffer(1, samples.len() as u32, rate)?;
                buffer.copy_to_channel(&samples, 0)?;
                let source = ctx.create_buffer_source()?;
                source.set_buffer(Some(&buffer));
                source.connect_with_audio_node(&ctx.destination())?;
                source.start()?;
                Ok::<_, JsValue>(())
            })
            .map_err(|e| format!("{e:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chimes_ring_out_without_clipping() {
        for theme in SoundTheme::ALL {
            for chime in [Chime::BreakTime, Chime::FocusTime] {
                let s = samples(theme, chime, 48_000, 1.0);
                let peak = s.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
                assert!(
                    (peak - PEAK).abs() < 1e-4,
                    "{theme:?} {chime:?} peaks at {peak}"
                );
                let tail = s[s.len() - 480..]
                    .iter()
                    .fold(0.0_f32, |m, v| m.max(v.abs()));
                assert!(
                    tail < 0.01,
                    "{theme:?} {chime:?} has faded out by the end: {tail}"
                );
                assert!(s[0].abs() < 1e-3, "{theme:?} {chime:?} starts softly");
                let seconds = s.len() as f32 / 48_000.0;
                assert!(seconds < 15.0, "{theme:?} {chime:?} lasts {seconds} s");
            }
        }
    }

    #[test]
    fn themes_sound_different() {
        let all: Vec<Vec<f32>> = SoundTheme::ALL
            .iter()
            .map(|&theme| samples(theme, Chime::BreakTime, 8_000, 1.0))
            .collect();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b, "two themes make the same sound");
            }
        }
    }

    #[test]
    fn volume_scales_and_silence_is_silent() {
        let half = samples(SoundTheme::Bell, Chime::FocusTime, 8_000, 0.5);
        let peak = half.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
        assert!((peak - PEAK / 2.0).abs() < 1e-4, "half volume, got {peak}");
        assert!(
            samples(SoundTheme::Bell, Chime::FocusTime, 8_000, 0.0)
                .iter()
                .all(|&v| v == 0.0),
            "no sound at zero volume"
        );
    }

    #[test]
    fn each_phase_has_its_chime() {
        assert_eq!(Chime::after(Phase::Work), Chime::BreakTime);
        assert_eq!(Chime::after(Phase::ShortBreak), Chime::FocusTime);
        assert_eq!(Chime::after(Phase::LongBreak), Chime::FocusTime);
    }
}
