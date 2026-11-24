//! The bus: spawning, state, actions (doors, indicators, reset) and visuals.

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
    /// Panels slide outward then along the body.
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
pub const REAR_DOOR: Vec3 = Vec3::new(1.3, -0.9, 0.9);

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

    let mat = |mats: &mut Assets<StandardMaterial>, c: Color, rough: f32, metal: f32| {
        mats.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: rough,
            metallic: metal,
            ..default()
        })
    };
    let emissive = |mats: &mut Assets<StandardMaterial>, c: Color, strength: f32| {
        mats.add(StandardMaterial {
            base_color: c,
            emissive: LinearRgba::from(c) * strength,
            ..default()
        })
    };

    let paint = mat(&mut mats, Color::srgb(0.95, 0.68, 0.08), 0.35, 0.1);
    let paint_dark = mat(&mut mats, Color::srgb(0.12, 0.14, 0.17), 0.6, 0.2);
    let glass = mats.add(StandardMaterial {
        base_color: Color::srgba(0.08, 0.12, 0.16, 0.92),
        perceptual_roughness: 0.05,
        metallic: 0.4,
        reflectance: 0.8,
        ..default()
    });
    let tire = mat(&mut mats, Color::srgb(0.05, 0.05, 0.05), 0.9, 0.0);
    let rim = mat(&mut mats, Color::srgb(0.7, 0.7, 0.72), 0.3, 0.8);
    let interior = mat(&mut mats, Color::srgb(0.16, 0.17, 0.19), 0.8, 0.0);
    let headlight = emissive(&mut mats, Color::srgb(1.0, 0.97, 0.85), 6.0);
    let sign = emissive(&mut mats, Color::srgb(1.0, 0.6, 0.1), 4.0);

    let lights = BusLightMaterials {
        brake_on: emissive(&mut mats, Color::srgb(1.0, 0.05, 0.02), 25.0),
        brake_off: mat(&mut mats, Color::srgb(0.35, 0.02, 0.02), 0.3, 0.0),
        reverse_on: emissive(&mut mats, Color::srgb(1.0, 1.0, 1.0), 10.0),
        reverse_off: mat(&mut mats, Color::srgb(0.6, 0.6, 0.6), 0.3, 0.0),
        amber_on: emissive(&mut mats, Color::srgb(1.0, 0.55, 0.0), 25.0),
        amber_off: mat(&mut mats, Color::srgb(0.45, 0.25, 0.02), 0.3, 0.0),
    };

    let mut cuboid = |w: f32, h: f32, d: f32| meshes.add(Cuboid::new(w, h, d));
    let body_mesh = cuboid(size.x, size.y, size.z);
    let band_mesh = cuboid(size.x + 0.02, 1.05, size.z - 1.2);
    let windshield_mesh = cuboid(size.x - 0.2, 1.5, 0.04);
    let rear_window_mesh = cuboid(size.x - 0.5, 0.8, 0.04);
    let skirt_mesh = cuboid(size.x + 0.03, 0.35, size.z + 0.03);
    let roof_unit_mesh = cuboid(1.8, 0.35, 3.2);
    let sign_mesh = cuboid(1.8, 0.3, 0.05);
    let headlight_mesh = cuboid(0.35, 0.18, 0.05);
    let rear_light_mesh = cuboid(0.18, 0.4, 0.05);
    let side_ind_mesh = cuboid(0.05, 0.1, 0.25);
    let door_mesh = cuboid(0.06, 2.1, 0.6);
    let dash_mesh = cuboid(size.x - 0.2, 0.25, 0.6);
    let pillar_mesh = cuboid(0.12, 1.6, 0.12);
    let roof_edge_mesh = cuboid(size.x - 0.2, 0.25, 0.4);
    let mirror_arm_mesh = cuboid(0.5, 0.05, 0.05);
    let mirror_mesh = cuboid(0.08, 0.45, 0.25);
    let wheel_mesh = meshes.add(Cylinder::new(t.wheel_radius, 0.34));
    let hub_mesh = meshes.add(Cylinder::new(t.wheel_radius * 0.55, 0.36));
    let steering_mesh = meshes.add(Torus::new(0.17, 0.21));

    let half = size * 0.5;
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
            // ColliderDensity chosen so the body weighs ~tuning.mass with realistic inertia.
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
            // Body shell
            bus.spawn((Mesh3d(body_mesh), MeshMaterial3d(paint.clone()), Transform::from_translation(body_offset)));
            // Window band (both sides + front/rear wrap)
            bus.spawn((
                Mesh3d(band_mesh),
                MeshMaterial3d(glass.clone()),
                Transform::from_xyz(0.0, 0.55, 0.3),
            ));
            // Windshield (front face, big)
            bus.spawn((
                Mesh3d(windshield_mesh),
                MeshMaterial3d(glass.clone()),
                Transform::from_xyz(0.0, 0.45, -half.z - 0.0),
            ));
            bus.spawn((
                Mesh3d(rear_window_mesh),
                MeshMaterial3d(glass.clone()),
                Transform::from_xyz(0.0, 0.7, half.z + 0.01),
            ));
            // Dark lower skirt
            bus.spawn((Mesh3d(skirt_mesh), MeshMaterial3d(paint_dark.clone()), Transform::from_xyz(0.0, -1.05, 0.0)));
            // Roof AC unit
            bus.spawn((
                Mesh3d(roof_unit_mesh),
                MeshMaterial3d(paint_dark.clone()),
                Transform::from_xyz(0.0, half.y + 0.05 + 0.17, 1.0),
            ));
            // Destination sign
            bus.spawn((
                Mesh3d(sign_mesh),
                MeshMaterial3d(sign),
                Transform::from_xyz(0.0, 1.2, -half.z - 0.03),
            ));
            // Headlights
            for x in [-0.95, 0.95] {
                bus.spawn((
                    Mesh3d(headlight_mesh.clone()),
                    MeshMaterial3d(headlight.clone()),
                    Transform::from_xyz(x, -0.75, -half.z - 0.03),
                ));
            }
            // Rear lights: brake (outer), reverse (inner), indicators (top)
            for x in [-1.05f32, 1.05] {
                bus.spawn((
                    BusLight::Brake,
                    Mesh3d(rear_light_mesh.clone()),
                    MeshMaterial3d(lights.brake_off.clone()),
                    Transform::from_xyz(x, -0.55, half.z + 0.03),
                ));
                bus.spawn((
                    BusLight::Reverse,
                    Mesh3d(headlight_mesh.clone()),
                    MeshMaterial3d(lights.reverse_off.clone()),
                    Transform::from_xyz(x * 0.6, -0.85, half.z + 0.03),
                ));
                let ind = if x < 0.0 { BusLight::IndicatorLeft } else { BusLight::IndicatorRight };
                for z in [-half.z - 0.03, half.z + 0.03] {
                    bus.spawn((
                        ind,
                        Mesh3d(headlight_mesh.clone()),
                        MeshMaterial3d(lights.amber_off.clone()),
                        Transform::from_xyz(x, -0.35, z).with_scale(Vec3::new(0.6, 1.0, 1.0)),
                    ));
                }
                bus.spawn((
                    ind,
                    Mesh3d(side_ind_mesh.clone()),
                    MeshMaterial3d(lights.amber_off.clone()),
                    Transform::from_xyz(x.signum() * (half.x + 0.03), -0.6, -3.0),
                ));
            }
            // Doors on the right (curb) side, two double-leaf doors
            for door_center in [FRONT_DOOR, REAR_DOOR] {
                for (k, leaf) in [-0.3f32, 0.3].iter().enumerate() {
                    let closed = Vec3::new(half.x + 0.03, 0.0, door_center.z + leaf);
                    let dir = if k == 0 { -1.0 } else { 1.0 };
                    bus.spawn((
                        DoorPanel { closed, open_offset: Vec3::new(0.12, 0.0, dir * 0.55) },
                        Mesh3d(door_mesh.clone()),
                        MeshMaterial3d(glass.clone()),
                        Transform::from_translation(closed),
                    ));
                }
            }
            // Side mirrors
            for x in [-1.0f32, 1.0] {
                bus.spawn((
                    Mesh3d(mirror_arm_mesh.clone()),
                    MeshMaterial3d(paint_dark.clone()),
                    Transform::from_xyz(x * (half.x + 0.25), 0.9, -half.z + 0.15),
                ));
                bus.spawn((
                    Mesh3d(mirror_mesh.clone()),
                    MeshMaterial3d(paint_dark.clone()),
                    Transform::from_xyz(x * (half.x + 0.5), 0.75, -half.z + 0.15),
                ));
            }
            // Cockpit interior (only visible from inside: the shell is culled from within)
            bus.spawn((
                Mesh3d(dash_mesh),
                MeshMaterial3d(interior.clone()),
                Transform::from_xyz(0.0, -0.15, -half.z + 0.45),
            ));
            bus.spawn((
                Mesh3d(roof_edge_mesh),
                MeshMaterial3d(interior.clone()),
                Transform::from_xyz(0.0, 1.25, -half.z + 0.25),
            ));
            for x in [-1.18f32, 1.18] {
                bus.spawn((
                    Mesh3d(pillar_mesh.clone()),
                    MeshMaterial3d(interior.clone()),
                    Transform::from_xyz(x, 0.4, -half.z + 0.1),
                ));
            }
            bus.spawn((
                SteeringWheel,
                Mesh3d(steering_mesh),
                MeshMaterial3d(interior.clone()),
                Transform::from_translation(DRIVER_EYE + Vec3::new(0.0, -0.55, -0.45)),
            ));
            // Wheels
            for (i, hp) in t.hardpoints().iter().enumerate() {
                let side = hp.x.signum();
                bus.spawn((
                    WheelVisual(i),
                    Transform::from_xyz(side * 1.13, hp.y - t.suspension_rest, hp.z),
                    Visibility::default(),
                ))
                .with_children(|w| {
                    let axis = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
                    w.spawn((Mesh3d(wheel_mesh.clone()), MeshMaterial3d(tire.clone()), Transform::from_rotation(axis)));
                    w.spawn((
                        Mesh3d(hub_mesh.clone()),
                        MeshMaterial3d(rim.clone()),
                        Transform::from_rotation(axis),
                    ));
                    // Spoke so spinning is visible
                    w.spawn((
                        Mesh3d(meshes.add(Cuboid::new(0.37, 0.08, t.wheel_radius * 1.4))),
                        MeshMaterial3d(tire.clone()),
                        Transform::default(),
                    ));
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
            // Doors only open when (almost) stopped.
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
            // tick on each on/off edge
            if (before / 0.4).floor() != (st.indicator_timer / 0.4).floor() {
                events.write(BusEvent::IndicatorTick);
            }
            // Auto-cancel after the turn: steering went past ~half lock and came back to center.
            let steer = st.steer_angle;
            let turning_same_way = match st.indicator {
                Indicator::Left => steer < 0.0,
                Indicator::Right => steer > 0.0,
                Indicator::Off => false,
            };
            if turning_same_way {
                st.indicator_peak_steer = st.indicator_peak_steer.max(steer.abs());
            }
            if st.indicator_peak_steer > 0.3 && steer.abs() < 0.05 {
                st.indicator = Indicator::Off;
            }
        }
        if presses.reset {
            // Upright, keep heading, lift slightly.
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
    // first push outward, then slide
    let out = (a * 3.0).min(1.0);
    let slide = ((a - 0.2) / 0.8).clamp(0.0, 1.0);
    for (door, mut tf) in &mut doors {
        tf.translation = door.closed
            + Vec3::new(door.open_offset.x * out, 0.0, door.open_offset.z * slide);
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
        // wheel center = hardpoint - (suspension length now)
        let travel = if st.contact[i] {
            t.suspension_rest - st.compression[i]
        } else {
            t.suspension_rest
        };
        tf.translation = Vec3::new(hp.x.signum() * 1.13, hp.y - travel, hp.z);
        tf.rotation = Quat::from_rotation_y(-st.wheel_steer[i]) * Quat::from_rotation_x(-st.wheel_spin[i]);
    }
    for mut tf in &mut steering {
        // Steering wheel tilted toward the driver; rotates ~ 8x the road wheel angle.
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
            BusLight::Brake => st.brake > 0.05 || st.door_brake,
            BusLight::Reverse => st.direction == DriveDirection::Reverse,
            BusLight::IndicatorLeft => st.indicator == Indicator::Left && blink_on,
            BusLight::IndicatorRight => st.indicator == Indicator::Right && blink_on,
        };
        let handle = match (light, on) {
            (BusLight::Brake, true) => &m.brake_on,
            (BusLight::Brake, false) => &m.brake_off,
            (BusLight::Reverse, true) => &m.reverse_on,
            (BusLight::Reverse, false) => &m.reverse_off,
            (_, true) => &m.amber_on,
            (_, false) => &m.amber_off,
        };
        if mat.0 != *handle {
            mat.0 = handle.clone();
        }
    }
}
