//! Driver input: keyboard and gamepad mapped onto one set of analog controls.
//!
//! Keyboard keys are digital, so they are ramped toward their target to act like
//! analog pedals and a steering wheel. Steering returns to center faster than it
//! steers out, which feels responsive without being twitchy. Gamepad axes get a
//! dead zone and a response curve for fine control near center.

use bevy::prelude::*;

/// Continuous driving controls, all smoothed. Read by the vehicle in the fixed step.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct DriverInput {
    /// 0..1
    pub throttle: f32,
    /// 0..1
    pub brake: f32,
    /// -1 (left) .. 1 (right)
    pub steer: f32,
    pub handbrake: bool,
    pub horn: bool,
    /// true if the gamepad was the last device to give driving input.
    pub using_gamepad: bool,
}

/// One-shot button presses for this frame.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct ActionPresses {
    pub doors: bool,
    pub indicator_left: bool,
    pub indicator_right: bool,
    pub camera_cycle: bool,
    pub reset: bool,
}

/// System set that writes `DriverInput` / `ActionPresses`. Readers run after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InputSet;

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DriverInput>()
            .init_resource::<ActionPresses>()
            .init_resource::<KeyboardAxes>()
            .add_systems(Update, read_input.in_set(InputSet));
    }
}

// ---- tuning -------------------------------------------------------------

// Keyboard steering speed (input units per second), blended by road speed:
// quick at parking speeds for tight turns, gentle at speed for smooth lane changes.
const STEER_OUT_RATE_SLOW: f32 = 2.6;
const STEER_OUT_RATE_FAST: f32 = 0.9;
const STEER_RETURN_RATE_SLOW: f32 = 5.0;
const STEER_RETURN_RATE_FAST: f32 = 3.0;
const STEER_RATE_BLEND_SPEED: f32 = 20.0; // m/s
const PEDAL_PRESS_RATE: f32 = 3.5;
const PEDAL_RELEASE_RATE: f32 = 7.0;
const STICK_DEADZONE: f32 = 0.10;
const TRIGGER_DEADZONE: f32 = 0.04;
const STICK_CURVE: f32 = 1.5;

/// Raw smoothed keyboard axes (kept separately so the gamepad can override them).
#[derive(Resource, Default)]
struct KeyboardAxes {
    throttle: f32,
    brake: f32,
    steer: f32,
}

// ---- pure helpers (unit tested) ---------------------------------------

/// Removes the dead zone and rescales the remaining range back to 0..1.
pub fn deadzone(x: f32, dz: f32) -> f32 {
    let a = x.abs();
    if a <= dz {
        0.0
    } else {
        x.signum() * ((a - dz) / (1.0 - dz)).min(1.0)
    }
}

/// Exponential response curve: finer control near center, full range at the edges.
pub fn response_curve(x: f32, exponent: f32) -> f32 {
    x.signum() * x.abs().powf(exponent)
}

/// Moves `current` toward `target`. Uses `rate_out` when moving away from zero
/// and `rate_return` when moving back toward zero (or crossing it).
pub fn approach(current: f32, target: f32, rate_out: f32, rate_return: f32, dt: f32) -> f32 {
    let returning = target.abs() < current.abs() || target.signum() != current.signum();
    let rate = if returning { rate_return } else { rate_out };
    let max_step = rate * dt;
    current + (target - current).clamp(-max_step, max_step)
}

// ---- system -----------------------------------------------------------

fn read_input(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    mut kb: ResMut<KeyboardAxes>,
    mut out: ResMut<DriverInput>,
    mut presses: ResMut<ActionPresses>,
    buses: Query<&crate::vehicle::BusState>,
) {
    let dt = time.delta_secs();
    let speed = buses.iter().next().map_or(0.0, |b| b.speed.abs());
    let k = (speed / STEER_RATE_BLEND_SPEED).clamp(0.0, 1.0);
    let steer_out = STEER_OUT_RATE_SLOW + (STEER_OUT_RATE_FAST - STEER_OUT_RATE_SLOW) * k;
    let steer_return = STEER_RETURN_RATE_SLOW + (STEER_RETURN_RATE_FAST - STEER_RETURN_RATE_SLOW) * k;
    let any = |codes: &[KeyCode]| codes.iter().any(|k| keys.pressed(*k));
    let any_just = |codes: &[KeyCode]| codes.iter().any(|k| keys.just_pressed(*k));

    // Keyboard, ramped.
    let kb_throttle = if any(&[KeyCode::KeyW, KeyCode::ArrowUp]) { 1.0 } else { 0.0 };
    let kb_brake = if any(&[KeyCode::KeyS, KeyCode::ArrowDown]) { 1.0 } else { 0.0 };
    let mut kb_steer = 0.0;
    if any(&[KeyCode::KeyA, KeyCode::ArrowLeft]) {
        kb_steer -= 1.0;
    }
    if any(&[KeyCode::KeyD, KeyCode::ArrowRight]) {
        kb_steer += 1.0;
    }
    kb.throttle = approach(kb.throttle, kb_throttle, PEDAL_PRESS_RATE, PEDAL_RELEASE_RATE, dt);
    kb.brake = approach(kb.brake, kb_brake, PEDAL_PRESS_RATE, PEDAL_RELEASE_RATE, dt);
    kb.steer = approach(kb.steer, kb_steer, steer_out, steer_return, dt);

    // Gamepad, analog (first connected pad with input wins).
    let mut pad_throttle = 0.0f32;
    let mut pad_brake = 0.0f32;
    let mut pad_steer = 0.0f32;
    let mut pad_handbrake = false;
    let mut pad_horn = false;
    let mut pad_presses = ActionPresses::default();
    for pad in &pads {
        let t = deadzone(pad.get(GamepadButton::RightTrigger2).unwrap_or(0.0), TRIGGER_DEADZONE);
        let b = deadzone(pad.get(GamepadButton::LeftTrigger2).unwrap_or(0.0), TRIGGER_DEADZONE);
        let s = response_curve(deadzone(pad.left_stick().x, STICK_DEADZONE), STICK_CURVE);
        pad_throttle = pad_throttle.max(t);
        pad_brake = pad_brake.max(b);
        if s.abs() > pad_steer.abs() {
            pad_steer = s;
        }
        pad_handbrake |= pad.pressed(GamepadButton::West);
        pad_horn |= pad.pressed(GamepadButton::East);
        pad_presses.doors |= pad.just_pressed(GamepadButton::South);
        pad_presses.camera_cycle |= pad.just_pressed(GamepadButton::North)
            || pad.just_pressed(GamepadButton::DPadUp);
        pad_presses.indicator_left |= pad.just_pressed(GamepadButton::LeftTrigger);
        pad_presses.indicator_right |= pad.just_pressed(GamepadButton::RightTrigger);
        pad_presses.reset |= pad.just_pressed(GamepadButton::DPadDown);
    }

    let pad_active = pad_throttle > 0.0 || pad_brake > 0.0 || pad_steer != 0.0;
    let kb_active = kb_throttle > 0.0 || kb_brake > 0.0 || kb_steer != 0.0;
    if pad_active {
        out.using_gamepad = true;
    } else if kb_active {
        out.using_gamepad = false;
    }

    out.throttle = kb.throttle.max(pad_throttle);
    out.brake = kb.brake.max(pad_brake);
    out.steer = if pad_steer != 0.0 { pad_steer } else { kb.steer };
    out.handbrake = keys.pressed(KeyCode::ShiftLeft) || pad_handbrake;
    out.horn = keys.pressed(KeyCode::KeyH) || pad_horn;

    *presses = ActionPresses {
        doors: any_just(&[KeyCode::KeyF, KeyCode::Space]) || pad_presses.doors,
        indicator_left: keys.just_pressed(KeyCode::KeyQ) || pad_presses.indicator_left,
        indicator_right: keys.just_pressed(KeyCode::KeyE) || pad_presses.indicator_right,
        camera_cycle: keys.just_pressed(KeyCode::KeyC) || pad_presses.camera_cycle,
        reset: keys.just_pressed(KeyCode::KeyR) || pad_presses.reset,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_removes_center_and_rescales() {
        assert_eq!(deadzone(0.05, 0.1), 0.0);
        assert_eq!(deadzone(-0.1, 0.1), 0.0);
        assert!((deadzone(1.0, 0.1) - 1.0).abs() < 1e-6);
        assert!((deadzone(-0.55, 0.1) + 0.5).abs() < 1e-6);
    }

    #[test]
    fn response_curve_keeps_sign_and_ends() {
        assert!((response_curve(1.0, 1.5) - 1.0).abs() < 1e-6);
        assert!((response_curve(-1.0, 1.5) + 1.0).abs() < 1e-6);
        assert!(response_curve(0.5, 1.5) < 0.5);
        assert!(response_curve(-0.5, 1.5) > -0.5);
    }

    #[test]
    fn approach_ramps_and_returns_faster() {
        let dt = 0.1;
        let out = approach(0.0, 1.0, 2.0, 4.0, dt);
        assert!((out - 0.2).abs() < 1e-6);
        let back = approach(1.0, 0.0, 2.0, 4.0, dt);
        assert!((back - 0.6).abs() < 1e-6);
        // never overshoots
        assert_eq!(approach(0.95, 1.0, 2.0, 4.0, dt), 1.0);
    }
}
