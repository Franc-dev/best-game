//! Raycast-suspension vehicle model for the bus.
//!
//! Each fixed step (120 Hz):
//!  1. Steering moves toward the driver's request, limited by speed and rack rate.
//!  2. Drivetrain: automatic gearbox, engine torque curve, governor, engine braking.
//!  3. Per wheel: suspension ray -> spring/damper force (gives roll and pitch),
//!     tire forces from slip (lateral) and drive/brake (longitudinal), limited by
//!     a friction circle scaled by wheel load.

use super::{BusState, DriveDirection, tuning::BusTuning};
use crate::input::DriverInput;
use avian3d::prelude::*;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

// ---- pure helpers (unit tested) ---------------------------------------

/// Diesel-like torque curve in N·m: strong low-down, flat mid-range, tapering to the limiter.
pub fn engine_torque(rpm: f32) -> f32 {
    const PEAK: f32 = 1250.0;
    if rpm >= 2350.0 {
        0.0
    } else if rpm < 1000.0 {
        let t = ((rpm - 600.0) / 400.0).clamp(0.0, 1.0);
        900.0 + (PEAK - 900.0) * t
    } else if rpm <= 1600.0 {
        PEAK
    } else {
        let t = ((rpm - 1600.0) / 700.0).clamp(0.0, 1.0);
        PEAK + (850.0 - PEAK) * t
    }
}

/// Simplified Pacejka lateral force. Positive slip -> negative (restoring) force.
pub fn lateral_tire_force(slip_angle: f32, load: f32, mu: f32, b: f32, c: f32) -> f32 {
    -load * mu * (c * (b * slip_angle).atan()).sin()
}

/// Returns the gear index the automatic gearbox wants for this rpm.
pub fn auto_shift(gear: usize, rpm: f32, up_rpm: f32, down_rpm: f32, gear_count: usize) -> usize {
    if rpm > up_rpm && gear + 1 < gear_count {
        gear + 1
    } else if rpm < down_rpm && gear > 0 {
        gear - 1
    } else {
        gear
    }
}

/// Ackermann steering: returns (left, right) wheel angles for a center steer angle.
/// Positive = steer right.
pub fn ackermann(steer: f32, wheelbase: f32, half_track: f32) -> (f32, f32) {
    if steer.abs() < 1e-4 {
        return (steer, steer);
    }
    let radius = wheelbase / steer.abs().tan();
    let inner = (wheelbase / (radius - half_track)).atan();
    let outer = (wheelbase / (radius + half_track)).atan();
    if steer > 0.0 {
        // turning right: right wheel is inner
        (outer, inner)
    } else {
        (-inner, -outer)
    }
}

/// Maximum steering lock at a given speed: sharp at low speed, calm on faster roads.
pub fn max_steer_for_speed(speed: f32, t: &BusTuning) -> f32 {
    let k = (speed.abs() / t.steer_falloff_speed).clamp(0.0, 1.0);
    // ease-out so lock drops off gently at first
    let k = 1.0 - (1.0 - k) * (1.0 - k);
    t.max_steer_low_speed + (t.max_steer_high_speed - t.max_steer_low_speed) * k
}

pub fn rpm_from_speed(speed: f32, ratio: f32, t: &BusTuning) -> f32 {
    let wheel_rad_s = speed.abs() / t.wheel_radius;
    wheel_rad_s * ratio * t.final_drive * 60.0 / TAU
}

// ---- system -----------------------------------------------------------

const DIRECTION_SWITCH_SPEED: f32 = 0.6;
const DIRECTION_SWITCH_HOLD: f32 = 0.25;

pub fn drive_bus(
    time: Res<Time>,
    input: Res<DriverInput>,
    tuning: Res<BusTuning>,
    spatial: SpatialQuery,
    mut buses: Query<(Entity, Forces, &mut BusState)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let t = &*tuning;

    for (entity, mut forces, mut state) in &mut buses {
        let pos = forces.position();
        let rot: Quat = forces.rotation();
        let up = rot * Vec3::Y;
        let fwd = rot * Vec3::NEG_Z;
        let vel = forces.linear_velocity();
        let speed = vel.dot(fwd);
        let prev_vel = state.prev_velocity;
        state.prev_velocity = vel;
        // Smoothed local acceleration (for comfort meter and camera).
        let accel_world = (vel - prev_vel) / dt;
        let accel_local = rot.inverse() * accel_world;
        state.accel_local = state.accel_local.lerp(accel_local, (dt * 6.0).min(1.0));
        state.speed = speed;

        // --- pedals / direction ------------------------------------------
        let mut throttle = input.throttle;
        let mut brake = input.brake;
        match state.direction {
            DriveDirection::Forward => {
                if speed.abs() < DIRECTION_SWITCH_SPEED && input.brake > 0.5 && input.throttle < 0.05 {
                    state.direction_hold += dt;
                    if state.direction_hold > DIRECTION_SWITCH_HOLD {
                        state.direction = DriveDirection::Reverse;
                        state.direction_hold = 0.0;
                    }
                } else {
                    state.direction_hold = 0.0;
                }
            }
            DriveDirection::Reverse => {
                // In reverse the pedals swap: "brake" key drives backward.
                throttle = input.brake;
                brake = input.throttle;
                if speed.abs() < DIRECTION_SWITCH_SPEED && input.throttle > 0.5 && input.brake < 0.05 {
                    state.direction_hold += dt;
                    if state.direction_hold > DIRECTION_SWITCH_HOLD {
                        state.direction = DriveDirection::Forward;
                        state.direction_hold = 0.0;
                    }
                } else {
                    state.direction_hold = 0.0;
                }
            }
        }
        // Door brake: like a real city bus, open doors hold the bus in place.
        state.door_brake = state.doors_open;
        if state.door_brake {
            throttle = 0.0;
            brake = brake.max(0.7);
        }
        state.throttle = throttle;
        state.brake = brake;

        // --- steering ----------------------------------------------------
        let max_steer = max_steer_for_speed(speed, t);
        let target = input.steer * max_steer;
        let step = t.steer_rate * dt;
        state.steer_angle += (target - state.steer_angle).clamp(-step, step);
        let (steer_l, steer_r) = ackermann(state.steer_angle, t.wheelbase(), t.half_track);

        // --- drivetrain --------------------------------------------------
        let dir_sign = match state.direction {
            DriveDirection::Forward => 1.0,
            DriveDirection::Reverse => -1.0,
        };
        let ratio = match state.direction {
            DriveDirection::Forward => t.gear_ratios[state.gear],
            DriveDirection::Reverse => t.reverse_ratio,
        };
        let wheel_rpm = rpm_from_speed(speed, ratio, t);
        // Torque converter: let the engine rev up at low road speed.
        let converter_rpm = t.idle_rpm + throttle * 900.0;
        let target_rpm = wheel_rpm.max(converter_rpm.min(t.idle_rpm + 900.0)).clamp(t.idle_rpm, t.max_rpm);
        state.rpm += (target_rpm - state.rpm) * (dt * 8.0).min(1.0);

        if state.shift_timer > 0.0 {
            state.shift_timer -= dt;
        } else if state.direction == DriveDirection::Forward {
            let new_gear = if speed.abs() < 1.0 {
                0
            } else {
                auto_shift(state.gear, wheel_rpm, t.upshift_rpm, t.downshift_rpm, t.gear_ratios.len())
            };
            if new_gear != state.gear {
                // Only spend shift time when actually under way.
                state.shift_timer = if speed.abs() < 1.0 { 0.0 } else { t.shift_time };
                state.gear = new_gear;
            }
        } else {
            state.gear = 0;
        }

        let mut drive_force = if state.shift_timer > 0.0 {
            0.0
        } else {
            engine_torque(state.rpm) * throttle * ratio * t.final_drive * t.drivetrain_efficiency
                / t.wheel_radius
        };
        // Speed governor (smooth cut over 1.5 m/s).
        let limit = match state.direction {
            DriveDirection::Forward => t.governor_speed,
            DriveDirection::Reverse => t.reverse_max_speed,
        };
        let over = speed.abs() - limit;
        if over > 0.0 {
            drive_force *= (1.0 - over / 1.5).clamp(0.0, 1.0);
        }
        // Engine braking when off throttle.
        let engine_brake = if throttle < 0.05 && speed.abs() > 1.0 {
            -speed.signum() * t.engine_brake_force
        } else {
            0.0
        };

        // --- wheels ------------------------------------------------------
        let filter = SpatialQueryFilter::from_excluded_entities([entity]);
        let com_world = pos + rot * t.center_of_mass;
        let Ok(down) = Dir3::new(-up) else { continue };
        let ray_len = t.suspension_rest + t.wheel_radius;
        let mut grounded = 0;

        for (i, hp_local) in t.hardpoints().iter().enumerate() {
            let hp = pos + rot * *hp_local;
            let is_front = i < 2;
            let steer = match i {
                0 => steer_l,
                1 => steer_r,
                _ => 0.0,
            };
            state.wheel_steer[i] = steer;

            let Some(hit) = spatial.cast_ray(hp, down, ray_len, true, &filter) else {
                state.compression[i] = 0.0;
                state.contact[i] = false;
                state.wheel_spin[i] += state.wheel_spin_rate[i] * dt;
                continue;
            };
            grounded += 1;
            state.contact[i] = true;
            let dist = hit.distance;
            let compression = (ray_len - dist).max(0.0);
            let comp_vel = (compression - state.compression[i]) / dt;
            state.compression[i] = compression;
            let damper = if comp_vel > 0.0 { t.damper_bump } else { t.damper_rebound };
            let load = (t.spring * compression + damper * comp_vel).max(0.0);
            let contact = hp + down.as_vec3() * dist;
            let normal = hit.normal;
            forces.apply_force_at_point(up * load, contact);

            // Tire frame projected on the ground plane.
            let wheel_fwd = rot * (Quat::from_rotation_y(-steer) * Vec3::NEG_Z);
            let fwd_g = (wheel_fwd - normal * wheel_fwd.dot(normal)).normalize_or_zero();
            let right_g = fwd_g.cross(normal);
            let v = forces.velocity_at_point(contact);
            let v_long = v.dot(fwd_g);
            let v_lat = v.dot(right_g);

            // Lateral (cornering) force.
            let slip = v_lat.atan2(v_long.abs().max(t.slip_ref_speed));
            let mut f_lat = lateral_tire_force(slip, load, t.tire_mu, t.tire_b, t.tire_c);

            // Longitudinal: drive on rear axle, brakes on all wheels.
            let mut f_long = 0.0;
            if !is_front {
                f_long += 0.5 * (drive_force * dir_sign + engine_brake);
            }
            let mut brake_force = brake * t.brake_force_per_wheel;
            let handbrake = input.handbrake && !is_front;
            if handbrake {
                brake_force += t.handbrake_force_per_wheel;
                f_lat *= 0.55; // locked rear tires lose side grip
            }
            f_long -= (v_long * 3.0).clamp(-1.0, 1.0) * brake_force;
            f_long -= (v_long * 2.0).clamp(-1.0, 1.0) * t.rolling_resistance * load;

            // Friction circle.
            let max_f = t.tire_mu * load;
            let mag = (f_long * f_long + f_lat * f_lat).sqrt();
            if mag > max_f && mag > 0.0 {
                let s = max_f / mag;
                f_long *= s;
                f_lat *= s;
            }

            // Raise the application point toward the CoM to tame body roll.
            let lift = (com_world - contact).dot(up) * t.roll_influence;
            let apply_at = contact + up * lift;
            forces.apply_force_at_point(fwd_g * f_long + right_g * f_lat, apply_at);

            // Visual wheel spin.
            let locked = handbrake || (brake > 0.95 && v_long.abs() < 0.3);
            state.wheel_spin_rate[i] = if locked { 0.0 } else { v_long / t.wheel_radius };
            state.wheel_spin[i] = (state.wheel_spin[i] + state.wheel_spin_rate[i] * dt) % (PI * 2.0);
        }
        state.grounded_wheels = grounded;

        // Aerodynamic drag.
        let drag = -vel * vel.length() * t.drag_coefficient;
        forces.apply_force(drag);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn torque_curve_shape() {
        assert!(engine_torque(650.0) > 800.0);
        assert_eq!(engine_torque(1300.0), 1250.0);
        assert!(engine_torque(2200.0) < 1250.0);
        assert_eq!(engine_torque(2400.0), 0.0);
    }

    #[test]
    fn lateral_force_opposes_slip_and_saturates() {
        let f_small = lateral_tire_force(0.02, 10_000.0, 1.0, 6.0, 1.6);
        let f_neg = lateral_tire_force(-0.02, 10_000.0, 1.0, 6.0, 1.6);
        assert!(f_small < 0.0 && f_neg > 0.0);
        assert!((f_small + f_neg).abs() < 1e-3);
        // never exceeds mu * load
        for i in 0..100 {
            let a = i as f32 * 0.02;
            assert!(lateral_tire_force(a, 10_000.0, 1.0, 6.0, 1.6).abs() <= 10_000.0 + 1e-3);
        }
        // scales with load
        let f_heavy = lateral_tire_force(0.02, 20_000.0, 1.0, 6.0, 1.6);
        assert!((f_heavy - 2.0 * f_small).abs() < 1e-2);
    }

    #[test]
    fn gearbox_shifts_with_rpm() {
        assert_eq!(auto_shift(0, 1900.0, 1850.0, 950.0, 6), 1);
        assert_eq!(auto_shift(5, 2200.0, 1850.0, 950.0, 6), 5);
        assert_eq!(auto_shift(3, 900.0, 1850.0, 950.0, 6), 2);
        assert_eq!(auto_shift(0, 500.0, 1850.0, 950.0, 6), 0);
        assert_eq!(auto_shift(2, 1400.0, 1850.0, 950.0, 6), 2);
    }

    #[test]
    fn upshift_lands_above_downshift_threshold() {
        // No gear hunting: after an upshift, rpm must stay above the downshift point.
        let t = BusTuning::default();
        for w in t.gear_ratios.windows(2) {
            let after = t.upshift_rpm * w[1] / w[0];
            assert!(after > t.downshift_rpm, "{after}");
        }
    }

    #[test]
    fn ackermann_inner_wheel_turns_more() {
        let (l, r) = ackermann(0.4, 6.0, 1.05);
        assert!(r > l && l > 0.0, "right turn: right wheel is inner");
        let (l, r) = ackermann(-0.4, 6.0, 1.05);
        assert!(l < r && r < 0.0, "left turn: left wheel is inner");
        assert_eq!(ackermann(0.0, 6.0, 1.05), (0.0, 0.0));
    }

    #[test]
    fn steering_lock_drops_with_speed() {
        let t = BusTuning::default();
        assert!((max_steer_for_speed(0.0, &t) - t.max_steer_low_speed).abs() < 1e-6);
        assert!(max_steer_for_speed(10.0, &t) < t.max_steer_low_speed);
        assert!((max_steer_for_speed(40.0, &t) - t.max_steer_high_speed).abs() < 1e-6);
    }
}
