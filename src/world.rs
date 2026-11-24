//! Procedural grid city: roads with lane markings, raised sidewalks (curbs you can
//! feel), buildings, parks, street lamps, and sun light.

use avian3d::prelude::*;
use bevy::light::{CascadeShadowConfigBuilder, NotShadowCaster};
use bevy::prelude::*;

/// Distance between road centerlines.
pub const BLOCK: f32 = 72.0;
/// Half the road width (curb to centerline).
pub const ROAD_HALF_WIDTH: f32 = 6.0;
/// Number of blocks per side. Roads run along i * BLOCK for i in 0..=GRID.
pub const GRID: i32 = 6;
/// Right-hand traffic: lane center offset from the centerline.
pub const LANE_OFFSET: f32 = 3.0;
pub const CURB_HEIGHT: f32 = 0.16;
/// Size of the 45° cut on each sidewalk corner.
pub const CURB_CHAMFER: f32 = 7.0;

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (spawn_lighting, spawn_city));
    }
}

/// Marks sidewalk/curb colliders (bumping these is not a crash).
#[derive(Component)]
pub struct Curb;

/// Tiny deterministic RNG so the city is the same every run (no extra dependency).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u32(&mut self) -> u32 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }
    pub fn f32(&mut self) -> f32 {
        self.next_u32() as f32 / u32::MAX as f32
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32()
    }
}

fn spawn_lighting(mut commands: Commands) {
    commands.spawn((
        DirectionalLight {
            illuminance: 12_000.0,
            shadow_maps_enabled: true,
            color: Color::srgb(1.0, 0.97, 0.9),
            ..default()
        },
        Transform::from_xyz(0.0, 0.0, 0.0).looking_to(Vec3::new(-0.45, -0.8, -0.35), Vec3::Y),
        CascadeShadowConfigBuilder {
            num_cascades: 3,
            maximum_distance: 220.0,
            first_cascade_far_bound: 30.0,
            ..default()
        }
        .build(),
    ));
}

fn spawn_city(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let span = GRID as f32 * BLOCK;
    let center = Vec3::new(span * 0.5, 0.0, span * 0.5);

    let mat = |mats: &mut Assets<StandardMaterial>, c: Color, rough: f32| {
        mats.add(StandardMaterial { base_color: c, perceptual_roughness: rough, ..default() })
    };
    let grass = mat(&mut mats, Color::srgb(0.30, 0.45, 0.22), 0.95);
    let asphalt = mat(&mut mats, Color::srgb(0.17, 0.17, 0.18), 0.9);
    let sidewalk = mat(&mut mats, Color::srgb(0.62, 0.61, 0.58), 0.85);
    let line_white = mat(&mut mats, Color::srgb(0.92, 0.92, 0.9), 0.6);
    let pole = mat(&mut mats, Color::srgb(0.25, 0.27, 0.3), 0.5);
    let lamp = mats.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.95, 0.8),
        emissive: LinearRgba::rgb(4.0, 3.6, 2.8),
        ..default()
    });
    let trunk = mat(&mut mats, Color::srgb(0.35, 0.24, 0.15), 0.9);
    let leaves = mat(&mut mats, Color::srgb(0.2, 0.42, 0.18), 0.9);
    let building_mats: Vec<_> = [
        (0.72, 0.68, 0.62),
        (0.55, 0.58, 0.62),
        (0.78, 0.74, 0.66),
        (0.62, 0.45, 0.38),
        (0.45, 0.50, 0.55),
        (0.82, 0.80, 0.76),
        (0.58, 0.62, 0.56),
        (0.40, 0.42, 0.46),
    ]
    .iter()
    .map(|&(r, g, b)| mat(&mut mats, Color::srgb(r, g, b), 0.8))
    .collect();
    let window_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.15, 0.2, 0.28),
        perceptual_roughness: 0.1,
        metallic: 0.5,
        ..default()
    });
    let roof_mat = mat(&mut mats, Color::srgb(0.3, 0.3, 0.32), 0.9);

    // Ground: one big collider, grass outside the city, asphalt over the road area.
    commands.spawn((
        Name::new("Ground"),
        RigidBody::Static,
        Collider::cuboid(span + 800.0, 1.0, span + 800.0),
        Friction::new(0.9),
        Transform::from_translation(center - Vec3::Y * 0.5),
        Mesh3d(meshes.add(Cuboid::new(span + 800.0, 1.0, span + 800.0))),
        MeshMaterial3d(grass),
    ));
    let asphalt_size = span + ROAD_HALF_WIDTH * 2.0 + 6.0;
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(asphalt_size, asphalt_size))),
        MeshMaterial3d(asphalt),
        Transform::from_translation(center + Vec3::Y * 0.005),
    ));

    // Lane markings: dashed centerlines on every road segment.
    let dash = meshes.add(Cuboid::new(0.15, 0.01, 3.0));
    for line in 0..=GRID {
        for seg in 0..GRID {
            let a = seg as f32 * BLOCK + ROAD_HALF_WIDTH + 2.0;
            let b = (seg + 1) as f32 * BLOCK - ROAD_HALF_WIDTH - 2.0;
            let mut s = a + 1.5;
            while s < b {
                let c = line as f32 * BLOCK;
                // along Z
                commands.spawn((
                    Mesh3d(dash.clone()),
                    MeshMaterial3d(line_white.clone()), NotShadowCaster,
                    Transform::from_xyz(c, 0.012, s),
                ));
                // along X
                commands.spawn((
                    Mesh3d(dash.clone()),
                    MeshMaterial3d(line_white.clone()), NotShadowCaster,
                    Transform::from_xyz(s, 0.012, c)
                        .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
                ));
                s += 7.0;
            }
        }
    }

    // Stop lines before each intersection (both directions, right lane).
    let stop_line = meshes.add(Cuboid::new(ROAD_HALF_WIDTH - 0.3, 0.01, 0.4));
    for i in 0..=GRID {
        for j in 0..=GRID {
            let (x, z) = (i as f32 * BLOCK, j as f32 * BLOCK);
            let o = ROAD_HALF_WIDTH + 1.0;
            let h = (ROAD_HALF_WIDTH - 0.3) * 0.5;
            for (pos, rot) in [
                (Vec3::new(x + h, 0.012, z + o), 0.0),
                (Vec3::new(x - h, 0.012, z - o), 0.0),
                (Vec3::new(x - o, 0.012, z + h), std::f32::consts::FRAC_PI_2),
                (Vec3::new(x + o, 0.012, z - h), std::f32::consts::FRAC_PI_2),
            ] {
                commands.spawn((
                    Mesh3d(stop_line.clone()),
                    MeshMaterial3d(line_white.clone()), NotShadowCaster,
                    Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(rot)),
                ));
            }
        }
    }

    // Blocks.
    let mut rng = Rng::new(42);
    let block_inner = BLOCK - ROAD_HALF_WIDTH * 2.0;
    let unit_cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let pole_mesh = meshes.add(Cylinder::new(0.09, 6.5));
    let arm_mesh = meshes.add(Cuboid::new(0.08, 0.08, 1.6));
    let lamp_mesh = meshes.add(Cuboid::new(0.35, 0.12, 0.6));
    let trunk_mesh = meshes.add(Cylinder::new(0.18, 2.4));
    let crown_mesh = meshes.add(Sphere::new(1.8));

    for bi in 0..GRID {
        for bj in 0..GRID {
            let cx = bi as f32 * BLOCK + BLOCK * 0.5;
            let cz = bj as f32 * BLOCK + BLOCK * 0.5;
            let is_park = (bi == 2 && bj == 3) || (bi == 4 && bj == 1);

            // Raised sidewalk slab = curb, with chamfered (cut) corners so a 12 m bus
            // can turn without clipping. Built from a cross of two slabs plus one
            // 45°-rotated square per corner.
            let slab_mat = if is_park { grass_block(&mut mats) } else { sidewalk.clone() };
            let ch = CURB_CHAMFER;
            let parts = [
                (Vec3::new(block_inner, CURB_HEIGHT, block_inner - 2.0 * ch), Vec3::ZERO, 0.0),
                (Vec3::new(block_inner - 2.0 * ch, CURB_HEIGHT, block_inner), Vec3::ZERO, 0.0),
            ]
            .into_iter()
            .chain([(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(sx, sz)| {
                let half = block_inner * 0.5 - ch;
                (
                    Vec3::new(ch * std::f32::consts::SQRT_2, CURB_HEIGHT, ch * std::f32::consts::SQRT_2),
                    Vec3::new(sx * half, 0.0, sz * half),
                    std::f32::consts::FRAC_PI_4,
                )
            }));
            for (size, offset, yaw) in parts {
                commands.spawn((
                    Curb,
                    RigidBody::Static,
                    Collider::cuboid(1.0, 1.0, 1.0),
                    Friction::new(0.8),
                    Mesh3d(unit_cube.clone()),
                    MeshMaterial3d(slab_mat.clone()),
                    Transform::from_xyz(cx + offset.x, CURB_HEIGHT * 0.5, cz + offset.z)
                        .with_rotation(Quat::from_rotation_y(yaw))
                        .with_scale(size),
                ));
            }

            // Street lamps along the block edges (kept clear of the corners), facing the road.
            let c = block_inner * 0.5 - 0.8;
            for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let base = Vec3::new(cx + sx * c, CURB_HEIGHT, cz + sz * 15.0);
                commands.spawn((
                    RigidBody::Static,
                    Collider::cylinder(0.09, 6.5),
                    Mesh3d(pole_mesh.clone()),
                    MeshMaterial3d(pole.clone()),
                    Transform::from_translation(base + Vec3::Y * 3.25),
                ));
                let out = Vec3::new(sx, 0.0, 0.0) * 0.8;
                commands.spawn((
                    Mesh3d(arm_mesh.clone()),
                    MeshMaterial3d(pole.clone()),
                    Transform::from_translation(base + Vec3::Y * 6.4 + out)
                        .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
                ));
                commands.spawn((
                    Mesh3d(lamp_mesh.clone()),
                    MeshMaterial3d(lamp.clone()), NotShadowCaster,
                    Transform::from_translation(base + Vec3::Y * 6.35 + out * 2.0)
                        .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
                ));
            }

            if is_park {
                for _ in 0..14 {
                    let p = Vec3::new(
                        cx + rng.range(-24.0, 24.0),
                        CURB_HEIGHT,
                        cz + rng.range(-24.0, 24.0),
                    );
                    let s = rng.range(0.8, 1.3);
                    commands.spawn((
                        RigidBody::Static,
                        Collider::cylinder(0.18, 2.4), // scaled by transform
                        Mesh3d(trunk_mesh.clone()),
                        MeshMaterial3d(trunk.clone()),
                        Transform::from_translation(p + Vec3::Y * 1.2 * s).with_scale(Vec3::splat(s)),
                    ));
                    commands.spawn((
                        Mesh3d(crown_mesh.clone()),
                        MeshMaterial3d(leaves.clone()),
                        Transform::from_translation(p + Vec3::Y * 3.6 * s).with_scale(Vec3::splat(s)),
                    ));
                }
                continue;
            }

            // Buildings on a 2x2 lot grid with a sidewalk margin.
            let margin = 5.0;
            let lot = (block_inner - margin * 2.0) / 2.0;
            for lx in 0..2 {
                for lz in 0..2 {
                    let w = rng.range(lot * 0.75, lot * 0.95);
                    let d = rng.range(lot * 0.75, lot * 0.95);
                    let h = rng.range(9.0, 42.0) * if rng.f32() < 0.15 { 1.6 } else { 1.0 };
                    let px = cx - block_inner * 0.5 + margin + lot * (lx as f32 + 0.5);
                    let pz = cz - block_inner * 0.5 + margin + lot * (lz as f32 + 0.5);
                    let m = building_mats[(rng.next_u32() as usize) % building_mats.len()].clone();
                    let base_y = CURB_HEIGHT;
                    commands.spawn((
                        RigidBody::Static,
                        // unit collider: the transform scale sizes it (avian scales colliders)
                        Collider::cuboid(1.0, 1.0, 1.0),
                        Mesh3d(unit_cube.clone()),
                        MeshMaterial3d(m),
                        Transform::from_xyz(px, base_y + h * 0.5, pz).with_scale(Vec3::new(w, h, d)),
                    ));
                    // Window bands: thin dark slabs slightly larger than the building.
                    let floors = (h / 3.5) as i32;
                    for f in 1..floors {
                        let y = base_y + f as f32 * 3.5 - 1.0;
                        commands.spawn((
                            Mesh3d(unit_cube.clone()),
                            MeshMaterial3d(window_mat.clone()), NotShadowCaster,
                            Transform::from_xyz(px, y, pz).with_scale(Vec3::new(w + 0.06, 1.3, d * 0.86)),
                        ));
                        commands.spawn((
                            Mesh3d(unit_cube.clone()),
                            MeshMaterial3d(window_mat.clone()), NotShadowCaster,
                            Transform::from_xyz(px, y, pz).with_scale(Vec3::new(w * 0.86, 1.3, d + 0.06)),
                        ));
                    }
                    // Rooftop unit
                    commands.spawn((
                        Mesh3d(unit_cube.clone()),
                        MeshMaterial3d(roof_mat.clone()), NotShadowCaster,
                        Transform::from_xyz(px + w * 0.15, base_y + h + 1.0, pz - d * 0.1)
                            .with_scale(Vec3::new(w * 0.3, 2.0, d * 0.3)),
                    ));
                }
            }
        }
    }
}

fn grass_block(mats: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: Color::srgb(0.33, 0.52, 0.25),
        perceptual_roughness: 0.95,
        ..default()
    })
}
