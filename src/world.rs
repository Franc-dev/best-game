//! Procedural grid city: roads with lane markings, raised sidewalks (curbs you can
//! feel), buildings, parks, street lamps, sun light, crosswalks, traffic lights,
//! bollards, benches, awnings, cornices, fountains and flower beds.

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
/// Size of the 45 deg cut on each sidewalk corner.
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

/// Marks the ground/road collider (bottoming out suspension is not a crash).
#[derive(Component)]
pub struct Ground;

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
    // Primary sun (warm afternoon)
    commands.spawn((
        DirectionalLight {
            illuminance: 14_000.0,
            shadow_maps_enabled: true,
            color: Color::srgb(1.0, 0.96, 0.88),
            ..default()
        },
        Transform::from_xyz(0.0, 0.0, 0.0).looking_to(Vec3::new(-0.45, -0.8, -0.35), Vec3::Y),
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            maximum_distance: 280.0,
            first_cascade_far_bound: 25.0,
            ..default()
        }
        .build(),
    ));
    // Soft ambient fill from above (sky bounce)
    commands.spawn((
        DirectionalLight {
            illuminance: 2_200.0,
            shadow_maps_enabled: false,
            color: Color::srgb(0.72, 0.80, 0.95),
            ..default()
        },
        Transform::from_xyz(0.0, 0.0, 0.0).looking_to(Vec3::new(0.3, -1.0, 0.1), Vec3::Y),
    ));
}

#[allow(clippy::too_many_lines)]
fn spawn_city(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let span = GRID as f32 * BLOCK;
    let center = Vec3::new(span * 0.5, 0.0, span * 0.5);

    // Material helpers
    let mat = |mats: &mut Assets<StandardMaterial>, c: Color, rough: f32| {
        mats.add(StandardMaterial { base_color: c, perceptual_roughness: rough, ..default() })
    };
    let mat_m = |mats: &mut Assets<StandardMaterial>, c: Color, rough: f32, metal: f32| {
        mats.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: rough,
            metallic: metal,
            ..default()
        })
    };

    // --- Base materials ---
    let grass        = mat(&mut mats, Color::srgb(0.28, 0.44, 0.20), 0.95);
    let asphalt      = mat(&mut mats, Color::srgb(0.15, 0.15, 0.17), 0.92);
    let sidewalk     = mat(&mut mats, Color::srgb(0.60, 0.59, 0.56), 0.85);
    let line_white   = mat(&mut mats, Color::srgb(0.93, 0.93, 0.91), 0.55);
    let line_yellow  = mat(&mut mats, Color::srgb(0.98, 0.82, 0.08), 0.55);
    let pole         = mat_m(&mut mats, Color::srgb(0.22, 0.24, 0.28), 0.45, 0.6);
    let lamp         = mats.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.95, 0.8),
        emissive: LinearRgba::rgb(5.0, 4.5, 3.4),
        ..default()
    });
    let trunk        = mat(&mut mats, Color::srgb(0.33, 0.22, 0.13), 0.92);
    let leaves_a     = mat(&mut mats, Color::srgb(0.18, 0.40, 0.16), 0.90);
    let leaves_b     = mat(&mut mats, Color::srgb(0.22, 0.46, 0.14), 0.90);

    // Building palette
    let building_mats: Vec<Handle<StandardMaterial>> = [
        (0.74, 0.70, 0.64), (0.56, 0.60, 0.65),
        (0.80, 0.76, 0.68), (0.64, 0.46, 0.38),
        (0.46, 0.52, 0.57), (0.84, 0.82, 0.78),
        (0.60, 0.64, 0.58), (0.42, 0.44, 0.48),
    ]
    .iter()
    .map(|&(r, g, b)| mat_m(&mut mats, Color::srgb(r, g, b), 0.78, 0.04))
    .collect();

    let window_mat   = mats.add(StandardMaterial {
        base_color: Color::srgb(0.13, 0.19, 0.28),
        perceptual_roughness: 0.08,
        metallic: 0.6,
        reflectance: 0.9,
        ..default()
    });
    let window_lit   = mats.add(StandardMaterial {
        base_color: Color::srgb(0.90, 0.85, 0.65),
        emissive: LinearRgba::rgb(0.6, 0.55, 0.3),
        perceptual_roughness: 0.1,
        ..default()
    });
    let roof_mat     = mat(&mut mats, Color::srgb(0.28, 0.28, 0.30), 0.92);
    let cornice_mat  = mat_m(&mut mats, Color::srgb(0.82, 0.80, 0.76), 0.6, 0.0);
    let store_mat    = mat_m(&mut mats, Color::srgb(0.08, 0.08, 0.10), 0.5, 0.3);
    let awning_mats  = [
        mat(&mut mats, Color::srgb(0.72, 0.15, 0.12), 0.85),
        mat(&mut mats, Color::srgb(0.14, 0.28, 0.65), 0.85),
        mat(&mut mats, Color::srgb(0.18, 0.52, 0.22), 0.85),
        mat(&mut mats, Color::srgb(0.70, 0.52, 0.12), 0.85),
    ];
    let bench_mat    = mat_m(&mut mats, Color::srgb(0.52, 0.36, 0.20), 0.8, 0.0);
    let bench_leg_m  = mat_m(&mut mats, Color::srgb(0.28, 0.30, 0.34), 0.4, 0.7);
    let bollard_mat  = mat_m(&mut mats, Color::srgb(0.22, 0.24, 0.28), 0.3, 0.7);
    let trash_mat    = mat(&mut mats, Color::srgb(0.32, 0.38, 0.30), 0.8);

    // Traffic light materials
    let tl_body      = mat(&mut mats, Color::srgb(0.08, 0.08, 0.10), 0.6);
    let tl_red       = mats.add(StandardMaterial {
        base_color: Color::srgb(0.9, 0.08, 0.05),
        emissive: LinearRgba::rgb(0.3, 0.02, 0.01),
        ..default()
    });
    let tl_amber     = mats.add(StandardMaterial {
        base_color: Color::srgb(0.9, 0.55, 0.05),
        emissive: LinearRgba::rgb(0.2, 0.1, 0.01),
        ..default()
    });
    let tl_green     = mats.add(StandardMaterial {
        base_color: Color::srgb(0.1, 0.9, 0.2),
        emissive: LinearRgba::rgb(0.1, 0.8, 0.15),
        ..default()
    });

    // Park materials
    let park_path    = mat(&mut mats, Color::srgb(0.70, 0.66, 0.60), 0.90);
    let fountain_m   = mat_m(&mut mats, Color::srgb(0.65, 0.68, 0.72), 0.5, 0.15);
    let water_mat    = mats.add(StandardMaterial {
        base_color: Color::srgba(0.25, 0.60, 0.85, 0.75),
        emissive: LinearRgba::rgb(0.1, 0.4, 0.7),
        perceptual_roughness: 0.05,
        metallic: 0.2,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let flower_mats  = [
        mat(&mut mats, Color::srgb(0.95, 0.30, 0.55), 0.85),
        mat(&mut mats, Color::srgb(0.98, 0.72, 0.15), 0.85),
        mat(&mut mats, Color::srgb(0.85, 0.20, 0.20), 0.85),
        mat(&mut mats, Color::srgb(0.75, 0.45, 0.85), 0.85),
    ];

    // -------------------------------------------------------------------------
    // Ground plane + road surface
    // -------------------------------------------------------------------------
    commands.spawn((
        Name::new("Ground"),
        Ground,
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

    // -------------------------------------------------------------------------
    // Lane markings: dashed centrelines
    // -------------------------------------------------------------------------
    let dash = meshes.add(Cuboid::new(0.14, 0.01, 2.8));
    for line in 0..=GRID {
        for seg in 0..GRID {
            let a = seg as f32 * BLOCK + ROAD_HALF_WIDTH + 2.0;
            let b = (seg + 1) as f32 * BLOCK - ROAD_HALF_WIDTH - 2.0;
            let mut s = a + 1.5;
            while s < b {
                let c = line as f32 * BLOCK;
                commands.spawn((Mesh3d(dash.clone()), MeshMaterial3d(line_white.clone()), NotShadowCaster,
                    Transform::from_xyz(c, 0.012, s)));
                commands.spawn((Mesh3d(dash.clone()), MeshMaterial3d(line_white.clone()), NotShadowCaster,
                    Transform::from_xyz(s, 0.012, c).with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2))));
                s += 7.0;
            }
        }
    }

    // Edge / kerb lines
    let edge_mesh = meshes.add(Cuboid::new(0.14, 0.01, BLOCK - ROAD_HALF_WIDTH * 2.0 - 0.5));
    for line in 0..=GRID {
        for seg in 0..GRID {
            let mid = (seg as f32 + 0.5) * BLOCK;
            let c   = line as f32 * BLOCK;
            for side in [-1.0f32, 1.0] {
                let off = side * (ROAD_HALF_WIDTH - 0.3);
                commands.spawn((Mesh3d(edge_mesh.clone()), MeshMaterial3d(line_white.clone()), NotShadowCaster,
                    Transform::from_xyz(c + off, 0.013, mid)));
                commands.spawn((Mesh3d(edge_mesh.clone()), MeshMaterial3d(line_white.clone()), NotShadowCaster,
                    Transform::from_xyz(mid, 0.013, c + off).with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2))));
            }
        }
    }

    // -------------------------------------------------------------------------
    // Intersections: stop lines, crosswalk stripes, yellow box
    // -------------------------------------------------------------------------
    let stop_line     = meshes.add(Cuboid::new(ROAD_HALF_WIDTH - 0.3, 0.01, 0.4));
    let xw_z          = meshes.add(Cuboid::new(0.55, 0.01, 2.8));  // stripe along Z
    let xw_x          = meshes.add(Cuboid::new(2.8, 0.01, 0.55));  // stripe along X
    let ybox_h        = meshes.add(Cuboid::new(0.14, 0.01, ROAD_HALF_WIDTH * 1.9));
    let ybox_v        = meshes.add(Cuboid::new(ROAD_HALF_WIDTH * 1.9, 0.01, 0.14));

    for i in 0..=GRID {
        for j in 0..=GRID {
            let (x, z) = (i as f32 * BLOCK, j as f32 * BLOCK);
            let o  = ROAD_HALF_WIDTH + 1.0;
            let hh = (ROAD_HALF_WIDTH - 0.3) * 0.5;

            // Stop lines
            for (pos, rot) in [
                (Vec3::new(x + hh, 0.012, z + o), 0.0f32),
                (Vec3::new(x - hh, 0.012, z - o), 0.0),
                (Vec3::new(x - o,  0.012, z + hh), std::f32::consts::FRAC_PI_2),
                (Vec3::new(x + o,  0.012, z - hh), std::f32::consts::FRAC_PI_2),
            ] {
                commands.spawn((Mesh3d(stop_line.clone()), MeshMaterial3d(line_white.clone()), NotShadowCaster,
                    Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(rot))));
            }

            // Zebra crosswalks (6 stripes per approach, 4 approaches)
            let xw_start = ROAD_HALF_WIDTH + 1.6;
            for s in 0..6 {
                let off = xw_start + s as f32 * 0.95;
                // ±X approaches (stripes run along Z)
                commands.spawn((Mesh3d(xw_z.clone()), MeshMaterial3d(line_white.clone()), NotShadowCaster, Transform::from_xyz(x + off, 0.013, z)));
                commands.spawn((Mesh3d(xw_z.clone()), MeshMaterial3d(line_white.clone()), NotShadowCaster, Transform::from_xyz(x - off, 0.013, z)));
                // ±Z approaches (stripes run along X)
                commands.spawn((Mesh3d(xw_x.clone()), MeshMaterial3d(line_white.clone()), NotShadowCaster, Transform::from_xyz(x, 0.013, z + off)));
                commands.spawn((Mesh3d(xw_x.clone()), MeshMaterial3d(line_white.clone()), NotShadowCaster, Transform::from_xyz(x, 0.013, z - off)));
            }

            // Yellow junction box
            for side in [-1.0f32, 1.0] {
                commands.spawn((Mesh3d(ybox_h.clone()), MeshMaterial3d(line_yellow.clone()), NotShadowCaster,
                    Transform::from_xyz(x + side * (ROAD_HALF_WIDTH - 0.15), 0.013, z)));
                commands.spawn((Mesh3d(ybox_v.clone()), MeshMaterial3d(line_yellow.clone()), NotShadowCaster,
                    Transform::from_xyz(x, 0.013, z + side * (ROAD_HALF_WIDTH - 0.15))));
            }
        }
    }

    // -------------------------------------------------------------------------
    // Traffic lights at every intersection corner (standing on the chamfered sidewalk)
    // -------------------------------------------------------------------------
    let tl_pole_m  = meshes.add(Cylinder::new(0.055, 5.5));
    let tl_head_m  = meshes.add(Cuboid::new(0.32, 0.9, 0.22));
    let tl_light_m = meshes.add(Sphere::new(0.085));
    let tl_arm_m   = meshes.add(Cuboid::new(0.055, 0.055, 2.6));

    for i in 0..=GRID {
        for j in 0..=GRID {
            let (x, z) = (i as f32 * BLOCK, j as f32 * BLOCK);
            for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                // Place pole on the chamfered sidewalk corner (10.5 m from intersection center,
                // which is 25.5 m from block center -> 25.5 + 25.5 = 51.0 < 53.0 chamfer edge).
                let base = Vec3::new(x + sx * 10.5, CURB_HEIGHT, z + sz * 10.5);
                // Pole
                commands.spawn((RigidBody::Static, Collider::cylinder(0.055, 5.5),
                    Mesh3d(tl_pole_m.clone()), MeshMaterial3d(pole.clone()),
                    Transform::from_translation(base + Vec3::Y * 2.75)));
                // Arm reaching out toward the road
                let arm_off = Vec3::new(-sx * 1.3, 0.0, 0.0);
                commands.spawn((Mesh3d(tl_arm_m.clone()), MeshMaterial3d(pole.clone()),
                    Transform::from_translation(base + Vec3::Y * 5.4 + arm_off)
                        .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2))));
                // Head
                let head_pos = base + Vec3::Y * 5.0 + arm_off * 1.9;
                commands.spawn((Mesh3d(tl_head_m.clone()), MeshMaterial3d(tl_body.clone()), Transform::from_translation(head_pos)));
                // Lights
                for (k, lm) in [tl_red.clone(), tl_amber.clone(), tl_green.clone()].into_iter().enumerate() {
                    commands.spawn((Mesh3d(tl_light_m.clone()), MeshMaterial3d(lm), NotShadowCaster,
                        Transform::from_translation(head_pos + Vec3::Y * (0.28 - k as f32 * 0.28))));
                }
            }
        }
    }

    // -------------------------------------------------------------------------
    // Blocks
    // -------------------------------------------------------------------------
    let mut rng = Rng::new(42);
    let block_inner = BLOCK - ROAD_HALF_WIDTH * 2.0;

    // Shared mesh handles
    let unit_cube    = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let pole_mesh    = meshes.add(Cylinder::new(0.09, 7.0));
    let arm_mesh     = meshes.add(Cuboid::new(0.08, 0.08, 1.8));
    let lamp_mesh    = meshes.add(Cuboid::new(0.4, 0.14, 0.65));
    let trunk_mesh   = meshes.add(Cylinder::new(0.18, 2.4));
    let crown_lg     = meshes.add(Sphere::new(1.8));
    let crown_sm     = meshes.add(Sphere::new(1.4));
    let bench_seat   = meshes.add(Cuboid::new(1.8, 0.07, 0.42));
    let bench_back   = meshes.add(Cuboid::new(1.8, 0.4, 0.06));
    let bench_leg    = meshes.add(Cuboid::new(0.07, 0.42, 0.42));
    let bollard      = meshes.add(Cylinder::new(0.09, 0.9));
    let trash_body   = meshes.add(Cylinder::new(0.18, 0.7));
    let trash_lid    = meshes.add(Cylinder::new(0.20, 0.08));

    for bi in 0..GRID {
        for bj in 0..GRID {
            let cx = bi as f32 * BLOCK + BLOCK * 0.5;
            let cz = bj as f32 * BLOCK + BLOCK * 0.5;
            let is_park = (bi == 2 && bj == 3) || (bi == 4 && bj == 1);

            // --- Raised sidewalk slab with chamfered corners ---
            let slab_m = if is_park { grass_block(&mut mats) } else { sidewalk.clone() };
            let ch = CURB_CHAMFER;
            let curb_parts = [
                (Vec3::new(block_inner, CURB_HEIGHT, block_inner - 2.0 * ch), Vec3::ZERO, 0.0f32),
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
            for (size, offset, yaw) in curb_parts {
                commands.spawn((
                    Curb, RigidBody::Static, Collider::cuboid(1.0, 1.0, 1.0), Friction::new(0.8),
                    Mesh3d(unit_cube.clone()), MeshMaterial3d(slab_m.clone()),
                    Transform::from_xyz(cx + offset.x, CURB_HEIGHT * 0.5, cz + offset.z)
                        .with_rotation(Quat::from_rotation_y(yaw))
                        .with_scale(size),
                ));
            }

            // --- Street lamps (taller with outreach arm) ---
            let lc = block_inner * 0.5 - 0.8;
            for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let base = Vec3::new(cx + sx * lc, CURB_HEIGHT, cz + sz * 15.0);
                commands.spawn((RigidBody::Static, Collider::cylinder(0.09, 7.0),
                    Mesh3d(pole_mesh.clone()), MeshMaterial3d(pole.clone()),
                    Transform::from_translation(base + Vec3::Y * 3.5)));
                let out = Vec3::new(sx, 0.0, 0.0) * 0.9;
                commands.spawn((Mesh3d(arm_mesh.clone()), MeshMaterial3d(pole.clone()),
                    Transform::from_translation(base + Vec3::Y * 6.9 + out)
                        .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2))));
                commands.spawn((Mesh3d(lamp_mesh.clone()), MeshMaterial3d(lamp.clone()), NotShadowCaster,
                    Transform::from_translation(base + Vec3::Y * 6.8 + out * 2.1)
                        .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2))));
            }

            // --- Bollards safely inside the chamfered sidewalk corners ---
            // Chamfer line is |x| + |z| = block_inner - CURB_CHAMFER = 53.0; 25.5 + 25.5 = 51.0.
            let bc = block_inner * 0.5 - 4.5;
            for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                for (dx, dz) in [(0.0f32, 0.0f32), (-1.4, 1.4), (1.4, -1.4)] {
                    commands.spawn((RigidBody::Static, Collider::cylinder(0.09, 0.9),
                        Mesh3d(bollard.clone()), MeshMaterial3d(bollard_mat.clone()),
                        Transform::from_xyz(cx + sx * (bc + dx), CURB_HEIGHT + 0.45, cz + sz * (bc + dz))));
                }
            }

            // --- Benches + trash cans on street blocks ---
            if !is_park {
                // Benches: two per road-facing side
                for &(face_x, face_z, yaw) in &[
                    (1i32, 0i32, 0.0f32),
                    (-1,   0,   0.0),
                    (0,    1,   std::f32::consts::FRAC_PI_2),
                    (0,   -1,   std::f32::consts::FRAC_PI_2),
                ] {
                    for k in 0..2 {
                        let along = -8.0 + k as f32 * 18.0;
                        let bpos = Vec3::new(
                            cx + face_x as f32 * (block_inner * 0.5 - 2.5)
                                + (1 - face_x.abs()) as f32 * along,
                            CURB_HEIGHT + 0.21,
                            cz + face_z as f32 * (block_inner * 0.5 - 2.5)
                                + (1 - face_z.abs()) as f32 * along,
                        );
                        let brot = Quat::from_rotation_y(yaw);
                        commands.spawn((Mesh3d(bench_seat.clone()), MeshMaterial3d(bench_mat.clone()),
                            Transform::from_translation(bpos).with_rotation(brot)));
                        commands.spawn((Mesh3d(bench_back.clone()), MeshMaterial3d(bench_mat.clone()),
                            Transform::from_translation(bpos + brot * Vec3::new(0.0, 0.25, 0.22)).with_rotation(brot)));
                        for lx in [-0.65f32, 0.65] {
                            commands.spawn((Mesh3d(bench_leg.clone()), MeshMaterial3d(bench_leg_m.clone()),
                                Transform::from_translation(bpos + brot * Vec3::new(lx, -0.21, 0.0)).with_rotation(brot)));
                        }
                    }
                }
                // Trash cans at corner of each face
                for (fx, fz) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                    let tp = Vec3::new(
                        cx + fx as f32 * (block_inner * 0.5 - 1.5),
                        CURB_HEIGHT + 0.35,
                        cz + fz as f32 * (block_inner * 0.5 - 1.5),
                    );
                    commands.spawn((Mesh3d(trash_body.clone()), MeshMaterial3d(trash_mat.clone()), Transform::from_translation(tp)));
                    commands.spawn((Mesh3d(trash_lid.clone()), MeshMaterial3d(bench_leg_m.clone()), Transform::from_translation(tp + Vec3::Y * 0.39)));
                }
            }

            // ---- Parks --------------------------------------------------------
            if is_park {
                // Trees (mix of two crown styles)
                for _ in 0..14 {
                    let p = Vec3::new(cx + rng.range(-24.0, 24.0), CURB_HEIGHT, cz + rng.range(-24.0, 24.0));
                    let s = rng.range(0.9, 1.4);
                    let big = rng.f32() < 0.6;
                    commands.spawn((RigidBody::Static, Collider::cylinder(0.18, 2.4),
                        Mesh3d(trunk_mesh.clone()), MeshMaterial3d(trunk.clone()),
                        Transform::from_translation(p + Vec3::Y * 1.2 * s).with_scale(Vec3::splat(s))));
                    commands.spawn((
                        Mesh3d(if big { crown_lg.clone() } else { crown_sm.clone() }),
                        MeshMaterial3d(if big { leaves_a.clone() } else { leaves_b.clone() }),
                        Transform::from_translation(p + Vec3::Y * 3.6 * s).with_scale(Vec3::splat(s))));
                }
                // Paved cross path
                let ph = meshes.add(Cuboid::new(block_inner - 4.0, 0.03, 3.5));
                let pv = meshes.add(Cuboid::new(3.5, 0.03, block_inner - 4.0));
                commands.spawn((Mesh3d(ph), MeshMaterial3d(park_path.clone()), Transform::from_xyz(cx, CURB_HEIGHT + 0.015, cz)));
                commands.spawn((Mesh3d(pv), MeshMaterial3d(park_path.clone()), Transform::from_xyz(cx, CURB_HEIGHT + 0.015, cz)));

                // Fountain
                commands.spawn((Mesh3d(meshes.add(Cylinder::new(3.0, 0.5))), MeshMaterial3d(fountain_m.clone()),
                    Transform::from_xyz(cx, CURB_HEIGHT + 0.25, cz)));
                commands.spawn((Mesh3d(meshes.add(Cylinder::new(3.1, 0.12))), MeshMaterial3d(fountain_m.clone()),
                    Transform::from_xyz(cx, CURB_HEIGHT + 0.56, cz)));
                commands.spawn((Mesh3d(meshes.add(Cylinder::new(0.4, 1.4))), MeshMaterial3d(fountain_m.clone()),
                    Transform::from_xyz(cx, CURB_HEIGHT + 1.2, cz)));
                commands.spawn((Mesh3d(meshes.add(Cylinder::new(2.6, 0.06))), MeshMaterial3d(water_mat.clone()), NotShadowCaster,
                    Transform::from_xyz(cx, CURB_HEIGHT + 0.52, cz)));

                // Flower beds
                for (k, (fbx, fbz)) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)].iter().enumerate() {
                    commands.spawn((Mesh3d(meshes.add(Cuboid::new(3.0, 0.22, 1.2))),
                        MeshMaterial3d(flower_mats[k % flower_mats.len()].clone()),
                        Transform::from_xyz(cx + fbx * 7.0, CURB_HEIGHT + 0.11, cz + fbz * 7.0)));
                }

                // Benches around fountain
                for (k, angle) in [0.0f32, std::f32::consts::FRAC_PI_2, std::f32::consts::PI, std::f32::consts::FRAC_PI_2 * 3.0].iter().enumerate() {
                    let _ = k;
                    let bx = cx + angle.cos() * 5.5;
                    let bz = cz + angle.sin() * 5.5;
                    let brot = Quat::from_rotation_y(*angle + std::f32::consts::FRAC_PI_2);
                    let bpos = Vec3::new(bx, CURB_HEIGHT + 0.21, bz);
                    commands.spawn((Mesh3d(bench_seat.clone()), MeshMaterial3d(bench_mat.clone()), Transform::from_translation(bpos).with_rotation(brot)));
                    commands.spawn((Mesh3d(bench_back.clone()), MeshMaterial3d(bench_mat.clone()),
                        Transform::from_translation(bpos + brot * Vec3::new(0.0, 0.25, 0.22)).with_rotation(brot)));
                    for lx in [-0.65f32, 0.65] {
                        commands.spawn((Mesh3d(bench_leg.clone()), MeshMaterial3d(bench_leg_m.clone()),
                            Transform::from_translation(bpos + brot * Vec3::new(lx, -0.21, 0.0)).with_rotation(brot)));
                    }
                }
                continue; // skip buildings for parks
            }

            // ---- Buildings on a 2x2 lot grid ----------------------------------
            let margin = 5.0;
            let lot = (block_inner - margin * 2.0) / 2.0;
            for lx in 0..2 {
                for lz in 0..2 {
                    let w = rng.range(lot * 0.75, lot * 0.95);
                    let d = rng.range(lot * 0.75, lot * 0.95);
                    let h = rng.range(10.0, 48.0) * if rng.f32() < 0.15 { 1.6 } else { 1.0 };
                    let px = cx - block_inner * 0.5 + margin + lot * (lx as f32 + 0.5);
                    let pz = cz - block_inner * 0.5 + margin + lot * (lz as f32 + 0.5);
                    let bm = building_mats[(rng.next_u32() as usize) % building_mats.len()].clone();
                    let base_y = CURB_HEIGHT;

                    // Main body
                    commands.spawn((RigidBody::Static, Collider::cuboid(1.0, 1.0, 1.0),
                        Mesh3d(unit_cube.clone()), MeshMaterial3d(bm),
                        Transform::from_xyz(px, base_y + h * 0.5, pz).with_scale(Vec3::new(w, h, d))));

                    // Window bands (lit/unlit variation)
                    let floors = (h / 3.5) as i32;
                    for f in 1..floors {
                        let y = base_y + f as f32 * 3.5 - 1.0;
                        let wm = if rng.f32() < 0.3 { window_lit.clone() } else { window_mat.clone() };
                        commands.spawn((Mesh3d(unit_cube.clone()), MeshMaterial3d(wm.clone()), NotShadowCaster,
                            Transform::from_xyz(px, y, pz).with_scale(Vec3::new(w + 0.06, 1.3, d * 0.86))));
                        commands.spawn((Mesh3d(unit_cube.clone()), MeshMaterial3d(wm), NotShadowCaster,
                            Transform::from_xyz(px, y, pz).with_scale(Vec3::new(w * 0.86, 1.3, d + 0.06))));
                    }

                    // Cornice ledge
                    commands.spawn((Mesh3d(unit_cube.clone()), MeshMaterial3d(cornice_mat.clone()), NotShadowCaster,
                        Transform::from_xyz(px, base_y + h + 0.15, pz).with_scale(Vec3::new(w + 0.5, 0.3, d + 0.5))));

                    // Rooftop AC units
                    commands.spawn((Mesh3d(unit_cube.clone()), MeshMaterial3d(roof_mat.clone()), NotShadowCaster,
                        Transform::from_xyz(px + w * 0.15, base_y + h + 1.0, pz - d * 0.1).with_scale(Vec3::new(w * 0.3, 2.0, d * 0.3))));
                    commands.spawn((Mesh3d(unit_cube.clone()), MeshMaterial3d(roof_mat.clone()), NotShadowCaster,
                        Transform::from_xyz(px - w * 0.2, base_y + h + 0.7, pz + d * 0.2).with_scale(Vec3::new(w * 0.18, 1.3, d * 0.18))));

                    // Ground floor storefront + awning (60 % of buildings)
                    if rng.f32() < 0.6 {
                        commands.spawn((Mesh3d(unit_cube.clone()), MeshMaterial3d(store_mat.clone()), NotShadowCaster,
                            Transform::from_xyz(px, base_y + 1.6, pz).with_scale(Vec3::new(w + 0.08, 2.8, d + 0.08))));
                        let am = awning_mats[(rng.next_u32() as usize) % awning_mats.len()].clone();
                        commands.spawn((Mesh3d(unit_cube.clone()), MeshMaterial3d(am), NotShadowCaster,
                            Transform::from_xyz(px, base_y + 2.9, pz).with_scale(Vec3::new(w + 0.5, 0.18, 1.1))));
                    }
                }
            }
        }
    }
}

fn grass_block(mats: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: Color::srgb(0.30, 0.50, 0.23),
        perceptual_roughness: 0.95,
        ..default()
    })
}
