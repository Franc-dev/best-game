//! Debug autopilot for automated play-testing.
//!
//! Enable with `CITY_ROUTE_AUTOPILOT=1` (optionally `CITY_ROUTE_AUTOPILOT_EXIT=<seconds>`
//! to quit automatically). The game skips the menu, drives the route with a
//! pure-pursuit controller, serves every stop, and logs telemetry every 2 s.

use crate::input::{ActionPresses, DriverInput, InputSet};
use crate::route::{Route, RouteProgress, StopPhase};
use crate::state::GameState;
use crate::vehicle::{Bus, BusState};
use bevy::prelude::*;

pub struct AutopilotPlugin;

#[derive(Resource)]
struct Autopilot {
    exit_after: Option<f32>,
    door_cooldown: f32,
    log_timer: f32,
    max_roll: f32,
}

impl Plugin for AutopilotPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var("CITY_ROUTE_AUTOPILOT").is_err() {
            return;
        }
        let exit_after = std::env::var("CITY_ROUTE_AUTOPILOT_EXIT").ok().and_then(|s| s.parse().ok());
        app.insert_resource(Autopilot { exit_after, door_cooldown: 0.0, log_timer: 0.0, max_roll: 0.0 })
            .add_systems(Update, start_game.run_if(in_state(GameState::Menu)))
            .add_systems(
                Update,
                drive.after(InputSet).before(crate::vehicle::BusActionSet).run_if(in_state(GameState::Playing)),
            )
            .add_systems(Update, report_and_exit);
        info!("AUTOPILOT enabled");
    }
}

fn start_game(mut next: ResMut<NextState<GameState>>, time: Res<Time>) {
    if time.elapsed_secs() > 1.0 {
        next.set(GameState::Playing);
    }
}

fn drive(
    time: Res<Time>,
    route: Res<Route>,
    progress: Res<RouteProgress>,
    mut ap: ResMut<Autopilot>,
    mut input: ResMut<DriverInput>,
    mut presses: ResMut<ActionPresses>,
    buses: Query<(&Transform, &BusState), With<Bus>>,
) {
    let Ok((tf, st)) = buses.single() else { return };
    let dt = time.delta_secs();
    let v = st.speed;

    // Pure pursuit on the lane polyline.
    let look = 10.0 + v.abs() * 0.9;
    let (target, _) = route.sample(progress.s + look);
    let local = tf.compute_affine().inverse().transform_point3(target);
    let angle = local.x.atan2(-local.z);
    let steer = (angle * 2.2).clamp(-1.0, 1.0);

    // Slow for corners ahead.
    let (_, d0) = route.sample(progress.s);
    let (_, d1) = route.sample(progress.s + 25.0);
    let bend = d0.angle_between(d1);
    let mut v_des: f32 = if bend > 0.6 { 4.5 } else { 11.0 };

    // Brake to the next stop.
    if progress.next_stop < route.stops.len() {
        let dist = route.stops[progress.next_stop].s - progress.s;
        match progress.phase {
            StopPhase::Approaching if dist > -3.0 => {
                v_des = v_des.min((2.0 * 1.1 * (dist - 0.5).max(0.0)).sqrt());
            }
            StopPhase::Boarding | StopPhase::Finished => v_des = 0.0,
            _ => {}
        }
    }

    let err = v_des - v;
    input.throttle = (err * 0.45).clamp(0.0, 1.0);
    input.brake = (-err * 0.35).clamp(0.0, 1.0);
    if v_des < 0.2 {
        input.throttle = 0.0;
        input.brake = 1.0;
    }
    input.steer = steer;

    // Doors.
    ap.door_cooldown -= dt;
    if ap.door_cooldown <= 0.0 && progress.next_stop < route.stops.len() {
        let dist = route.stops[progress.next_stop].s - progress.s;
        let want_open = progress.phase == StopPhase::Approaching && dist.abs() < 3.0 && v.abs() < 0.5;
        // Like a good driver: wait for the scheduled departure time.
        let want_close = progress.phase == StopPhase::Ready && st.doors_open && progress.live_delta(&route) > -2.0;
        if (want_open && !st.doors_open) || want_close {
            presses.doors = true;
            ap.door_cooldown = 1.0;
        }
    }
}

fn report_and_exit(
    time: Res<Time>,
    route: Res<Route>,
    progress: Res<RouteProgress>,
    state: Res<State<GameState>>,
    mut ap: ResMut<Autopilot>,
    buses: Query<(&Transform, &BusState), With<Bus>>,
    mut exit: MessageWriter<AppExit>,
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
) {
    let fps = diagnostics
        .get(&bevy::diagnostic::FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let Ok((tf, st)) = buses.single() else { return };
    let (yaw, pitch, roll) = tf.rotation.to_euler(EulerRot::YXZ);
    let _ = yaw;
    if *state.get() == GameState::Playing {
        ap.max_roll = ap.max_roll.max(roll.abs().to_degrees());
    }
    ap.log_timer += time.delta_secs();
    if ap.log_timer >= 2.0 {
        ap.log_timer = 0.0;
        let stop = route.stops.get(progress.next_stop).map(|s| s.name).unwrap_or("-");
        info!(
            "AP fps={:4.0} t={:5.1} state={:?} s={:6.1} v={:5.1}km/h gear={} rpm={:4.0} y={:.2} pitch={:+.1} roll={:+.1} wheels={} next={} phase={:?} board={} score={:.0} comfort={:.0}",
            fps,
            progress.elapsed,
            state.get(),
            progress.s,
            st.speed * 3.6,
            st.gear + 1,
            st.rpm,
            tf.translation.y,
            pitch.to_degrees(),
            roll.to_degrees(),
            st.grounded_wheels,
            stop,
            progress.phase,
            progress.on_board,
            progress.score.total(),
            progress.comfort,
        );
    }
    let done = *state.get() == GameState::RouteComplete;
    if done || ap.exit_after.is_some_and(|t| time.elapsed_secs() > t) {
        let sc = &progress.score;
        info!(
            "AP RESULT complete={} time={:.0}s total={:.0} punct={:.0} pax={:.0} comfort=-{:.0} coll={}(-{:.0}) missed={} served={} max_roll={:.1}deg",
            done,
            progress.elapsed,
            sc.total(),
            sc.punctuality,
            sc.passengers,
            sc.comfort_penalty,
            sc.collisions,
            sc.collision_penalty,
            sc.stops_missed,
            sc.stops_served,
            ap.max_roll
        );
        exit.write(AppExit::Success);
    }
}
