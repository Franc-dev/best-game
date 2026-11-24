//! People: jointed human figures built from primitives (head, hair, torso, arms,
//! legs) with randomized skin, clothing, height and build, plus a walk cycle
//! driven by how fast each person actually moves. Also spawns pedestrians who
//! stroll around the city sidewalks.

use crate::world::{BLOCK, CURB_HEIGHT, GRID, ROAD_HALF_WIDTH, Rng};
use bevy::prelude::*;
use std::f32::consts::TAU;

pub struct PeoplePlugin;

impl Plugin for PeoplePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (setup_people_assets, spawn_pedestrians).chain())
            .add_systems(Update, (walk_pedestrians, animate_walkers).chain());
    }
}

#[derive(Resource)]
pub struct PeopleAssets {
    head: Handle<Mesh>,
    hair: Handle<Mesh>,
    torso: Handle<Mesh>,
    hips: Handle<Mesh>,
    leg: Handle<Mesh>,
    arm: Handle<Mesh>,
    shoe: Handle<Mesh>,
    bag: Handle<Mesh>,
    skin: Vec<Handle<StandardMaterial>>,
    hair_mats: Vec<Handle<StandardMaterial>>,
    tops: Vec<Handle<StandardMaterial>>,
    bottoms: Vec<Handle<StandardMaterial>>,
    shoes: Handle<StandardMaterial>,
}

/// Animates a person's limbs from their movement. Root transform is at the feet.
#[derive(Component)]
pub struct Walker {
    phase: f32,
    last_pos: Vec3,
    speed: f32,
    limbs: [Entity; 4], // left leg, right leg, left arm, right arm
    body: Entity,
    /// Turn to face the direction of travel.
    pub face_movement: bool,
}

/// Ambient pedestrian walking a loop around a block.
#[derive(Component)]
struct Pedestrian {
    center: Vec2,
    half: f32,
    /// Position along the loop perimeter (m).
    t: f32,
    speed: f32,
    dir: f32,
}

fn setup_people_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let mut m = |r: f32, g: f32, b: f32, rough: f32| {
        mats.add(StandardMaterial { base_color: Color::srgb(r, g, b), perceptual_roughness: rough, ..default() })
    };
    let skin = [
        (0.98, 0.80, 0.68),
        (0.92, 0.72, 0.56),
        (0.78, 0.57, 0.42),
        (0.60, 0.42, 0.30),
        (0.42, 0.29, 0.20),
        (0.30, 0.20, 0.14),
    ]
    .iter()
    .map(|&(r, g, b)| m(r, g, b, 0.7))
    .collect();
    let hair_mats = [(0.08, 0.06, 0.05), (0.25, 0.15, 0.08), (0.55, 0.38, 0.2), (0.85, 0.72, 0.45), (0.6, 0.6, 0.6), (0.45, 0.12, 0.06)]
        .iter()
        .map(|&(r, g, b)| m(r, g, b, 0.9))
        .collect();
    let tops = [
        (0.75, 0.15, 0.15),
        (0.15, 0.32, 0.65),
        (0.95, 0.95, 0.92),
        (0.12, 0.12, 0.14),
        (0.25, 0.55, 0.35),
        (0.95, 0.7, 0.2),
        (0.55, 0.35, 0.6),
        (0.9, 0.5, 0.55),
        (0.45, 0.48, 0.52),
        (0.3, 0.6, 0.75),
    ]
    .iter()
    .map(|&(r, g, b)| m(r, g, b, 0.85))
    .collect();
    let bottoms = [(0.12, 0.16, 0.28), (0.1, 0.1, 0.1), (0.35, 0.3, 0.25), (0.45, 0.45, 0.48), (0.2, 0.25, 0.4)]
        .iter()
        .map(|&(r, g, b)| m(r, g, b, 0.9))
        .collect();
    let shoes = m(0.08, 0.07, 0.07, 0.6);

    commands.insert_resource(PeopleAssets {
        head: meshes.add(Sphere::new(0.115).mesh().uv(16, 12)),
        hair: meshes.add(Sphere::new(0.122).mesh().uv(16, 12)),
        torso: meshes.add(Capsule3d::new(0.17, 0.32)),
        hips: meshes.add(Capsule3d::new(0.15, 0.08)),
        leg: meshes.add(Capsule3d::new(0.065, 0.72)),
        arm: meshes.add(Capsule3d::new(0.05, 0.52)),
        shoe: meshes.add(Cuboid::new(0.11, 0.07, 0.24)),
        bag: meshes.add(Cuboid::new(0.08, 0.3, 0.32)),
        skin,
        hair_mats,
        tops,
        bottoms,
        shoes,
    });
}

/// Spawns one person (feet at `transform`). Returns the root entity.
pub fn spawn_person(commands: &mut Commands, a: &PeopleAssets, rng: &mut Rng, transform: Transform) -> Entity {
    let pick = |rng: &mut Rng, v: &Vec<Handle<StandardMaterial>>| v[rng.next_u32() as usize % v.len()].clone();
    let skin = pick(rng, &a.skin);
    let top = pick(rng, &a.tops);
    let bottom = pick(rng, &a.bottoms);
    let hair = pick(rng, &a.hair_mats);
    let child = rng.f32() < 0.1;
    let height = if child { rng.range(0.62, 0.75) } else { rng.range(0.9, 1.08) };
    let build = rng.range(0.88, 1.15);
    let long_hair = rng.f32() < 0.4;
    let has_bag = rng.f32() < 0.3;

    let root = commands
        .spawn((transform, Visibility::default()))
        .id();

    // Body pivot (scaled for height/build) so limbs keep proportions.
    let body = commands
        .spawn((Transform::from_scale(Vec3::new(build, height, build)), Visibility::default(), ChildOf(root)))
        .id();

    let mesh = |commands: &mut Commands, parent: Entity, m: &Handle<Mesh>, mat: &Handle<StandardMaterial>, tf: Transform| {
        commands.spawn((Mesh3d(m.clone()), MeshMaterial3d(mat.clone()), tf, ChildOf(parent)));
    };

    mesh(commands, body, &a.torso, &top, Transform::from_xyz(0.0, 1.22, 0.0).with_scale(Vec3::new(1.15, 1.0, 0.75)));
    mesh(commands, body, &a.hips, &bottom, Transform::from_xyz(0.0, 0.95, 0.0).with_scale(Vec3::new(1.05, 1.0, 0.75)));
    mesh(commands, body, &a.head, &skin, Transform::from_xyz(0.0, 1.66, 0.0).with_scale(Vec3::new(1.0, 1.1, 1.0)));
    let hair_tf = if long_hair {
        Transform::from_xyz(0.0, 1.64, 0.025).with_scale(Vec3::new(1.05, 1.25, 1.05))
    } else {
        Transform::from_xyz(0.0, 1.70, 0.015).with_scale(Vec3::new(1.03, 0.85, 1.03))
    };
    mesh(commands, body, &a.hair, &hair, hair_tf);

    // Limbs hang from pivots at hips/shoulders so they can swing.
    let mut limbs = [Entity::PLACEHOLDER; 4];
    for (k, side) in [-1.0f32, 1.0].iter().enumerate() {
        let hip = commands
            .spawn((Transform::from_xyz(side * 0.09, 0.93, 0.0), Visibility::default(), ChildOf(body)))
            .id();
        mesh(commands, hip, &a.leg, &bottom, Transform::from_xyz(0.0, -0.43, 0.0));
        mesh(commands, hip, &a.shoe, &a.shoes, Transform::from_xyz(0.0, -0.89, -0.05));
        limbs[k] = hip;

        let shoulder = commands
            .spawn((Transform::from_xyz(side * 0.24, 1.42, 0.0), Visibility::default(), ChildOf(body)))
            .id();
        mesh(commands, shoulder, &a.arm, &top, Transform::from_xyz(side * 0.02, -0.2, 0.0).with_scale(Vec3::new(1.0, 0.62, 1.0)));
        mesh(commands, shoulder, &a.arm, &skin, Transform::from_xyz(side * 0.025, -0.5, 0.0).with_scale(Vec3::new(0.85, 0.45, 0.85)));
        if has_bag && k == 1 {
            mesh(commands, shoulder, &a.bag, &bottom, Transform::from_xyz(side * 0.08, -0.6, 0.0));
        }
        limbs[2 + k] = shoulder;
    }

    commands.entity(root).insert(Walker {
        phase: rng.range(0.0, TAU),
        last_pos: transform.translation,
        speed: 0.0,
        limbs,
        body,
        face_movement: true,
    });
    root
}

fn spawn_pedestrians(mut commands: Commands, assets: Res<PeopleAssets>) {
    let mut rng = Rng::new(2024);
    let block_inner = BLOCK - ROAD_HALF_WIDTH * 2.0;
    // Walk 4 m in from the curb: clear of lamps and stop shelters, short of buildings.
    let half = block_inner * 0.5 - 4.0;
    for bi in 0..GRID {
        for bj in 0..GRID {
            let center = Vec2::new(bi as f32 * BLOCK + BLOCK * 0.5, bj as f32 * BLOCK + BLOCK * 0.5);
            let count = 2 + rng.next_u32() % 3;
            for _ in 0..count {
                let ped = Pedestrian {
                    center,
                    half,
                    t: rng.range(0.0, half * 8.0),
                    speed: rng.range(1.0, 1.6),
                    dir: if rng.f32() < 0.5 { 1.0 } else { -1.0 },
                };
                let p = loop_point(&ped);
                let e = spawn_person(&mut commands, &assets, &mut rng, Transform::from_xyz(p.x, CURB_HEIGHT, p.y));
                commands.entity(e).insert(ped);
            }
        }
    }
}

/// Point on the square loop around a block at perimeter distance `t`.
fn loop_point(p: &Pedestrian) -> Vec2 {
    let side = p.half * 2.0;
    let t = p.t.rem_euclid(side * 4.0);
    let (edge, u) = ((t / side) as i32, t % side - p.half);
    let h = p.half;
    p.center
        + match edge {
            0 => Vec2::new(u, -h),
            1 => Vec2::new(h, u),
            2 => Vec2::new(-u, h),
            _ => Vec2::new(-h, -u),
        }
}

fn walk_pedestrians(time: Res<Time>, mut q: Query<(&mut Pedestrian, &mut Transform)>) {
    let dt = time.delta_secs();
    for (mut p, mut tf) in &mut q {
        p.t += p.speed * p.dir * dt;
        let pos = loop_point(&p);
        tf.translation = Vec3::new(pos.x, CURB_HEIGHT, pos.y);
    }
}

/// Swings arms and legs in proportion to actual movement speed and turns
/// people to face where they're going.
fn animate_walkers(
    time: Res<Time>,
    mut walkers: Query<(&mut Walker, &mut Transform)>,
    mut parts: Query<&mut Transform, Without<Walker>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for (mut w, mut tf) in &mut walkers {
        let delta = tf.translation - w.last_pos;
        w.last_pos = tf.translation;
        let flat = Vec3::new(delta.x, 0.0, delta.z);
        let inst_speed = flat.length() / dt;
        w.speed += (inst_speed.min(4.0) - w.speed) * (dt * 8.0).min(1.0);

        if w.face_movement && inst_speed > 0.2 {
            let target = Transform::default().looking_to(flat, Vec3::Y).rotation;
            tf.rotation = tf.rotation.slerp(target, (dt * 8.0).min(1.0));
        }

        let walk = (w.speed / 1.4).min(1.0);
        // ~1.5 m per full stride cycle
        w.phase = (w.phase + w.speed * dt * (TAU / 1.5)) % TAU;
        let swing = w.phase.sin() * 0.55 * walk;
        let idle = (time.elapsed_secs() * 1.3 + w.phase).sin() * 0.03 * (1.0 - walk);
        let angles = [swing, -swing, -swing * 0.8 + idle, swing * 0.8 - idle];
        for (i, limb) in w.limbs.iter().enumerate() {
            if let Ok(mut ltf) = parts.get_mut(*limb) {
                ltf.rotation = Quat::from_rotation_x(angles[i]);
            }
        }
        if let Ok(mut btf) = parts.get_mut(w.body) {
            // vertical bob at twice stride frequency
            btf.translation.y = (w.phase * 2.0).cos().abs() * 0.04 * walk;
        }
    }
}
