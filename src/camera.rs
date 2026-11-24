//! Cameras: smooth chase cam (with wall avoidance and speed FOV), cockpit cam
//! (head reacts to acceleration and looks into turns), a high chase cam, and a
//! rear-view mirror inset.

use crate::input::{ActionPresses, InputSet};
use crate::vehicle::{Bus, BusState, DRIVER_EYE};
use avian3d::prelude::*;
use bevy::camera::Viewport;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraMode {
    #[default]
    Chase,
    Cockpit,
    High,
}

impl CameraMode {
    fn next(self) -> Self {
        match self {
            Self::Chase => Self::Cockpit,
            Self::Cockpit => Self::High,
            Self::High => Self::Chase,
        }
    }
}

/// Camera shake "trauma" (0..1). Shake strength = trauma², decays over time.
#[derive(Resource, Default)]
pub struct CameraShake {
    trauma: f32,
}

impl CameraShake {
    pub fn add(&mut self, amount: f32) {
        self.trauma = (self.trauma + amount).min(1.0);
    }
}

#[derive(Resource)]
pub struct MirrorEnabled(pub bool);

#[derive(Component)]
pub struct MainCamera;

#[derive(Component)]
struct MirrorCamera;

/// Smoothed camera rig state.
#[derive(Resource)]
struct Rig {
    heading: Vec3,
    fov: f32,
    head_offset: Vec3,
    look_yaw: f32,
    initialized: bool,
}

impl Default for Rig {
    fn default() -> Self {
        Self { heading: Vec3::NEG_Z, fov: 62f32.to_radians(), head_offset: Vec3::ZERO, look_yaw: 0.0, initialized: false }
    }
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraMode>()
            .init_resource::<CameraShake>()
            .init_resource::<Rig>()
            .insert_resource(MirrorEnabled(true))
            .add_systems(Startup, spawn_cameras)
            .add_systems(Update, camera_controls.after(InputSet))
            .add_systems(
                PostUpdate,
                (follow_bus, update_mirror).before(TransformSystems::Propagate),
            );
    }
}

fn spawn_cameras(mut commands: Commands) {
    let fog_color = Color::srgb(0.66, 0.76, 0.86);
    commands.spawn((
        Name::new("Main Camera"),
        MainCamera,
        Camera3d::default(),
        Camera { order: 0, ..default() },
        bevy::ui::IsDefaultUiCamera,
        Projection::Perspective(PerspectiveProjection { fov: 62f32.to_radians(), near: 0.1, far: 1500.0, ..default() }),
        Bloom::NATURAL,
        DistanceFog {
            color: fog_color,
            directional_light_color: Color::srgba(1.0, 0.95, 0.85, 0.4),
            directional_light_exponent: 20.0,
            falloff: FogFalloff::from_visibility_colors(700.0, fog_color, fog_color),
        },
        Transform::from_xyz(30.0, 10.0, 30.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    commands.spawn((
        Name::new("Mirror Camera"),
        MirrorCamera,
        Camera3d::default(),
        Camera {
            order: 1,
            is_active: false,
            clear_color: ClearColorConfig::Custom(Color::srgb(0.62, 0.74, 0.86)),
            ..default()
        },
        Projection::Perspective(PerspectiveProjection { fov: 30f32.to_radians(), near: 0.3, far: 400.0, ..default() }),
        Transform::default(),
    ));
}

fn camera_controls(
    presses: Res<ActionPresses>,
    keys: Res<ButtonInput<KeyCode>>,
    mut mode: ResMut<CameraMode>,
    mut mirror: ResMut<MirrorEnabled>,
) {
    if presses.camera_cycle {
        *mode = mode.next();
    }
    if keys.just_pressed(KeyCode::KeyM) {
        mirror.0 = !mirror.0;
    }
}

fn smooth(k: f32, dt: f32) -> f32 {
    1.0 - (-k * dt).exp()
}

fn follow_bus(
    time: Res<Time>,
    mode: Res<CameraMode>,
    mut rig: ResMut<Rig>,
    mut shake: ResMut<CameraShake>,
    spatial: SpatialQuery,
    buses: Query<(Entity, &Transform, &BusState), With<Bus>>,
    mut cams: Query<(&mut Transform, &mut Projection), (With<MainCamera>, Without<Bus>)>,
) {
    let Ok((bus_e, bus_tf, st)) = buses.single() else { return };
    let Ok((mut cam_tf, mut proj)) = cams.single_mut() else { return };
    let dt = time.delta_secs().min(0.05);
    let speed = st.speed.abs();

    // Heading on the ground plane only: no roll/pitch => no motion sickness.
    let fwd = bus_tf.rotation * Vec3::NEG_Z;
    let flat = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or(rig.heading);
    if !rig.initialized {
        rig.heading = flat;
        rig.initialized = true;
    }
    // Heading lags slightly so you see the bus swing in corners.
    rig.heading = rig.heading.lerp(flat, smooth(4.5, dt)).normalize_or(flat);

    let base_fov;
    let (mut pos, mut look_at);
    match *mode {
        CameraMode::Chase | CameraMode::High => {
            let (dist, height, look_ahead) = if *mode == CameraMode::Chase {
                (15.0 + speed * 0.12, 5.2, 8.0)
            } else {
                (30.0, 15.0, 10.0)
            };
            let pivot = bus_tf.translation + Vec3::Y * 1.5;
            look_at = pivot + rig.heading * look_ahead;
            let desired = pivot - rig.heading * dist + Vec3::Y * height;
            // Keep the camera out of buildings.
            let to_cam = desired - pivot;
            let len = to_cam.length();
            pos = desired;
            if let Ok(dir) = Dir3::new(to_cam) {
                let filter = SpatialQueryFilter::from_excluded_entities([bus_e]);
                if let Some(hit) = spatial.cast_ray(pivot, dir, len, true, &filter) {
                    pos = pivot + dir.as_vec3() * (hit.distance - 0.6).max(2.0);
                }
            }
            base_fov = 62.0 + (speed * 0.55).min(12.0);
            rig.head_offset = Vec3::ZERO;
        }
        CameraMode::Cockpit => {
            // Head is pushed opposite to acceleration (clamped), smoothed.
            let target = (-st.accel_local * 0.018).clamp(Vec3::splat(-0.09), Vec3::splat(0.09));
            rig.head_offset = rig.head_offset.lerp(target, smooth(6.0, dt));
            // Look into the turn a little.
            rig.look_yaw += (-st.steer_angle * 0.45 - rig.look_yaw) * smooth(5.0, dt);
            pos = bus_tf.transform_point(DRIVER_EYE + rig.head_offset);
            let look_dir = bus_tf.rotation
                * Quat::from_rotation_y(rig.look_yaw)
                * Quat::from_rotation_x(-0.07)
                * Vec3::NEG_Z;
            look_at = pos + look_dir * 10.0;
            base_fov = 72.0 + (speed * 0.25).min(6.0);
        }
    }

    // Shake.
    if shake.trauma > 0.0 {
        let s = shake.trauma * shake.trauma;
        let t = time.elapsed_secs() * 40.0;
        let jitter = Vec3::new((t * 1.3).sin(), (t * 1.7).cos(), (t * 0.9).sin()) * 0.35 * s;
        pos += jitter;
        look_at += jitter * 0.5;
        shake.trauma = (shake.trauma - dt * 1.5).max(0.0);
    }

    rig.fov += (base_fov.to_radians() - rig.fov) * smooth(3.0, dt);
    if let Projection::Perspective(p) = &mut *proj {
        p.fov = rig.fov;
    }
    let up = if *mode == CameraMode::Cockpit { bus_tf.rotation * Vec3::Y } else { Vec3::Y };
    *cam_tf = Transform::from_translation(pos).looking_at(look_at, up);
}

fn update_mirror(
    mode: Res<CameraMode>,
    enabled: Res<MirrorEnabled>,
    state: Res<State<crate::state::GameState>>,
    windows: Query<&Window>,
    buses: Query<&Transform, With<Bus>>,
    mut cams: Query<(&mut Camera, &mut Transform), (With<MirrorCamera>, Without<Bus>)>,
) {
    let Ok((mut cam, mut tf)) = cams.single_mut() else { return };
    let active = enabled.0
        && *mode == CameraMode::Cockpit
        && *state.get() != crate::state::GameState::Menu;
    cam.is_active = active;
    if !active {
        return;
    }
    let (Ok(window), Ok(bus_tf)) = (windows.single(), buses.single()) else { return };
    let size = window.physical_size();
    let w = (size.x as f32 * 0.28) as u32;
    let h = (w as f32 * 0.28) as u32;
    if w < 16 || h < 8 {
        cam.is_active = false;
        return;
    }
    cam.viewport = Some(Viewport {
        physical_position: UVec2::new((size.x - w) / 2, (size.y as f32 * 0.025) as u32),
        physical_size: UVec2::new(w, h),
        ..default()
    });
    // Mounted at the rear roof, looking backward.
    let eye = bus_tf.transform_point(Vec3::new(0.0, 1.1, 6.3));
    let back = bus_tf.rotation * Vec3::Z;
    *tf = Transform::from_translation(eye).looking_to(back - Vec3::Y * 0.08, Vec3::Y);
}
