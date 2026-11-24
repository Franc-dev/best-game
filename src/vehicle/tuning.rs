//! All constants that shape how the bus drives, in one place.

use bevy::prelude::*;

#[derive(Resource, Debug, Clone)]
pub struct BusTuning {
    // Body
    pub mass: f32,
    pub body_size: Vec3,
    /// Center of mass relative to the body origin. Low = stable, still leans.
    pub center_of_mass: Vec3,

    // Wheels / suspension (local positions are the suspension hardpoints)
    pub front_axle_z: f32,
    pub rear_axle_z: f32,
    pub half_track: f32,
    pub hardpoint_y: f32,
    pub wheel_radius: f32,
    pub suspension_rest: f32,
    pub spring: f32,
    pub damper_bump: f32,
    pub damper_rebound: f32,
    /// 0 = tire forces act at the contact patch (max roll), 1 = at center of mass (no roll).
    pub roll_influence: f32,

    // Tires (simplified Pacejka)
    pub tire_mu: f32,
    pub tire_b: f32,
    pub tire_c: f32,
    /// Below this speed slip angle uses this as the reference speed (prevents low-speed jitter).
    pub slip_ref_speed: f32,
    pub rolling_resistance: f32,
    pub drag_coefficient: f32,

    // Steering
    pub max_steer_low_speed: f32,
    pub max_steer_high_speed: f32,
    /// Speed (m/s) at which steering lock reaches the high-speed value.
    pub steer_falloff_speed: f32,
    /// Max steering rack speed in rad/s at the wheels.
    pub steer_rate: f32,

    // Drivetrain
    pub gear_ratios: Vec<f32>,
    pub reverse_ratio: f32,
    pub final_drive: f32,
    pub drivetrain_efficiency: f32,
    pub idle_rpm: f32,
    pub max_rpm: f32,
    pub upshift_rpm: f32,
    pub downshift_rpm: f32,
    pub shift_time: f32,
    pub engine_brake_force: f32,
    pub governor_speed: f32,
    pub reverse_max_speed: f32,

    // Brakes
    pub brake_force_per_wheel: f32,
    pub handbrake_force_per_wheel: f32,
}

impl Default for BusTuning {
    fn default() -> Self {
        Self {
            mass: 12_000.0,
            body_size: Vec3::new(2.55, 2.6, 12.0),
            center_of_mass: Vec3::new(0.0, -0.75, 0.3),

            front_axle_z: -3.6,
            rear_axle_z: 2.4,
            half_track: 1.05,
            hardpoint_y: -0.75,
            wheel_radius: 0.5,
            suspension_rest: 0.45,
            spring: 200_000.0,
            damper_bump: 16_000.0,
            damper_rebound: 22_000.0,
            roll_influence: 0.35,

            tire_mu: 0.95,
            tire_b: 6.0,
            tire_c: 1.6,
            slip_ref_speed: 3.0,
            rolling_resistance: 0.012,
            drag_coefficient: 3.6,

            max_steer_low_speed: 0.62,
            max_steer_high_speed: 0.16,
            steer_falloff_speed: 18.0,
            steer_rate: 1.4,

            gear_ratios: vec![3.4, 2.1, 1.45, 1.0, 0.78, 0.64],
            reverse_ratio: 3.6,
            final_drive: 3.5,
            drivetrain_efficiency: 0.9,
            idle_rpm: 650.0,
            max_rpm: 2300.0,
            upshift_rpm: 1850.0,
            downshift_rpm: 950.0,
            shift_time: 0.35,
            engine_brake_force: 2_500.0,
            governor_speed: 80.0 / 3.6,
            reverse_max_speed: 12.0 / 3.6,

            brake_force_per_wheel: 16_000.0,
            handbrake_force_per_wheel: 22_000.0,
        }
    }
}

impl BusTuning {
    pub fn wheelbase(&self) -> f32 {
        self.rear_axle_z - self.front_axle_z
    }

    /// Local suspension hardpoints: FL, FR, RL, RR.
    pub fn hardpoints(&self) -> [Vec3; 4] {
        let (y, t) = (self.hardpoint_y, self.half_track);
        [
            Vec3::new(-t, y, self.front_axle_z),
            Vec3::new(t, y, self.front_axle_z),
            Vec3::new(-t, y, self.rear_axle_z),
            Vec3::new(t, y, self.rear_axle_z),
        ]
    }
}
