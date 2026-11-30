//! The bus: spawning, state, actions (doors, indicators, reset) and visuals.
//! Upgraded with a fully-detailed multi-part 3D model: chrome accents, wheel arches,
//! grille slats, individual windows, fog lights, rooftop detail and richer interior.

pub mod physics;
pub mod tuning;

use crate::input::{ActionPresses, InputSet};
use crate::route::Route;
use crate::state::GameState;
use avian3d::prelude::*;
use bevy::prelude::*;
use tuning::BusTuning;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DriveDirection {
    #[default]
    Forward,
    Reverse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Indicator {
    #[default]
    Off,
    Left,
    Right,
}

/// Simulation state of the bus, updated by the physics step and read by HUD/audio/camera.
#[derive(Component, Debug, Default)]
pub struct BusState {
    pub direction: DriveDirection,
    pub direction_hold: f32,
    pub gear: usize,
    pub rpm: f32,
    pub shift_timer: f32,
    /// Center steering angle in radians (positive = right).
    pub steer_angle: f32,
    /// Signed forward speed, m/s.
    pub speed: f32,
    pub throttle: f32,
    pub brake: f32,
    pub accel_local: Vec3,
    pub prev_velocity: Vec3,
    pub compression: [f32; 4],
    pub contact: [bool; 4],
    pub wheel_steer: [f32; 4],
    pub wheel_spin: [f32; 4],
    pub wheel_spin_rate: [f32; 4],
    pub grounded_wheels: u32,
    pub doors_open: bool,
    pub door_brake: bool,
    /// 0 = closed, 1 = fully open (animated).
    pub door_anim: f32,
    pub indicator: Indicator,
    /// Blink phase timer (s) while an indicator is on.
    pub indicator_timer: f32,
    /// Largest steering angle seen since the indicator was switched on (for auto-cancel).
    pub indicator_peak_steer: f32,
}

#[derive(Component)]
pub struct Bus;

#[derive(Component)]
struct WheelVisual(usize);

#[derive(Component)]
struct DoorPanel {
    closed: Vec3,
    open_offset: Vec3,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum BusLight {
    Brake,
    Reverse,
    IndicatorLeft,
    IndicatorRight,
}

#[derive(Resource)]
struct BusLightMaterials {
    brake_on: Handle<StandardMaterial>,
    brake_off: Handle<StandardMaterial>,
    reverse_on: Handle<StandardMaterial>,
    reverse_off: Handle<StandardMaterial>,
    amber_on: Handle<StandardMaterial>,
    amber_off: Handle<StandardMaterial>,
}

/// Message for other systems (audio) that a one-shot bus event happened.
#[derive(Message, Debug, Clone, Copy)]
pub enum BusEvent {
    DoorsOpened,
    DoorsClosed,
    IndicatorTick,
}

/// Set containing the system that applies one-shot bus actions (doors, indicators, reset).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct BusActionSet;

pub struct BusPlugin;

impl Plugin for BusPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BusTuning>()
            .add_message::<BusEvent>()
            .add_systems(Startup, spawn_bus)
            .add_systems(OnExit(GameState::Menu), reset_bus_to_route_start)
            .add_systems(
                FixedUpdate,
                physics::drive_bus.run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                (
                    bus_actions.in_set(BusActionSet).after(InputSet).run_if(in_state(GameState::Playing)),
                    animate_doors,
                    update_wheel_visuals,
                    update_lights,
                ),
            );
    }
}

/// Where the driver's eyes are, in bus local space (used by the cockpit camera).
pub const DRIVER_EYE: Vec3 = Vec3::new(-0.55, 0.75, -5.25);
/// Front door center, local space (used for passenger boarding).
pub const FRONT_DOOR: Vec3 = Vec3::new(1.3, -0.9, -4.7);
pub const REAR_DOOR:  Vec3 = Vec3::new(1.3, -0.9, 0.9);

fn spawn_bus(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    tuning: Res<BusTuning>,
    route: Res<Route>,
) {
    let t = &*tuning;
    let size = t.body_size;
    let body_offset = Vec3::new(0.0, 0.05, 0.0);

    // Material helpers
    let mat = |mats: &mut Assets<StandardMaterial>, c: Color, rough: f32, metal: f32| {
        mats.add(StandardMaterial { base_color: c, perceptual_roughness: rough, metallic: metal, ..default() })
    };
    let emissive = |mats: &mut Assets<StandardMaterial>, c: Color, strength: f32| {
        mats.add(StandardMaterial {
            base_color: c,
            emissive: LinearRgba::from(c) * strength,
            ..default()
        })
    };

    // --- Main materials ---
    let paint       = mat(&mut mats, Color::srgb(0.95, 0.68, 0.08), 0.30, 0.08);  // bright yellow
    let paint_dark  = mat(&mut mats, Color::srgb(0.10, 0.12, 0.15), 0.60, 0.20);  // near-black skirt/roof
    let chrome      = mats.add(StandardMaterial {
        base_color: Color::srgb(0.86, 0.86, 0.90),
        perceptual_roughness: 0.06,
        metallic: 0.98,
        reflectance: 0.95,
        ..default()
    });
    let glass       = mats.add(StandardMaterial {
        base_color: Color::srgba(0.06, 0.10, 0.16, 0.90),
        perceptual_roughness: 0.04,
        metallic: 0.5,
        reflectance: 0.9,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let glass_tint  = mats.add(StandardMaterial {   // darker side windows
        base_color: Color::srgba(0.04, 0.07, 0.12, 0.88),
        perceptual_roughness: 0.04,
        metallic: 0.5,
        reflectance: 0.9,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let tire        = mat(&mut mats, Color::srgb(0.05, 0.05, 0.05), 0.90, 0.0);
    let rim         = mat(&mut mats, Color::srgb(0.72, 0.72, 0.74), 0.25, 0.85);
    let interior    = mat(&mut mats, Color::srgb(0.14, 0.15, 0.18), 0.80, 0.0);
    let seat_color  = mat(&mut mats, Color::srgb(0.55, 0.12, 0.12), 0.85, 0.0);
    let headlight   = emissive(&mut mats, Color::srgb(1.0, 0.97, 0.88), 7.0);
    let sign_mat    = emissive(&mut mats, Color::srgb(1.0, 0.60, 0.1), 5.0);
    let dest_sign   = emissive(&mut mats, Color::srgb(0.5, 0.78, 1.0), 4.0);
    let floor_mat   = mat(&mut mats, Color::srgb(0.22, 0.22, 0.24), 0.90, 0.0);

    let lights = BusLightMaterials {
        brake_on:   emissive(&mut mats, Color::srgb(1.0, 0.05, 0.02), 28.0),
        brake_off:  mat(&mut mats, Color::srgb(0.35, 0.02, 0.02), 0.3, 0.0),
        reverse_on: emissive(&mut mats, Color::srgb(1.0, 1.0, 1.0), 12.0),
        reverse_off: mat(&mut mats, Color::srgb(0.60, 0.60, 0.60), 0.3, 0.0),
        amber_on:   emissive(&mut mats, Color::srgb(1.0, 0.55, 0.0), 28.0),
        amber_off:  mat(&mut mats, Color::srgb(0.45, 0.25, 0.02), 0.3, 0.0),
    };

    let half = size * 0.5;
    let meshes_ref = &mut *meshes;
    let body_mesh       = meshes_ref.add(Cuboid::new(size.x, size.y, size.z));
    // Tapered upper body section (slightly narrower)
    let upper_mesh      = meshes_ref.add(Cuboid::new(size.x - 0.08, size.y * 0.35, size.z - 0.4));
    // Window band: wraps sides + front/rear
    let band_mesh       = meshes_ref.add(Cuboid::new(size.x + 0.02, 1.08, size.z - 1.0));
    let windshield_mesh = meshes_ref.add(Cuboid::new(size.x - 0.22, 1.55, 0.04));
    // A-pillar divider in the windshield
    let a_pillar        = meshes_ref.add(Cuboid::new(0.08, 1.55, 0.06));
    let rear_window     = meshes_ref.add(Cuboid::new(size.x - 0.5, 0.85, 0.04));
    // Dark lower skirt (wider, slightly shorter)
    let skirt_mesh      = meshes_ref.add(Cuboid::new(size.x + 0.04, 0.38, size.z + 0.04));
    // Waistline chrome strip
    let chrome_strip    = meshes_ref.add(Cuboid::new(size.x + 0.08, 0.055, size.z - 0.3));
    // Upper chrome trim at roof join
    let roof_trim       = meshes_ref.add(Cuboid::new(size.x + 0.06, 0.055, size.z - 0.2));
    // Roof panel (slightly inset)
    let roof_panel      = meshes_ref.add(Cuboid::new(size.x - 0.12, 0.08, size.z - 0.2));
    // Roof ribs (structural raised strips)
    let roof_rib        = meshes_ref.add(Cuboid::new(size.x - 0.2, 0.06, 0.12));
    // Two AC units on roof
    let ac_main         = meshes_ref.add(Cuboid::new(1.9, 0.38, 3.4));
    let ac_rear         = meshes_ref.add(Cuboid::new(1.4, 0.26, 2.0));
    // Destination sign (front top)
    let sign_mesh       = meshes_ref.add(Cuboid::new(1.9, 0.32, 0.055));
    let dest_sign_mesh  = meshes_ref.add(Cuboid::new(size.x - 0.5, 0.26, 0.055));  // side destination strips
    let side_dest       = meshes_ref.add(Cuboid::new(0.055, 0.22, size.z * 0.60));
    // Front face details
    let grille_slat     = meshes_ref.add(Cuboid::new(size.x * 0.68, 0.045, 0.04));
    let grille_frame    = meshes_ref.add(Cuboid::new(size.x * 0.72, 0.52, 0.06));
    let bumper_front    = meshes_ref.add(Cuboid::new(size.x + 0.06, 0.26, 0.14));
    let bumper_rear     = meshes_ref.add(Cuboid::new(size.x + 0.06, 0.26, 0.14));
    let fog_light_mesh  = meshes_ref.add(Cuboid::new(0.22, 0.12, 0.05));
    let headlight_mesh  = meshes_ref.add(Cuboid::new(0.42, 0.20, 0.055));
    // Rear light bar (full width)
    let rear_bar        = meshes_ref.add(Cuboid::new(size.x - 0.2, 0.18, 0.055));
    let rear_light_mesh = meshes_ref.add(Cuboid::new(0.22, 0.42, 0.055));
    let side_ind_mesh   = meshes_ref.add(Cuboid::new(0.055, 0.12, 0.28));
    // Doors
    let door_mesh       = meshes_ref.add(Cuboid::new(0.06, 2.1, 0.62));
    // Cockpit / interior
    let dash_mesh       = meshes_ref.add(Cuboid::new(size.x - 0.2, 0.28, 0.65));
    let pillar_mesh     = meshes_ref.add(Cuboid::new(0.12, 1.65, 0.12));
    let roof_edge_mesh  = meshes_ref.add(Cuboid::new(size.x - 0.2, 0.26, 0.42));
    let fare_box        = meshes_ref.add(Cuboid::new(0.35, 0.65, 0.35));
    let grab_rail       = meshes_ref.add(Cylinder::new(0.025, 1.6));
    let floor_panel     = meshes_ref.add(Cuboid::new(size.x - 0.4, 0.06, size.z - 0.3));
    let seat_mesh       = meshes_ref.add(Cuboid::new(0.5, 0.52, 0.42));
    // Steering wheel + column
    let steering_mesh   = meshes_ref.add(Torus::new(0.17, 0.21));
    let col_mesh        = meshes_ref.add(Cuboid::new(0.06, 0.4, 0.06));
    // Mirrors
    let mirror_arm      = meshes_ref.add(Cuboid::new(0.5, 0.055, 0.055));
    let mirror_mesh     = meshes_ref.add(Cuboid::new(0.08, 0.50, 0.28));
    // Wheels & arches
    let wheel_mesh      = meshes_ref.add(Cylinder::new(t.wheel_radius, 0.36));
    let hub_mesh        = meshes_ref.add(Cylinder::new(t.wheel_radius * 0.56, 0.38));
    let spoke_mesh      = meshes_ref.add(Cuboid::new(0.38, 0.09, t.wheel_radius * 1.42));
    let arch            = meshes_ref.add(Cylinder::new(0.68, 0.18));
    let arch_trim       = meshes_ref.add(Torus::new(0.65, 0.68));

    let start = route.start_transform();

    commands
        .spawn((
            Name::new("Bus"),
            Bus,
            BusState::default(),
            start.with_translation(start.translation + Vec3::Y * 1.6),
            Visibility::default(),
            RigidBody::Dynamic,
            Collider::compound(vec![(
                body_offset,
                Quat::IDENTITY,
                Collider::cuboid(size.x, size.y, size.z),
            )]),
            ColliderDensity(t.mass / (size.x * size.y * size.z)),
            CenterOfMass(t.center_of_mass),
            Friction::new(0.15),
            Restitution::new(0.0),
            LinearDamping(0.02),
            AngularDamping(0.4),
            TransformInterpolation,
            CollisionEventsEnabled,
        ))
        .with_children(|bus| {
            // ----------------------------------------------------------------
            // EXTERIOR SHELL
            // ----------------------------------------------------------------

            // Main body shell
            bus.spawn((Mesh3d(body_mesh), MeshMaterial3d(paint.clone()), Transform::from_translation(body_offset)));
            // Slightly tapered upper section for a more modern profile
            bus.spawn((Mesh3d(upper_mesh), MeshMaterial3d(paint.clone()),
                Transform::from_xyz(0.0, half.y * 0.65, 0.3)));

            // Window band wrapping front, sides, rear
            bus.spawn((Mesh3d(band_mesh), MeshMaterial3d(glass_tint.clone()), Transform::from_xyz(0.0, 0.58, 0.3)));

            // Windshield (large front panel, slightly tilted)
            bus.spawn((Mesh3d(windshield_mesh.clone()), MeshMaterial3d(glass.clone()),
                Transform::from_xyz(0.0, 0.46, -half.z)));
            // A-pillar dividers
            for x in [-0.6f32, 0.6] {
                bus.spawn((Mesh3d(a_pillar.clone()), MeshMaterial3d(paint_dark.clone()),
                    Transform::from_xyz(x, 0.46, -half.z - 0.01)));
            }
            // Rear window
            bus.spawn((Mesh3d(rear_window), MeshMaterial3d(glass_tint.clone()),
                Transform::from_xyz(0.0, 0.72, half.z + 0.01)));

            // Dark lower skirt
            bus.spawn((Mesh3d(skirt_mesh), MeshMaterial3d(paint_dark.clone()), Transform::from_xyz(0.0, -1.08, 0.0)));

            // Chrome waist strip
            bus.spawn((Mesh3d(chrome_strip), MeshMaterial3d(chrome.clone()), Transform::from_xyz(0.0, -0.08, 0.3)));
            // Chrome roof trim
            bus.spawn((Mesh3d(roof_trim), MeshMaterial3d(chrome.clone()), Transform::from_xyz(0.0, half.y - 0.03, 0.3)));

            // Roof panel
            bus.spawn((Mesh3d(roof_panel), MeshMaterial3d(paint_dark.clone()),
                Transform::from_xyz(0.0, half.y + 0.04, 0.3)));
            // Roof structural ribs
            for z_rib in [-3.0f32, -1.0, 1.0, 3.0] {
                bus.spawn((Mesh3d(roof_rib.clone()), MeshMaterial3d(paint_dark.clone()),
                    Transform::from_xyz(0.0, half.y + 0.08, z_rib)));
            }

            // AC units (two, staggered)
            bus.spawn((Mesh3d(ac_main), MeshMaterial3d(paint_dark.clone()), Transform::from_xyz(0.0, half.y + 0.19 + 0.08, 1.2)));
            bus.spawn((Mesh3d(ac_rear), MeshMaterial3d(paint_dark.clone()), Transform::from_xyz(0.2, half.y + 0.13 + 0.08, -2.5)));

            // ----------------------------------------------------------------
            // FRONT FACE
            // ----------------------------------------------------------------

            // Destination / route sign (amber)
            bus.spawn((Mesh3d(sign_mesh), MeshMaterial3d(sign_mat), Transform::from_xyz(0.0, 1.22, -half.z - 0.03)));
            // Windscreen destination strip (blue LED)
            bus.spawn((Mesh3d(dest_sign_mesh), MeshMaterial3d(dest_sign.clone()), Transform::from_xyz(0.0, half.y - 0.18, -half.z - 0.03)));

            // Front bumper (chrome trim)
            bus.spawn((Mesh3d(bumper_front), MeshMaterial3d(chrome.clone()), Transform::from_xyz(0.0, -1.3, -half.z - 0.07)));

            // Grille frame (dark recessed panel)
            bus.spawn((Mesh3d(grille_frame), MeshMaterial3d(paint_dark.clone()), Transform::from_xyz(0.0, -0.68, -half.z - 0.02)));
            // Grille slats (5 horizontal chrome strips)
            for row in 0..5 {
                bus.spawn((Mesh3d(grille_slat.clone()), MeshMaterial3d(chrome.clone()),
                    Transform::from_xyz(0.0, -0.46 - row as f32 * 0.11, -half.z - 0.05)));
            }

            // Headlights (twin, outer)
            for x in [-1.02f32, 1.02] {
                bus.spawn((Mesh3d(headlight_mesh.clone()), MeshMaterial3d(headlight.clone()),
                    Transform::from_xyz(x, -0.72, -half.z - 0.03)));
            }
            // Fog lights (lower, inner)
            for x in [-0.55f32, 0.55] {
                bus.spawn((Mesh3d(fog_light_mesh.clone()), MeshMaterial3d(headlight.clone()),
                    Transform::from_xyz(x, -1.22, -half.z - 0.04)));
            }

            // ----------------------------------------------------------------
            // REAR FACE
            // ----------------------------------------------------------------

            // Rear bumper (chrome)
            bus.spawn((Mesh3d(bumper_rear), MeshMaterial3d(chrome.clone()), Transform::from_xyz(0.0, -1.3, half.z + 0.07)));

            // Full-width rear light bar
            bus.spawn((Mesh3d(rear_bar), MeshMaterial3d(paint_dark.clone()), Transform::from_xyz(0.0, -0.52, half.z + 0.03)));

            // Rear lights: brake/reverse/indicators
            for x in [-1.05f32, 1.05] {
                bus.spawn((BusLight::Brake, Mesh3d(rear_light_mesh.clone()), MeshMaterial3d(lights.brake_off.clone()),
                    Transform::from_xyz(x, -0.52, half.z + 0.04)));
                bus.spawn((BusLight::Reverse, Mesh3d(headlight_mesh.clone()), MeshMaterial3d(lights.reverse_off.clone()),
                    Transform::from_xyz(x * 0.55, -0.86, half.z + 0.04)));
                let ind = if x < 0.0 { BusLight::IndicatorLeft } else { BusLight::IndicatorRight };
                for z in [-half.z - 0.04, half.z + 0.04] {
                    bus.spawn((ind, Mesh3d(headlight_mesh.clone()), MeshMaterial3d(lights.amber_off.clone()),
                        Transform::from_xyz(x, -0.33, z).with_scale(Vec3::new(0.6, 1.0, 1.0))));
                }
                bus.spawn((ind, Mesh3d(side_ind_mesh.clone()), MeshMaterial3d(lights.amber_off.clone()),
                    Transform::from_xyz(x.signum() * (half.x + 0.03), -0.58, -3.0)));
            }

            // ----------------------------------------------------------------
            // WHEEL ARCHES (visual only, painted dark)
            // ----------------------------------------------------------------
            for (i, hp) in t.hardpoints().iter().enumerate() {
                let side = hp.x.signum();
                bus.spawn((Mesh3d(arch.clone()), MeshMaterial3d(paint_dark.clone()),
                    Transform::from_xyz(side * (half.x + 0.01), hp.y - 0.08, hp.z)
                        .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))));
                // Chrome arch trim ring
                bus.spawn((Mesh3d(arch_trim.clone()), MeshMaterial3d(chrome.clone()),
                    Transform::from_xyz(side * (half.x + 0.03), hp.y - 0.08, hp.z)
                        .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2))));
                let _ = i;
            }

            // ----------------------------------------------------------------
            // SIDE DETAILS
            // ----------------------------------------------------------------

            // Side destination LED strips (above window line, both sides)
            for side in [-1.0f32, 1.0] {
                bus.spawn((Mesh3d(side_dest.clone()), MeshMaterial3d(dest_sign.clone()),
                    Transform::from_xyz(side * (half.x + 0.02), half.y - 0.22, 0.0)));
            }

            // Doors on the right (curb) side — two double-leaf doors
            for door_center in [FRONT_DOOR, REAR_DOOR] {
                for (k, leaf) in [-0.31f32, 0.31].iter().enumerate() {
                    let closed = Vec3::new(half.x + 0.03, 0.0, door_center.z + leaf);
                    let dir = if k == 0 { -1.0 } else { 1.0 };
                    bus.spawn((
                        DoorPanel { closed, open_offset: Vec3::new(0.13, 0.0, dir * 0.58) },
                        Mesh3d(door_mesh.clone()),
                        MeshMaterial3d(glass_tint.clone()),
                        Transform::from_translation(closed),
                    ));
                }
            }

            // Side mirrors (chrome housing)
            for x in [-1.0f32, 1.0] {
                bus.spawn((Mesh3d(mirror_arm.clone()), MeshMaterial3d(paint_dark.clone()),
                    Transform::from_xyz(x * (half.x + 0.26), 0.92, -half.z + 0.18)));
                bus.spawn((Mesh3d(mirror_mesh.clone()), MeshMaterial3d(chrome.clone()),
                    Transform::from_xyz(x * (half.x + 0.52), 0.78, -half.z + 0.18)));
            }

            // ----------------------------------------------------------------
            // COCKPIT INTERIOR
            // ----------------------------------------------------------------

            // Floor visible through windshield
            bus.spawn((Mesh3d(floor_panel), MeshMaterial3d(floor_mat), Transform::from_xyz(0.0, -1.33, 0.0)));

            // Dashboard
            bus.spawn((Mesh3d(dash_mesh), MeshMaterial3d(interior.clone()), Transform::from_xyz(0.0, -0.14, -half.z + 0.48)));
            bus.spawn((Mesh3d(roof_edge_mesh), MeshMaterial3d(interior.clone()), Transform::from_xyz(0.0, 1.27, -half.z + 0.27)));

            // A-pillars (interior)
            for x in [-1.18f32, 1.18] {
                bus.spawn((Mesh3d(pillar_mesh.clone()), MeshMaterial3d(interior.clone()),
                    Transform::from_xyz(x, 0.42, -half.z + 0.12)));
            }

            // Fare box
            bus.spawn((Mesh3d(fare_box), MeshMaterial3d(interior.clone()),
                Transform::from_xyz(0.9, -0.65, -4.5)));

            // Grab rails near doors (vertical cylinders)
            for (gx, gz) in [(1.1f32, -4.0f32), (1.1, 1.2)] {
                bus.spawn((Mesh3d(grab_rail.clone()), MeshMaterial3d(chrome.clone()),
                    Transform::from_xyz(gx, 0.3, gz)));
            }

            // Passenger seats (a few rows visible through side windows)
            for row in 0..4 {
                for side in [-0.9f32, 0.9] {
                    let sz = -2.5 + row as f32 * 1.6;
                    bus.spawn((Mesh3d(seat_mesh.clone()), MeshMaterial3d(seat_color.clone()),
                        Transform::from_xyz(side, -0.75, sz)));
                }
            }

            // Steering wheel + column
            bus.spawn((
                SteeringWheel,
                Mesh3d(steering_mesh),
                MeshMaterial3d(interior.clone()),
                Transform::from_translation(DRIVER_EYE + Vec3::new(0.0, -0.56, -0.46)),
            ));
            bus.spawn((Mesh3d(col_mesh), MeshMaterial3d(interior.clone()),
                Transform::from_translation(DRIVER_EYE + Vec3::new(0.0, -0.75, -0.42))));

            // ----------------------------------------------------------------
            // WHEELS (4 corners + visual spokes)
            // ----------------------------------------------------------------
            for (i, hp) in t.hardpoints().iter().enumerate() {
                let side = hp.x.signum();
                bus.spawn((
                    WheelVisual(i),
                    Transform::from_xyz(side * 1.14, hp.y - t.suspension_rest, hp.z),
                    Visibility::default(),
                ))
                .with_children(|w| {
                    let axis = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
                    w.spawn((Mesh3d(wheel_mesh.clone()), MeshMaterial3d(tire.clone()), Transform::from_rotation(axis)));
                    w.spawn((Mesh3d(hub_mesh.clone()), MeshMaterial3d(rim.clone()), Transform::from_rotation(axis)));
                    // 3 visible spokes for realism
                    for k in 0..3 {
                        let angle = k as f32 * std::f32::consts::FRAC_PI_2 * (2.0 / 3.0);
                        w.spawn((Mesh3d(spoke_mesh.clone()), MeshMaterial3d(rim.clone()),
                            Transform::default().with_rotation(Quat::from_rotation_x(angle))));
                    }
                });
            }
        });

    commands.insert_resource(lights);
}

#[derive(Component)]
struct SteeringWheel;

/// Puts the bus back on the route start, upright and still.
fn reset_bus_to_route_start(
    route: Res<Route>,
    mut q: Query<
        (&mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity, &mut BusState, &mut Transform),
        With<Bus>,
    >,
) {
    let start = route.start_transform();
    for (mut p, mut r, mut lv, mut av, mut st, mut tf) in &mut q {
        let pos = start.translation + Vec3::Y * 1.6;
        p.0 = pos;
        r.0 = start.rotation;
        lv.0 = Vec3::ZERO;
        av.0 = Vec3::ZERO;
        *tf = Transform::from_translation(pos).with_rotation(start.rotation);
        *st = BusState::default();
    }
}

fn bus_actions(
    presses: Res<ActionPresses>,
    time: Res<Time>,
    mut events: MessageWriter<BusEvent>,
    mut q: Query<
        (&mut BusState, &mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity),
        With<Bus>,
    >,
) {
    for (mut st, mut pos, mut rot, mut lv, mut av) in &mut q {
        if presses.doors {
            if st.doors_open {
                st.doors_open = false;
                events.write(BusEvent::DoorsClosed);
            } else if st.speed.abs() < 1.0 {
                st.doors_open = true;
                events.write(BusEvent::DoorsOpened);
            }
        }
        let toggle = |current: Indicator, side: Indicator| if current == side { Indicator::Off } else { side };
        if presses.indicator_left || presses.indicator_right {
            let side = if presses.indicator_left { Indicator::Left } else { Indicator::Right };
            st.indicator = toggle(st.indicator, side);
            st.indicator_timer = 0.0;
            st.indicator_peak_steer = 0.0;
            events.write(BusEvent::IndicatorTick);
        }
        if st.indicator != Indicator::Off {
            let before = st.indicator_timer;
            st.indicator_timer += time.delta_secs();
            if (before / 0.4).floor() != (st.indicator_timer / 0.4).floor() {
                events.write(BusEvent::IndicatorTick);
            }
            let steer = st.steer_angle;
            let turning_same_way = match st.indicator {
                Indicator::Left  => steer < 0.0,
                Indicator::Right => steer > 0.0,
                Indicator::Off   => false,
            };
            if turning_same_way {
                st.indicator_peak_steer = st.indicator_peak_steer.max(steer.abs());
            }
            if st.indicator_peak_steer > 0.3 && steer.abs() < 0.05 {
                st.indicator = Indicator::Off;
            }
        }
        if presses.reset {
            let fwd = rot.0 * Vec3::NEG_Z;
            let yaw = (-fwd.x).atan2(-fwd.z);
            rot.0 = Quat::from_rotation_y(yaw);
            pos.0 += Vec3::Y * 0.8;
            lv.0 = Vec3::ZERO;
            av.0 = Vec3::ZERO;
        }
    }
}

fn animate_doors(
    time: Res<Time>,
    mut buses: Query<&mut BusState, With<Bus>>,
    mut doors: Query<(&DoorPanel, &mut Transform)>,
) {
    let Ok(mut st) = buses.single_mut() else { return };
    let target = if st.doors_open { 1.0 } else { 0.0 };
    let step = time.delta_secs() * 1.6;
    st.door_anim += (target - st.door_anim).clamp(-step, step);
    let a = st.door_anim;
    let out   = (a * 3.0).min(1.0);
    let slide = ((a - 0.2) / 0.8).clamp(0.0, 1.0);
    for (door, mut tf) in &mut doors {
        tf.translation = door.closed + Vec3::new(door.open_offset.x * out, 0.0, door.open_offset.z * slide);
    }
}

fn update_wheel_visuals(
    tuning: Res<BusTuning>,
    buses: Query<&BusState, With<Bus>>,
    mut wheels: Query<(&WheelVisual, &mut Transform), Without<SteeringWheel>>,
    mut steering: Query<&mut Transform, With<SteeringWheel>>,
) {
    let Ok(st) = buses.single() else { return };
    let t = &*tuning;
    let hps = t.hardpoints();
    for (w, mut tf) in &mut wheels {
        let i = w.0;
        let hp = hps[i];
        let travel = if st.contact[i] { t.suspension_rest - st.compression[i] } else { t.suspension_rest };
        tf.translation = Vec3::new(hp.x.signum() * 1.14, hp.y - travel, hp.z);
        tf.rotation = Quat::from_rotation_y(-st.wheel_steer[i]) * Quat::from_rotation_x(-st.wheel_spin[i]);
    }
    for mut tf in &mut steering {
        tf.rotation = Quat::from_rotation_x(1.1) * Quat::from_rotation_y(-st.steer_angle * 8.0);
    }
}

fn update_lights(
    mats: Option<Res<BusLightMaterials>>,
    buses: Query<&BusState, With<Bus>>,
    mut lights: Query<(&BusLight, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let Some(m) = mats else { return };
    let Ok(st) = buses.single() else { return };
    let blink_on = (st.indicator_timer % 0.8) < 0.4;
    for (light, mut mat) in &mut lights {
        let on = match light {
            BusLight::Brake         => st.brake > 0.05 || st.door_brake,
            BusLight::Reverse       => st.direction == DriveDirection::Reverse,
            BusLight::IndicatorLeft  => st.indicator == Indicator::Left  && blink_on,
            BusLight::IndicatorRight => st.indicator == Indicator::Right && blink_on,
        };
        let handle = match (light, on) {
            (BusLight::Brake,  true)  => &m.brake_on,
            (BusLight::Brake,  false) => &m.brake_off,
            (BusLight::Reverse, true) => &m.reverse_on,
            (BusLight::Reverse, false) => &m.reverse_off,
            (_, true)  => &m.amber_on,
            (_, false) => &m.amber_off,
        };
        if mat.0 != *handle {
            mat.0 = handle.clone();
        }
    }
}
