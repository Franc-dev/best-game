//! AI traffic: sedans, SUVs, vans, trucks and taxis that drive the grid roads,
//! keep gaps, and collide with the player bus.

use crate::state::GameState;
use crate::world::{BLOCK, GRID, LANE_OFFSET};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::f32::consts::FRAC_PI_2;

pub struct TrafficPlugin;

impl Plugin for TrafficPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_traffic)
            .add_systems(
                Update,
                (drive_traffic, spin_traffic_wheels).run_if(in_state(GameState::Playing)),
            );
    }
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrafficKind {
    Sedan,
    Suv,
    Van,
    Truck,
    Taxi,
}

impl TrafficKind {
    /// (width, height, length) in metres
    fn dims(self) -> (f32, f32, f32) {
        match self {
            Self::Sedan => (1.8, 1.42, 4.3),
            Self::Suv => (2.0, 1.72, 4.6),
            Self::Van => (2.1, 2.2, 5.6),
            Self::Truck => (2.4, 2.75, 8.0),
            Self::Taxi => (1.8, 1.45, 4.3),
        }
    }
    /// Target cruising speed in m/s
    fn base_speed(self) -> f32 {
        match self {
            Self::Sedan => 11.0,
            Self::Suv => 10.0,
            Self::Van => 8.5,
            Self::Truck => 7.5,
            Self::Taxi => 11.5,
        }
    }
}

#[derive(Component)]
pub struct TrafficVehicle {
    pub path: Vec<Vec3>,
    pub path_idx: usize,
    pub target_speed: f32,
    pub speed: f32,
    #[allow(dead_code)]
    pub kind: TrafficKind,
}

#[derive(Component)]
struct TrafficWheel;

// ---------------------------------------------------------------------------
// Tiny deterministic RNG (same as world.rs / people.rs)
// ---------------------------------------------------------------------------

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }
    fn f32(&mut self) -> f32 {
        self.next_u32() as f32 / u32::MAX as f32
    }
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32()
    }
}

// ---------------------------------------------------------------------------
// Spawn
// ---------------------------------------------------------------------------

fn spawn_traffic(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let mut rng = Rng::new(31337);

    // Build a grid of lane paths: one per road segment, in both directions.
    // Roads run along each grid line (i * BLOCK) for X and Z.
    // Right-hand traffic: each direction occupies one lane offset.
    let mut all_paths: Vec<Vec<Vec3>> = Vec::new();

    // Horizontal roads (along X axis, constant Z = j * BLOCK)
    for j in 0..=GRID {
        let z = j as f32 * BLOCK;
        // Right-hand traffic: right_of(+X) = +Z, right_of(-X) = -Z
        let lane_z_px = z + LANE_OFFSET;
        let lane_z_nx = z - LANE_OFFSET;
        // +X path
        let mut path_px = Vec::new();
        for i in 0..=GRID {
            path_px.push(Vec3::new(i as f32 * BLOCK, 0.5, lane_z_px));
        }
        all_paths.push(path_px);
        // -X path
        let mut path_nx = Vec::new();
        for i in (0..=GRID).rev() {
            path_nx.push(Vec3::new(i as f32 * BLOCK, 0.5, lane_z_nx));
        }
        all_paths.push(path_nx);
    }

    // Vertical roads (along Z axis, constant X = i * BLOCK)
    for i in 0..=GRID {
        let x = i as f32 * BLOCK;
        // Right-hand traffic: right_of(+Z) = -X, right_of(-Z) = +X
        let lane_x_pz = x - LANE_OFFSET;
        let lane_x_nz = x + LANE_OFFSET;
        // +Z path
        let mut path_pz = Vec::new();
        for j in 0..=GRID {
            path_pz.push(Vec3::new(lane_x_pz, 0.5, j as f32 * BLOCK));
        }
        all_paths.push(path_pz);
        // -Z path
        let mut path_nz = Vec::new();
        for j in (0..=GRID).rev() {
            path_nz.push(Vec3::new(lane_x_nz, 0.5, j as f32 * BLOCK));
        }
        all_paths.push(path_nz);
    }

    // Vehicle color palettes
    let sedan_colors = [
        Color::srgb(0.75, 0.15, 0.12), // red
        Color::srgb(0.15, 0.25, 0.70), // blue
        Color::srgb(0.90, 0.90, 0.88), // white
        Color::srgb(0.12, 0.12, 0.14), // black
        Color::srgb(0.55, 0.55, 0.57), // silver
        Color::srgb(0.22, 0.42, 0.22), // dark green
        Color::srgb(0.72, 0.52, 0.18), // gold
        Color::srgb(0.42, 0.18, 0.55), // purple
    ];
    let van_colors = [
        Color::srgb(0.90, 0.88, 0.85), // off-white
        Color::srgb(0.55, 0.55, 0.57), // silver
        Color::srgb(0.15, 0.20, 0.55), // navy
        Color::srgb(0.60, 0.22, 0.14), // brick red
    ];
    let truck_colors = [
        Color::srgb(0.65, 0.65, 0.63),
        Color::srgb(0.22, 0.30, 0.22),
        Color::srgb(0.72, 0.60, 0.20),
    ];
    let taxi_color = Color::srgb(0.98, 0.82, 0.08);

    // Shared meshes
    let wheel_mesh = meshes.add(Cylinder::new(0.3, 0.19));
    let hub_mesh = meshes.add(Cylinder::new(0.17, 0.21));
    let glass = mats.add(StandardMaterial {
        base_color: Color::srgba(0.08, 0.14, 0.20, 0.88),
        perceptual_roughness: 0.05,
        metallic: 0.4,
        reflectance: 0.8,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let rim = mats.add(StandardMaterial {
        base_color: Color::srgb(0.72, 0.72, 0.74),
        perceptual_roughness: 0.25,
        metallic: 0.85,
        ..default()
    });
    let tire_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.06, 0.06, 0.06),
        perceptual_roughness: 0.9,
        ..default()
    });

    // Spawn ~24 vehicles
    let specs: &[(TrafficKind, usize)] = &[
        (TrafficKind::Sedan, 10),
        (TrafficKind::Suv, 5),
        (TrafficKind::Van, 4),
        (TrafficKind::Truck, 3),
        (TrafficKind::Taxi, 2),
    ];

    for &(kind, count) in specs {
        for _ in 0..count {
            // Pick a random path and starting segment (avoid spawning right on top of the bus start)
            let mut pos;
            let mut next;
            let mut path;
            let mut start_node;
            let bus_start = Vec3::new(crate::world::BLOCK, 0.0, 22.0);
            loop {
                let path_idx_start = (rng.next_u32() as usize) % all_paths.len();
                path = all_paths[path_idx_start].clone();
                start_node = (rng.next_u32() as usize) % (path.len().saturating_sub(1));
                pos = path[start_node];
                next = path[(start_node + 1).min(path.len() - 1)];
                if pos.distance(bus_start) > 30.0 {
                    break;
                }
            }
            let dir = (next - pos).normalize_or(Vec3::NEG_Z);

            let speed_base = kind.base_speed();
            let speed_var = rng.range(-1.5, 1.5);
            let target_speed = (speed_base + speed_var).max(3.0);

            let (w, h, l) = kind.dims();
            let color = match kind {
                TrafficKind::Taxi => taxi_color,
                TrafficKind::Van => van_colors[(rng.next_u32() as usize) % van_colors.len()],
                TrafficKind::Truck => truck_colors[(rng.next_u32() as usize) % truck_colors.len()],
                _ => sedan_colors[(rng.next_u32() as usize) % sedan_colors.len()],
            };

            let paint = mats.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 0.35,
                metallic: 0.12,
                reflectance: 0.5,
                ..default()
            });
            let paint_dark = mats.add(StandardMaterial {
                base_color: Color::srgb(0.1, 0.1, 0.12),
                perceptual_roughness: 0.6,
                ..default()
            });
            let headlight_mat = mats.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.98, 0.9),
                emissive: LinearRgba::rgb(3.0, 2.8, 2.2),
                ..default()
            });
            let brake_mat = mats.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.1, 0.05),
                emissive: LinearRgba::rgb(2.5, 0.2, 0.1),
                ..default()
            });
            let taxi_sign_mat = mats.add(StandardMaterial {
                base_color: Color::srgb(0.1, 0.1, 0.12),
                perceptual_roughness: 0.9,
                ..default()
            });

            let tf = Transform::from_translation(pos).looking_to(dir, Vec3::Y);

            // Per-kind body shape
            let body_mesh = meshes.add(Cuboid::new(w, h * 0.55, l));
            let roof_mesh = match kind {
                TrafficKind::Sedan => meshes.add(Cuboid::new(w - 0.18, h * 0.48, l * 0.52)),
                TrafficKind::Suv => meshes.add(Cuboid::new(w - 0.14, h * 0.5, l * 0.62)),
                TrafficKind::Van | TrafficKind::Truck => {
                    meshes.add(Cuboid::new(w - 0.08, h * 0.44, l * 0.90))
                }
                TrafficKind::Taxi => meshes.add(Cuboid::new(w - 0.18, h * 0.48, l * 0.52)),
            };
            let bumper_mesh = meshes.add(Cuboid::new(w + 0.06, 0.12, 0.08));
            let headlight_mesh = meshes.add(Cuboid::new(0.26, 0.12, 0.05));
            let tail_mesh = meshes.add(Cuboid::new(0.22, 0.10, 0.05));
            let trim_mesh = meshes.add(Cuboid::new(w + 0.04, 0.04, l + 0.04));

            let chrome = mats.add(StandardMaterial {
                base_color: Color::srgb(0.82, 0.82, 0.85),
                perceptual_roughness: 0.08,
                metallic: 0.95,
                ..default()
            });

            let half_h = h * 0.5;
            let half_l = l * 0.5;
            let roof_offset_y = match kind {
                TrafficKind::Van | TrafficKind::Truck => h * 0.5 + h * 0.22,
                _ => h * 0.5 + h * 0.24,
            };
            let roof_offset_z = match kind {
                TrafficKind::Sedan | TrafficKind::Taxi => -l * 0.04,
                TrafficKind::Suv => 0.0,
                _ => 0.0,
            };

            commands
                .spawn((
                    Name::new(format!("Traffic:{:?}", kind)),
                    TrafficVehicle {
                        path,
                        path_idx: start_node + 1,
                        target_speed,
                        speed: target_speed * 0.5,
                        kind,
                    },
                    RigidBody::Kinematic,
                    Collider::cuboid(w, h, l),
                    CollisionEventsEnabled,
                    Friction::new(0.7),
                    tf,
                    Visibility::default(),
                ))
                .with_children(|car| {
                    // Lower body (the wide base)
                    car.spawn((
                        Mesh3d(body_mesh),
                        MeshMaterial3d(paint.clone()),
                        Transform::from_xyz(0.0, half_h * 0.5, 0.0),
                    ));
                    // Upper cabin/roof
                    car.spawn((
                        Mesh3d(roof_mesh),
                        MeshMaterial3d(match kind {
                            TrafficKind::Van | TrafficKind::Truck => paint.clone(),
                            _ => glass.clone(),
                        }),
                        Transform::from_xyz(0.0, roof_offset_y, roof_offset_z),
                    ));
                    // Chrome waistline trim
                    car.spawn((
                        Mesh3d(trim_mesh),
                        MeshMaterial3d(chrome.clone()),
                        Transform::from_xyz(0.0, half_h * 0.72, 0.0),
                    ));
                    // Front bumper
                    car.spawn((
                        Mesh3d(bumper_mesh.clone()),
                        MeshMaterial3d(paint_dark.clone()),
                        Transform::from_xyz(0.0, 0.08, -half_l - 0.04),
                    ));
                    // Rear bumper
                    car.spawn((
                        Mesh3d(bumper_mesh),
                        MeshMaterial3d(paint_dark.clone()),
                        Transform::from_xyz(0.0, 0.08, half_l + 0.04),
                    ));
                    // Headlights (front)
                    for x in [-w * 0.33, w * 0.33] {
                        car.spawn((
                            Mesh3d(headlight_mesh.clone()),
                            MeshMaterial3d(headlight_mat.clone()),
                            Transform::from_xyz(x, half_h * 0.6, -half_l - 0.03),
                        ));
                    }
                    // Taillights (rear)
                    for x in [-w * 0.33, w * 0.33] {
                        car.spawn((
                            Mesh3d(tail_mesh.clone()),
                            MeshMaterial3d(brake_mat.clone()),
                            Transform::from_xyz(x, half_h * 0.6, half_l + 0.03),
                        ));
                    }
                    // Taxi roof sign
                    if kind == TrafficKind::Taxi {
                        let sign_mesh = meshes.add(Cuboid::new(0.55, 0.22, 0.28));
                        car.spawn((
                            Mesh3d(sign_mesh),
                            MeshMaterial3d(taxi_sign_mat),
                            Transform::from_xyz(0.0, roof_offset_y + h * 0.26, roof_offset_z),
                        ));
                    }
                    // Truck cab/trailer distinction
                    if kind == TrafficKind::Truck {
                        let cab_mesh = meshes.add(Cuboid::new(w - 0.1, h * 0.44, l * 0.3));
                        car.spawn((
                            Mesh3d(cab_mesh),
                            MeshMaterial3d(glass.clone()),
                            Transform::from_xyz(0.0, roof_offset_y, -half_l * 0.65),
                        ));
                        let trailer_mesh = meshes.add(Cuboid::new(w - 0.08, h * 0.44, l * 0.60));
                        car.spawn((
                            Mesh3d(trailer_mesh),
                            MeshMaterial3d(paint.clone()),
                            Transform::from_xyz(0.0, roof_offset_y, half_l * 0.22),
                        ));
                    }
                    // Wheels (4 corners)
                    let axle_y = 0.3;
                    let hw = w * 0.5 + 0.04;
                    for (xi, zi) in [(-hw, -half_l * 0.65), (hw, -half_l * 0.65), (-hw, half_l * 0.65), (hw, half_l * 0.65)] {
                        car.spawn((
                            TrafficWheel,
                            Mesh3d(wheel_mesh.clone()),
                            MeshMaterial3d(tire_mat.clone()),
                            Transform::from_xyz(xi, axle_y, zi).with_rotation(Quat::from_rotation_z(FRAC_PI_2)),
                        ));
                        car.spawn((
                            Mesh3d(hub_mesh.clone()),
                            MeshMaterial3d(rim.clone()),
                            Transform::from_xyz(xi, axle_y, zi).with_rotation(Quat::from_rotation_z(FRAC_PI_2)),
                        ));
                    }
                    // Truck has rear dual wheels too
                    if kind == TrafficKind::Truck {
                        for (xi, zi) in [(-hw - 0.18, half_l * 0.65), (hw + 0.18, half_l * 0.65)] {
                            car.spawn((
                                Mesh3d(wheel_mesh.clone()),
                                MeshMaterial3d(tire_mat.clone()),
                                Transform::from_xyz(xi, axle_y, zi).with_rotation(Quat::from_rotation_z(FRAC_PI_2)),
                            ));
                        }
                    }
                });
        }
    }
}

// ---------------------------------------------------------------------------
// Drive AI
// ---------------------------------------------------------------------------

fn drive_traffic(
    time: Res<Time>,
    spatial: SpatialQuery,
    mut vehicles: Query<(Entity, &mut TrafficVehicle, &mut Transform, &mut LinearVelocity)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    for (entity, mut tv, mut tf, mut lv) in &mut vehicles {
        // Advance waypoint index
        loop {
            if tv.path_idx >= tv.path.len() {
                // Recycle: only teleport to p0 if nothing is nearby
                let p0 = tv.path[0];
                let filter = SpatialQueryFilter::from_excluded_entities([entity]);
                let blocked = spatial
                    .cast_ray(p0 + Vec3::Y * 0.6, Dir3::Y, 2.0, true, &filter)
                    .is_some();
                if blocked {
                    tv.speed = 0.0;
                    lv.0 = Vec3::ZERO;
                    break;
                }
                tv.path_idx = 1;
                let p1 = tv.path[1];
                let dir = (p1 - p0).normalize_or(Vec3::NEG_Z);
                tf.translation = p0;
                tf.look_to(dir, Vec3::Y);
                lv.0 = Vec3::ZERO;
                break;
            }
            let target = tv.path[tv.path_idx];
            let flat = Vec3::new(
                target.x - tf.translation.x,
                0.0,
                target.z - tf.translation.z,
            );
            if flat.length() > 2.5 {
                break;
            }
            tv.path_idx += 1;
        }

        if tv.path_idx >= tv.path.len() {
            continue;
        }

        let target = tv.path[tv.path_idx];
        let flat = Vec3::new(
            target.x - tf.translation.x,
            0.0,
            target.z - tf.translation.z,
        );
        let dir = flat.normalize_or(Vec3::NEG_Z);

        // Multi-ray forward check (left, center, right) for reliable gap-keeping
        let fwd = tf.forward();
        let right = tf.right();
        let filter = SpatialQueryFilter::from_excluded_entities([entity]);
        let gap_dist = 14.0 + tv.speed * 0.8;
        let mut min_hit = gap_dist;
        for lat in [-0.85f32, 0.0, 0.85] {
            let origin = tf.translation + Vec3::Y * 0.6 + *right * lat;
            if let Some(hit) = spatial.cast_ray(origin, fwd, gap_dist, true, &filter) {
                if hit.distance < min_hit {
                    min_hit = hit.distance;
                }
            }
        }
        let desired_speed = if min_hit < gap_dist {
            if min_hit < 7.5 {
                0.0
            } else {
                tv.target_speed * ((min_hit - 7.5) / (gap_dist - 7.5)).clamp(0.0, 1.0)
            }
        } else {
            tv.target_speed
        };

        let accel = if desired_speed > tv.speed { 2.5 } else { 14.0 };
        tv.speed += (desired_speed - tv.speed).clamp(-accel * dt, accel * dt);
        tv.speed = tv.speed.max(0.0);

        // Move and rotate
        let move_delta = dir * tv.speed * dt;
        tf.translation += move_delta;
        tf.translation.y = 0.5; // keep on ground
        if tv.speed > 0.3 {
            let target_rot = Transform::default().looking_to(dir, Vec3::Y).rotation;
            tf.rotation = tf.rotation.slerp(target_rot, (dt * 7.0).min(1.0));
        }

        lv.0 = dir * tv.speed;
    }
}

fn spin_traffic_wheels(
    time: Res<Time>,
    vehicles: Query<(&TrafficVehicle, &Children)>,
    mut wheels: Query<&mut Transform, With<TrafficWheel>>,
) {
    let dt = time.delta_secs();
    for (tv, children) in &vehicles {
        let spin_rate = tv.speed / 0.3; // wheel_radius ≈ 0.3
        for child in children.iter() {
            if let Ok(mut tf) = wheels.get_mut(child) {
                // Rotate around the wheel's local Y (which is the axle in world space)
                tf.rotation = tf.rotation * Quat::from_rotation_y(-spin_rate * dt);
            }
        }
    }
}
