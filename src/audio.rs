//! Procedurally synthesized audio (no asset files needed): diesel engine loop
//! pitched by RPM, horn, pneumatic door hiss, indicator ticks, brake air release.

use crate::input::DriverInput;
use crate::state::GameState;
use crate::vehicle::{Bus, BusEvent, BusState};
use bevy::audio::Volume;
use bevy::prelude::*;
use std::f32::consts::TAU;

const RATE: u32 = 22_050;

pub struct BusAudioPlugin;

impl Plugin for BusAudioPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_audio)
            .add_systems(Update, (engine_and_horn, one_shots, brake_release));
    }
}

#[derive(Resource)]
struct Sounds {
    door: Handle<AudioSource>,
    tick: Handle<AudioSource>,
    air: Handle<AudioSource>,
}

#[derive(Component)]
struct EngineSound;
#[derive(Component)]
struct HornSound;

/// Encodes mono f32 samples (-1..1) into a 16-bit PCM WAV file in memory.
pub fn wav_bytes(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        b.extend_from_slice(&v.to_le_bytes());
    }
    b
}

fn source(samples: &[f32]) -> AudioSource {
    AudioSource { bytes: wav_bytes(samples).into() }
}

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// 1 s seamless loop: a 6-cylinder diesel at idle (firing pulses at 40 Hz).
fn engine_loop() -> Vec<f32> {
    let n = RATE as usize;
    let mut noise = Noise(12345);
    let mut lp = 0.0;
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let f = 40.0; // integer cycles per second => loops cleanly
            let phase = (t * f).fract();
            // sharp combustion pulse each firing + low harmonics
            let pulse = (-phase * 9.0).exp() * 0.9;
            let body = (TAU * f * t).sin() * 0.35 + (TAU * f * 2.0 * t).sin() * 0.2 + (TAU * f * 0.5 * t).sin() * 0.25;
            lp += (noise.next() - lp) * 0.08;
            (pulse + body + lp * 0.5) * 0.45
        })
        .collect()
}

fn horn_loop() -> Vec<f32> {
    let n = RATE as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let a = (TAU * 330.0 * t).sin() + (TAU * 415.0 * t).sin();
            // a bit of squareness for a brassy horn
            (a * 1.6).tanh() * 0.35
        })
        .collect()
}

/// Pneumatic door: air hiss with a soft thunk at the end.
fn door_sound() -> Vec<f32> {
    let n = (RATE as f32 * 1.3) as usize;
    let mut noise = Noise(999);
    let mut hp_prev = 0.0;
    let mut x_prev = 0.0;
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let x = noise.next();
            // simple high-pass for hiss
            let hp = 0.9 * (hp_prev + x - x_prev);
            hp_prev = hp;
            x_prev = x;
            let env = (t * 20.0).min(1.0) * (-(t * 2.2)).exp();
            let thunk = if t > 1.0 { (TAU * 70.0 * t).sin() * (-(t - 1.0) * 25.0).exp() } else { 0.0 };
            hp * env * 0.5 + thunk * 0.6
        })
        .collect()
}

fn tick_sound() -> Vec<f32> {
    let n = (RATE as f32 * 0.03) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            (TAU * 1800.0 * t).sin() * (-t * 250.0).exp() * 0.5
        })
        .collect()
}

/// Brake air release "pssht".
fn air_sound() -> Vec<f32> {
    let n = (RATE as f32 * 0.7) as usize;
    let mut noise = Noise(4242);
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let env = (t * 60.0).min(1.0) * (-(t * 6.0)).exp();
            noise.next() * env * 0.35
        })
        .collect()
}

fn setup_audio(mut commands: Commands, mut sources: ResMut<Assets<AudioSource>>) {
    let engine = sources.add(source(&engine_loop()));
    let horn = sources.add(source(&horn_loop()));
    commands.insert_resource(Sounds {
        door: sources.add(source(&door_sound())),
        tick: sources.add(source(&tick_sound())),
        air: sources.add(source(&air_sound())),
    });
    commands.spawn((
        EngineSound,
        AudioPlayer(engine),
        PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
    ));
    commands.spawn((
        HornSound,
        AudioPlayer(horn),
        PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
    ));
}

fn engine_and_horn(
    state: Res<State<GameState>>,
    input: Res<DriverInput>,
    buses: Query<&BusState, With<Bus>>,
    mut engine: Query<&mut AudioSink, (With<EngineSound>, Without<HornSound>)>,
    mut horn: Query<&mut AudioSink, (With<HornSound>, Without<EngineSound>)>,
) {
    let Ok(st) = buses.single() else { return };
    let playing = *state.get() == GameState::Playing;
    for mut sink in &mut engine {
        // engine loop is recorded at 800 rpm
        sink.set_speed((st.rpm.max(600.0) / 800.0).clamp(0.6, 3.2));
        let vol = if playing { 0.22 + st.throttle * 0.3 } else if *state.get() == GameState::Menu { 0.12 } else { 0.0 };
        sink.set_volume(Volume::Linear(vol));
    }
    for mut sink in &mut horn {
        sink.set_volume(Volume::Linear(if playing && input.horn { 0.5 } else { 0.0 }));
    }
}

fn one_shots(mut commands: Commands, sounds: Option<Res<Sounds>>, mut events: MessageReader<BusEvent>) {
    let Some(sounds) = sounds else { return };
    for ev in events.read() {
        let (handle, vol) = match ev {
            BusEvent::DoorsOpened | BusEvent::DoorsClosed => (sounds.door.clone(), 0.7),
            BusEvent::IndicatorTick => (sounds.tick.clone(), 0.5),
        };
        commands.spawn((AudioPlayer(handle), PlaybackSettings::DESPAWN.with_volume(Volume::Linear(vol))));
    }
}

/// Air hiss when the bus comes to a stop under braking (classic bus sound).
fn brake_release(
    mut commands: Commands,
    sounds: Option<Res<Sounds>>,
    state: Res<State<GameState>>,
    buses: Query<&BusState, With<Bus>>,
    mut was_moving: Local<bool>,
) {
    let (Some(sounds), Ok(st)) = (sounds, buses.single()) else { return };
    if *state.get() != GameState::Playing {
        return;
    }
    let moving = st.speed.abs() > 2.0;
    if moving {
        *was_moving = true;
    } else if *was_moving && st.speed.abs() < 0.3 && st.brake > 0.2 {
        *was_moving = false;
        commands.spawn((AudioPlayer(sounds.air.clone()), PlaybackSettings::DESPAWN.with_volume(Volume::Linear(0.6))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_is_valid() {
        let b = wav_bytes(&[0.0, 0.5, -0.5]);
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(&b[8..12], b"WAVE");
        assert_eq!(b.len(), 44 + 6);
        assert_eq!(u32::from_le_bytes(b[40..44].try_into().unwrap()), 6);
    }
}
