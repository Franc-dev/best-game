//! Route gameplay: a path through the city with bus stops, a timetable,
//! passengers who board and alight, a comfort meter, and scoring.

use crate::camera::CameraShake;
use crate::people::{PeopleAssets, spawn_person};
use crate::state::GameState;
use crate::vehicle::{Bus, BusState, FRONT_DOOR, REAR_DOOR};
use crate::world::{BLOCK, CURB_HEIGHT, LANE_OFFSET, ROAD_HALF_WIDTH, Rng};
use avian3d::prelude::*;
use bevy::input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest};
use bevy::prelude::*;

// ---- route definition -------------------------------------------------

pub struct StopDef {
    pub name: &'static str,
    /// Distance along the route path (m).
    pub s: f32,
    pub center: Vec3,
    pub dir: Vec3,
    pub right: Vec3,
}

/// The fixed route: a polyline along the right-hand lane, with stops.
#[derive(Resource)]
pub struct Route {
    /// Lane-center polyline points.
    pub points: Vec<Vec3>,
    /// Cumulative distance at each point.
    pub cum: Vec<f32>,
    pub stops: Vec<StopDef>,
    /// Distance along the path where the bus starts.
    pub start_s: f32,
}

/// Average speed used to build the timetable (m/s) and dwell per stop (s).
const TIMETABLE_SPEED: f32 = 7.0;
const TIMETABLE_DWELL: f32 = 16.0;
/// Scheduled time between arriving and departing a stop (rest of the dwell is slack).
const SCHEDULED_DWELL: f32 = 10.0;
const STOP_ZONE_HALF_LEN: f32 = 7.5;
const STOP_ZONE_HALF_WIDTH: f32 = 2.2;
const STOP_SPEED: f32 = 0.8;
/// Radius of the lane path through a turn.
const TURN_RADIUS: f32 = 10.0;

impl Route {
    pub fn city_route() -> Self {
        // Intersections on the grid (in block units).
        let nodes: [(i32, i32); 8] = [(1, 0), (4, 0), (4, 2), (2, 2), (2, 4), (5, 4), (5, 6), (1, 6)];
        // (segment index, distance along segment, name)
        let stop_specs: [(usize, f32, &str); 8] = [
            // keep stops mid-block (intersections are every 72 m)
            (0, 108.0, "Depot Road"),
            (1, 108.0, "Market Street"),
            (2, 40.0, "City Hall"),
            (3, 108.0, "Riverside"),
            (4, 108.0, "Library"),
            (5, 108.0, "Hospital"),
            (6, 108.0, "Central Park"),
            (6, 256.0, "Harbor Terminal"),
        ];

        let centers: Vec<Vec3> = nodes
            .iter()
            .map(|&(i, j)| Vec3::new(i as f32 * BLOCK, 0.0, j as f32 * BLOCK))
            .collect();

        // Lane-center polyline: offset each segment to the right; corners are
        // where consecutive offset segments meet (rounded slightly with extra points).
        let mut points = Vec::new();
        for k in 0..centers.len() - 1 {
            let (a, b) = (centers[k], centers[k + 1]);
            let dir = (b - a).normalize();
            let right = right_of(dir);
            let off = right * LANE_OFFSET;
            if k == 0 {
                points.push(a + off);
            }
            if k + 2 < centers.len() {
                // Corner: where this offset lane line meets the next one. Replace the
                // sharp corner by a circular arc tangent to both lines.
                let next_dir = (centers[k + 2] - b).normalize();
                let next_off = right_of(next_dir) * LANE_OFFSET;
                let corner = b + off + next_off;
                let start = corner - dir * TURN_RADIUS;
                let end = corner + next_dir * TURN_RADIUS;
                let center = start + next_dir * TURN_RADIUS;
                const ARC_STEPS: usize = 8;
                for step in 0..=ARC_STEPS {
                    let t = step as f32 / ARC_STEPS as f32;
                    // rotate (start - center) toward (end - center)
                    let a = (start - center).normalize();
                    let b2 = (end - center).normalize();
                    let ang = a.angle_between(b2) * t;
                    let axis = a.cross(b2).normalize_or(Vec3::Y);
                    points.push(center + Quat::from_axis_angle(axis, ang) * (a * TURN_RADIUS));
                }
            } else {
                points.push(b + off);
            }
        }
        let mut cum = vec![0.0];
        for w in points.windows(2) {
            cum.push(cum.last().unwrap() + w[0].distance(w[1]));
        }

        let mut route = Route { points, cum, stops: Vec::new(), start_s: 0.0 };
        // Segment start distance: project the segment's center start onto the path.
        let mut stops = Vec::new();
        for (seg, along, name) in stop_specs {
            let a = centers[seg];
            let dir = (centers[seg + 1] - a).normalize();
            let right = right_of(dir);
            let center = a + dir * along + right * (LANE_OFFSET + 0.3);
            let s = route.project(center, 0.0, f32::MAX);
            stops.push(StopDef { name, s, center, dir, right });
        }
        route.stops = stops;
        route.start_s = 22.0;
        route
    }

    pub fn length(&self) -> f32 {
        *self.cum.last().unwrap()
    }

    /// Point and direction at distance `s` along the path.
    pub fn sample(&self, s: f32) -> (Vec3, Vec3) {
        let s = s.clamp(0.0, self.length());
        for i in 0..self.points.len() - 1 {
            if s <= self.cum[i + 1] || i == self.points.len() - 2 {
                let seg_len = self.cum[i + 1] - self.cum[i];
                let t = if seg_len > 0.0 { (s - self.cum[i]) / seg_len } else { 0.0 };
                let dir = (self.points[i + 1] - self.points[i]).normalize();
                return (self.points[i].lerp(self.points[i + 1], t), dir);
            }
        }
        (self.points[0], Vec3::NEG_Z)
    }

    /// Distance along the path of the closest point to `p`, searching only within [lo, hi].
    pub fn project(&self, p: Vec3, lo: f32, hi: f32) -> f32 {
        let p = Vec3::new(p.x, 0.0, p.z);
        let mut best = (f32::MAX, lo);
        for i in 0..self.points.len() - 1 {
            if self.cum[i + 1] < lo || self.cum[i] > hi {
                continue;
            }
            let a = self.points[i];
            let ab = self.points[i + 1] - a;
            let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            let s = (self.cum[i] + t * ab.length()).clamp(lo, hi);
            let (q, _) = self.sample(s);
            let d = q.distance_squared(p);
            if d < best.0 {
                best = (d, s);
            }
        }
        best.1
    }

    pub fn start_transform(&self) -> Transform {
        let (p, dir) = self.sample(self.start_s);
        Transform::from_translation(p).looking_to(dir, Vec3::Y)
    }

    /// Timetable: seconds after departure the bus should reach each stop.
    pub fn scheduled_time(&self, stop: usize) -> f32 {
        self.expected_time_at(self.stops[stop].s)
    }

    /// Timetable: when the bus is due to leave a stop.
    pub fn scheduled_departure(&self, stop: usize) -> f32 {
        self.scheduled_time(stop) + SCHEDULED_DWELL
    }

    /// Where the timetable says the bus should be at time t, expressed as time at path position `s`.
    pub fn expected_time_at(&self, s: f32) -> f32 {
        let stops_before = self.stops.iter().filter(|st| st.s < s - 0.01).count();
        (s - self.start_s).max(0.0) / TIMETABLE_SPEED + stops_before as f32 * TIMETABLE_DWELL
    }
}

pub fn right_of(dir: Vec3) -> Vec3 {
    Vec3::new(-dir.z, 0.0, dir.x)
}

// ---- runtime state -----------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum StopPhase {
    #[default]
    Approaching,
    /// Doors open at the stop, passengers moving.
    Boarding,
    /// Everyone is on/off. Close the doors to depart.
    Ready,
    Finished,
}

#[derive(Debug, Default, Clone)]
pub struct ScoreSheet {
    pub punctuality: f32,
    pub passengers: f32,
    pub comfort_penalty: f32,
    pub collision_penalty: f32,
    pub missed_penalty: f32,
    pub stops_served: u32,
    pub stops_missed: u32,
    pub collisions: u32,
    pub passengers_carried: u32,
}

impl ScoreSheet {
    pub fn total(&self) -> f32 {
        self.punctuality + self.passengers - self.comfort_penalty - self.collision_penalty - self.missed_penalty
    }
}

#[derive(Resource, Default)]
pub struct RouteProgress {
    pub next_stop: usize,
    pub phase: StopPhase,
    pub elapsed: f32,
    /// Bus position along the path.
    pub s: f32,
    pub on_board: u32,
    pub boarding_left: u32,
    pub alighting_left: u32,
    pub comfort: f32,
    pub score: ScoreSheet,
    /// (message, seconds left)
    pub toast: Option<(String, f32)>,
    /// Schedule delta at the last served stop (+ = late).
    pub last_delta: Option<f32>,
    pub finish_timer: f32,
    collision_cooldown: f32,
}

impl RouteProgress {
    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), 3.0));
    }

    /// Current schedule delta: time now vs timetable for the next stop (+ = late).
    pub fn live_delta(&self, route: &Route) -> f32 {
        if self.next_stop >= route.stops.len() {
            return self.last_delta.unwrap_or(0.0);
        }
        match self.phase {
            // At the stop: compare against the scheduled departure (negative = wait).
            StopPhase::Boarding | StopPhase::Ready => self.elapsed - route.scheduled_departure(self.next_stop),
            _ => self.elapsed - route.expected_time_at(self.s),
        }
    }
}

/// Points for arriving at a stop `delta` seconds off the timetable (+ = late).
const PUNCTUALITY_WINDOW: f32 = 20.0;

pub fn punctuality_points(delta: f32) -> f32 {
    const WINDOW: f32 = PUNCTUALITY_WINDOW;
    if delta.abs() <= WINDOW {
        100.0
    } else if delta > 0.0 {
        (100.0 - (delta - WINDOW) * 2.0).max(-100.0)
    } else {
        // early is worse than late: passengers miss the bus
        (100.0 - (-delta - WINDOW) * 4.0).max(-150.0)
    }
}

// ---- components -------------------------------------------------------

#[derive(Component)]
struct StopBeacon;

#[derive(Component)]
pub enum Passenger {
    Waiting { stop: usize, spot: Vec3 },
    Boarding { from: Vec3, t: f32 },
    Alighting { from: Vec3, to: Vec3, t: f32 },
}

pub struct RoutePlugin;

impl Plugin for RoutePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Route::city_route())
            .init_resource::<RouteProgress>()
            .add_systems(Startup, spawn_stops)
            .add_systems(OnExit(GameState::Menu), (reset_progress, respawn_waiting_passengers))
            .add_systems(
                Update,
                (
                    track_progress,
                    stop_logic,
                    comfort_and_collisions,
                    move_passengers,
                    finish_route,
                )
                    .chain()
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(Update, (update_beacon, draw_guidance));
    }
}

fn reset_progress(mut progress: ResMut<RouteProgress>, route: Res<Route>) {
    *progress = RouteProgress { comfort: 100.0, s: route.start_s, ..default() };
}

fn spawn_stops(
    mut commands: Commands,
    route: Res<Route>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let yellow = mats.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.82, 0.1),
        perceptual_roughness: 0.7,
        ..default()
    });
    let frame = mats.add(StandardMaterial { base_color: Color::srgb(0.2, 0.25, 0.3), ..default() });
    let glass = mats.add(StandardMaterial {
        base_color: Color::srgba(0.6, 0.75, 0.85, 0.35),
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let sign = mats.add(StandardMaterial {
        base_color: Color::srgb(0.1, 0.45, 0.85),
        emissive: LinearRgba::rgb(0.2, 0.9, 2.0),
        ..default()
    });
    let beacon = mats.add(StandardMaterial {
        base_color: Color::srgba(0.2, 1.0, 0.5, 0.25),
        emissive: LinearRgba::rgb(0.5, 3.0, 1.2),
        alpha_mode: AlphaMode::Add,
        unlit: true,
        ..default()
    });
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));

    for stop in &route.stops {
        let rot = Transform::default().looking_to(stop.dir, Vec3::Y).rotation;
        // Yellow zone outline on the road.
        let hl = STOP_ZONE_HALF_LEN;
        let hw = STOP_ZONE_HALF_WIDTH * 0.8;
        let base = Vec3::new(stop.center.x, 0.014, stop.center.z);
        for (offset, scale) in [
            (stop.right * hw, Vec3::new(0.2, 0.01, hl * 2.0)),
            (-stop.right * hw, Vec3::new(0.2, 0.01, hl * 2.0)),
            (stop.dir * hl, Vec3::new(hw * 2.0, 0.01, 0.2)),
            (-stop.dir * hl, Vec3::new(hw * 2.0, 0.01, 0.2)),
        ] {
            commands.spawn((
                Mesh3d(cube.clone()),
                MeshMaterial3d(yellow.clone()),
                Transform::from_translation(base + offset).with_rotation(rot).with_scale(scale),
            ));
        }
        // Shelter on the sidewalk.
        let curb = stop.center - stop.right * (LANE_OFFSET + 0.3) + stop.right * (ROAD_HALF_WIDTH + 2.2);
        let ground = Vec3::new(curb.x, CURB_HEIGHT, curb.z);
        let parts = [
            (Vec3::new(0.0, 2.6, 0.0), Vec3::new(2.0, 0.12, 4.5), frame.clone()),
            (stop.right * 0.95 + Vec3::Y * 1.3, Vec3::new(0.06, 2.4, 4.4), glass.clone()),
            (Vec3::new(0.0, 0.45, 0.0) + stop.right * 0.6, Vec3::new(0.5, 0.08, 3.0), frame.clone()),
        ];
        for (off, scale, m) in parts {
            commands.spawn((
                Mesh3d(cube.clone()),
                MeshMaterial3d(m),
                Transform::from_translation(ground + off).with_rotation(rot).with_scale(scale),
            ));
        }
        // Collider for the shelter so you can't drive through it.
        commands.spawn((
            RigidBody::Static,
            Collider::cuboid(2.0, 2.6, 4.5),
            Transform::from_translation(ground + Vec3::Y * 1.3).with_rotation(rot),
        ));
        // Sign pole.
        let pole_pos = ground - stop.right * 1.1 - stop.dir * 3.0;
        commands.spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(frame.clone()),
            Transform::from_translation(pole_pos + Vec3::Y * 1.5).with_scale(Vec3::new(0.08, 3.0, 0.08)),
        ));
        commands.spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(sign.clone()),
            Transform::from_translation(pole_pos + Vec3::Y * 3.0).with_rotation(rot).with_scale(Vec3::new(0.7, 0.7, 0.06)),
        ));
    }

    // Beacon over the next stop.
    commands.spawn((
        StopBeacon,
        Mesh3d(meshes.add(Cylinder::new(1.6, 40.0))),
        MeshMaterial3d(beacon),
        Transform::from_translation(route.stops[0].center + Vec3::Y * 20.0),
        bevy::light::NotShadowCaster,
    ));
}

/// Spawns people waiting at each stop (removes any leftovers first).
fn respawn_waiting_passengers(
    mut commands: Commands,
    route: Res<Route>,
    people: Res<PeopleAssets>,
    existing: Query<Entity, With<Passenger>>,
) {
    for e in &existing {
        commands.entity(e).despawn();
    }
    let mut rng = Rng::new(7);
    let last = route.stops.len() - 1;
    for (i, stop) in route.stops.iter().enumerate() {
        if i == last {
            continue; // terminus: nobody boards
        }
        let count = 2 + rng.next_u32() % 5;
        for k in 0..count {
            let spot = stop.center - stop.right * (LANE_OFFSET + 0.3)
                + stop.right * (ROAD_HALF_WIDTH + 1.2 + rng.range(0.0, 1.5))
                + stop.dir * (rng.range(-3.0, 3.0) + k as f32 * 0.5);
            let spot = Vec3::new(spot.x, CURB_HEIGHT, spot.z);
            // Face the road, looking out for the bus (with a little variation).
            let look = Quat::from_rotation_y(rng.range(-0.6, 0.6)) * -stop.right;
            let tf = Transform::from_translation(spot).looking_to(look, Vec3::Y);
            let e = spawn_person(&mut commands, &people, &mut rng, tf);
            commands.entity(e).insert(Passenger::Waiting { stop: i, spot });
        }
    }
}

fn track_progress(
    time: Res<Time>,
    route: Res<Route>,
    mut progress: ResMut<RouteProgress>,
    buses: Query<&Transform, With<Bus>>,
) {
    let Ok(tf) = buses.single() else { return };
    progress.elapsed += time.delta_secs();
    // Search a window around the last known position so overlapping roads don't confuse us.
    let s = progress.s;
    progress.s = route.project(tf.translation, (s - 40.0).max(0.0), s + 60.0);
    if let Some((_, t)) = &mut progress.toast {
        *t -= time.delta_secs();
        if *t <= 0.0 {
            progress.toast = None;
        }
    }
}

fn stop_logic(
    route: Res<Route>,
    mut progress: ResMut<RouteProgress>,
    buses: Query<(&Transform, &BusState), With<Bus>>,
    mut passengers: Query<(&mut Passenger, &Transform)>,
    mut commands: Commands,
    people: Res<PeopleAssets>,
) {
    let Ok((tf, bus)) = buses.single() else { return };
    let n = route.stops.len();
    if progress.next_stop >= n {
        return;
    }
    let idx = progress.next_stop;
    let stop = &route.stops[idx];
    let rel = tf.translation - stop.center;
    let along = rel.dot(stop.dir);
    let lateral = rel.dot(stop.right);
    let aligned = (tf.rotation * Vec3::NEG_Z).dot(stop.dir) > 0.9;
    let in_zone = along.abs() < STOP_ZONE_HALF_LEN && lateral.abs() < STOP_ZONE_HALF_WIDTH && aligned;
    let is_terminus = idx == n - 1;

    match progress.phase {
        StopPhase::Approaching => {
            if in_zone && bus.speed.abs() < STOP_SPEED && bus.doors_open {
                // Punctuality is scored on departure (or on arrival at the terminus).
                let delta = if is_terminus {
                    progress.elapsed - route.scheduled_time(idx)
                } else {
                    progress.elapsed - route.scheduled_departure(idx)
                };
                let pts = if is_terminus { punctuality_points(delta) } else { 0.0 };
                progress.score.punctuality += pts;
                progress.last_delta = Some(delta);
                progress.score.stops_served += 1;
                // Who gets on / off.
                let mut boarding = 0;
                for (mut p, ptf) in &mut passengers {
                    if let Passenger::Waiting { stop: s, .. } = *p
                        && s == idx
                    {
                        *p = Passenger::Boarding { from: ptf.translation, t: 0.0 };
                        boarding += 1;
                    }
                }
                let alighting = if is_terminus {
                    progress.on_board
                } else {
                    (progress.on_board as f32 * 0.4).round() as u32
                };
                progress.on_board -= alighting;
                spawn_alighting(&mut commands, &people, tf, stop, alighting);
                progress.boarding_left = boarding;
                progress.alighting_left = 0;
                progress.phase = StopPhase::Boarding;
                let msg = if is_terminus {
                    format!("{} - {} ({:+.0})", stop.name, timing_text(delta), pts)
                } else if delta < -3.0 {
                    format!("{} - early, wait {}", stop.name, mmss(-delta))
                } else {
                    format!("{} - {}", stop.name, timing_text(delta))
                };
                progress.toast(msg);
            } else if !bus.doors_open && along > STOP_ZONE_HALF_LEN + 6.0 && along < 40.0 && lateral.abs() < 8.0 {
                // Drove past without serving the stop.
                progress.score.missed_penalty += 150.0;
                progress.score.stops_missed += 1;
                progress.toast(format!("Missed stop: {} (-150)", stop.name));
                // Waiting passengers at that stop give up.
                for (mut p, _) in &mut passengers {
                    if let Passenger::Waiting { stop: s, .. } = *p
                        && s == idx
                    {
                        *p = Passenger::Alighting { from: Vec3::ZERO, to: Vec3::ZERO, t: 99.0 };
                    }
                }
                advance(&mut progress, n);
            } else if in_zone && bus.speed.abs() < STOP_SPEED && !bus.doors_open {
                // hint handled in HUD
            }
        }
        StopPhase::Boarding => {
            if progress.boarding_left == 0 {
                progress.phase = StopPhase::Ready;
                if is_terminus {
                    progress.toast("Route complete! All passengers off.");
                    progress.phase = StopPhase::Finished;
                }
            } else if !bus.doors_open {
                // Closed the doors on people: they stay behind.
                let left = progress.boarding_left;
                progress.score.passengers -= 20.0 * left as f32;
                progress.toast(format!("Left {left} passenger(s) behind! (-{})", 20 * left));
                for (mut p, _) in &mut passengers {
                    if matches!(*p, Passenger::Boarding { .. }) {
                        *p = Passenger::Alighting { from: Vec3::ZERO, to: Vec3::ZERO, t: 99.0 };
                    }
                }
                progress.boarding_left = 0;
                score_departure(&mut progress, &route, idx);
                advance(&mut progress, n);
            }
        }
        StopPhase::Ready => {
            if !bus.doors_open {
                score_departure(&mut progress, &route, idx);
                advance(&mut progress, n);
            }
        }
        StopPhase::Finished => {}
    }
}

fn mmss(secs: f32) -> String {
    let s = secs.abs().round() as i32;
    format!("{}:{:02}", s / 60, s % 60)
}

fn timing_text(delta: f32) -> String {
    if delta.abs() <= PUNCTUALITY_WINDOW {
        "on time".into()
    } else if delta > 0.0 {
        format!("{} late", mmss(delta))
    } else {
        format!("{} early", mmss(delta))
    }
}

fn score_departure(progress: &mut RouteProgress, route: &Route, idx: usize) {
    let delta = progress.elapsed - route.scheduled_departure(idx);
    let pts = punctuality_points(delta);
    progress.score.punctuality += pts;
    progress.last_delta = Some(delta);
    progress.toast(format!("Departed {} - {} ({:+.0})", route.stops[idx].name, timing_text(delta), pts));
}

fn advance(progress: &mut RouteProgress, n: usize) {
    progress.next_stop += 1;
    progress.phase = if progress.next_stop >= n { StopPhase::Finished } else { StopPhase::Approaching };
}

fn spawn_alighting(
    commands: &mut Commands,
    people: &PeopleAssets,
    bus_tf: &Transform,
    stop: &StopDef,
    count: u32,
) {
    let mut rng = Rng::new((bus_tf.translation.x * 13.0 + bus_tf.translation.z * 7.0) as u64);
    let door = bus_tf.transform_point(REAR_DOOR);
    for k in 0..count {
        let from = Vec3::new(door.x, CURB_HEIGHT, door.z);
        let to = from + stop.right * (4.0 + rng.range(0.0, 1.5)) + stop.dir * (k as f32 * 1.3 - 2.0);
        let e = spawn_person(commands, people, &mut rng, Transform::from_translation(from));
        commands
            .entity(e)
            .insert((Passenger::Alighting { from, to, t: -(k as f32) * 0.8 }, Visibility::Hidden));
    }
}

fn move_passengers(
    time: Res<Time>,
    mut commands: Commands,
    mut progress: ResMut<RouteProgress>,
    buses: Query<&Transform, With<Bus>>,
    mut q: Query<(Entity, &mut Passenger, &mut Transform, &mut Visibility), Without<Bus>>,
) {
    let Ok(bus_tf) = buses.single() else { return };
    let dt = time.delta_secs();
    let door = bus_tf.transform_point(FRONT_DOOR);
    let door = Vec3::new(door.x, CURB_HEIGHT, door.z);
    const WALK: f32 = 1.8;
    let mut boarded = 0;
    for (e, mut p, mut tf, mut vis) in &mut q {
        match &mut *p {
            Passenger::Waiting { spot, .. } => {
                tf.translation = *spot;
            }
            Passenger::Boarding { from, t } => {
                *t += dt;
                let dist = from.distance(door).max(0.1);
                let k = (*t * WALK / dist).min(1.0);
                tf.translation = from.lerp(door, k);
                if k >= 1.0 {
                    commands.entity(e).despawn();
                    boarded += 1;
                }
            }
            Passenger::Alighting { from, to, t } => {
                *t += dt;
                if *t > 20.0 {
                    commands.entity(e).despawn();
                    continue;
                }
                if *t < 0.0 {
                    continue;
                }
                *vis = Visibility::Inherited;
                let dist = from.distance(*to).max(0.1);
                let k = (*t * WALK / dist).min(1.0);
                tf.translation = from.lerp(*to, k);
                if k >= 1.0 && *t > dist / WALK + 2.0 {
                    commands.entity(e).despawn();
                }
            }
        }
    }
    if boarded > 0 {
        progress.on_board += boarded;
        progress.boarding_left = progress.boarding_left.saturating_sub(boarded);
        progress.score.passengers += 10.0 * boarded as f32;
        progress.score.passengers_carried += boarded;
    }
}

fn comfort_and_collisions(
    time: Res<Time>,
    mut progress: ResMut<RouteProgress>,
    mut shake: ResMut<CameraShake>,
    buses: Query<(Entity, &BusState), With<Bus>>,
    mut collisions: MessageReader<CollisionStart>,
    curbs: Query<(), With<crate::world::Curb>>,
    grounds: Query<(), With<crate::world::Ground>>,
    pads: Query<Entity, With<Gamepad>>,
    mut rumble: MessageWriter<GamepadRumbleRequest>,
) {
    let mut buzz = |strong: f32, weak: f32, secs: f32| {
        for gamepad in &pads {
            rumble.write(GamepadRumbleRequest::Add {
                gamepad,
                duration: std::time::Duration::from_secs_f32(secs),
                intensity: GamepadRumbleIntensity { strong_motor: strong, weak_motor: weak },
            });
        }
    };
    let Ok((bus_e, bus)) = buses.single() else { return };
    let dt = time.delta_secs();
    // Passenger comfort: harsh longitudinal/lateral acceleration hurts.
    let a = Vec2::new(bus.accel_local.x, bus.accel_local.z).length();
    const COMFORT_LIMIT: f32 = 2.6;
    if a > COMFORT_LIMIT && progress.on_board > 0 {
        let over = a - COMFORT_LIMIT;
        progress.comfort = (progress.comfort - over * dt * 12.0).max(0.0);
        progress.score.comfort_penalty += over * dt * 6.0;
        if progress.toast.is_none() && over > 1.0 {
            progress.toast("Passengers are uncomfortable - drive smoother!");
        }
    } else {
        progress.comfort = (progress.comfort + dt * 2.0).min(100.0);
    }

    progress.collision_cooldown -= dt;
    for ev in collisions.read() {
        let involves_bus = ev.body1 == Some(bus_e) || ev.body2 == Some(bus_e);
        if !involves_bus || progress.collision_cooldown > 0.0 {
            continue;
        }
        let speed = bus.speed.abs();
        if speed < 1.2 {
            continue;
        }
        let penalty = (speed * 8.0).clamp(15.0, 120.0).round();
        let other = if ev.body1 == Some(bus_e) { ev.collider2 } else { ev.collider1 };
        if grounds.contains(other) {
            continue;
        }
        if curbs.contains(other) {
            // Clipping a curb: uncomfortable, not a crash.
            progress.comfort = (progress.comfort - 6.0).max(0.0);
            progress.score.comfort_penalty += 3.0;
            progress.collision_cooldown = 1.0;
            shake.add(0.15);
            buzz(0.15, 0.5, 0.18);
            progress.toast("Mind the curb! (-3)");
            continue;
        }
        progress.score.collision_penalty += penalty;
        progress.score.collisions += 1;
        progress.collision_cooldown = 1.5;
        progress.comfort = (progress.comfort - 15.0).max(0.0);
        let hit = (speed / 10.0).clamp(0.3, 1.0);
        shake.add(hit);
        buzz(hit, hit * 0.6, 0.35);
        progress.toast(format!("Collision! (-{penalty:.0})"));
    }
}

fn finish_route(
    time: Res<Time>,
    mut progress: ResMut<RouteProgress>,
    mut next: ResMut<NextState<GameState>>,
    route: Res<Route>,
) {
    if progress.next_stop >= route.stops.len() || progress.phase == StopPhase::Finished {
        progress.finish_timer += time.delta_secs();
        if progress.finish_timer > 2.5 {
            next.set(GameState::RouteComplete);
        }
    }
}

fn update_beacon(
    route: Res<Route>,
    progress: Res<RouteProgress>,
    time: Res<Time>,
    mut q: Query<(&mut Transform, &mut Visibility), With<StopBeacon>>,
) {
    for (mut tf, mut vis) in &mut q {
        if progress.next_stop < route.stops.len() {
            *vis = Visibility::Inherited;
            let c = route.stops[progress.next_stop].center;
            tf.translation = Vec3::new(c.x, 20.0, c.z);
            let pulse = 1.0 + (time.elapsed_secs() * 3.0).sin() * 0.08;
            tf.scale = Vec3::new(pulse, 1.0, pulse);
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

/// GPS-style guidance line on the road from the bus to the next stop.
fn draw_guidance(
    route: Res<Route>,
    progress: Res<RouteProgress>,
    state: Res<State<GameState>>,
    mut gizmos: Gizmos,
) {
    if *state.get() == GameState::Menu || progress.next_stop >= route.stops.len() {
        return;
    }
    let target_s = route.stops[progress.next_stop].s;
    let mut s = progress.s + 4.0;
    let color = Color::srgba(0.25, 1.0, 0.55, 0.85);
    let mut prev = route.sample(s).0 + Vec3::Y * 0.12;
    while s < target_s {
        s = (s + 3.0).min(target_s);
        let p = route.sample(s).0 + Vec3::Y * 0.12;
        gizmos.line(prev, p, color);
        prev = p;
    }
    // Chevrons every 12 m.
    let mut c = progress.s + 10.0;
    while c < target_s - 2.0 {
        let (p, dir) = route.sample(c);
        let right = right_of(dir);
        let tip = p + Vec3::Y * 0.12 + dir * 0.9;
        gizmos.line(tip, tip - dir * 1.2 + right * 0.9, color);
        gizmos.line(tip, tip - dir * 1.2 - right * 0.9, color);
        c += 12.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punctuality_window_and_penalties() {
        assert_eq!(punctuality_points(0.0), 100.0);
        assert_eq!(punctuality_points(20.0), 100.0);
        assert_eq!(punctuality_points(-20.0), 100.0);
        assert_eq!(punctuality_points(30.0), 80.0);
        assert_eq!(punctuality_points(-30.0), 60.0, "early costs more than late");
        assert_eq!(punctuality_points(10_000.0), -100.0);
    }

    #[test]
    fn route_geometry_is_sane() {
        let r = Route::city_route();
        assert!(r.length() > 1000.0);
        // stops are in order along the path and the timetable increases
        for w in r.stops.windows(2) {
            assert!(w[1].s > w[0].s, "{} !> {}", w[1].s, w[0].s);
        }
        for i in 1..r.stops.len() {
            assert!(r.scheduled_time(i) > r.scheduled_time(i - 1));
        }
        // stop centers sit close to the lane polyline
        for st in &r.stops {
            let (p, _) = r.sample(st.s);
            assert!(p.distance(Vec3::new(st.center.x, 0.0, st.center.z)) < 1.0);
        }
        // projection inverts sampling
        let (p, _) = r.sample(300.0);
        assert!((r.project(p, 0.0, f32::MAX) - 300.0).abs() < 0.5);
    }

    #[test]
    fn score_total() {
        let s = ScoreSheet {
            punctuality: 300.0,
            passengers: 50.0,
            comfort_penalty: 10.0,
            collision_penalty: 40.0,
            missed_penalty: 150.0,
            ..default()
        };
        assert_eq!(s.total(), 150.0);
    }
}
