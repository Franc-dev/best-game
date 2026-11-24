//! HUD (speed, gear, rpm, route info, schedule, comfort, doors, indicators)
//! and the menu / pause / results screens.

use crate::camera::CameraMode;
use crate::input::DriverInput;
use crate::route::{Route, RouteProgress, StopPhase};
use crate::state::GameState;
use crate::vehicle::{Bus, BusState, DriveDirection, Indicator};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud)
            .add_systems(Update, (update_hud, update_input_display, update_overlays, update_results));
    }
}

#[derive(Component)]
struct HudRoot;
#[derive(Component)]
struct SpeedText;
#[derive(Component)]
struct GearText;
#[derive(Component)]
struct RpmFill;
#[derive(Component)]
struct RouteText;
#[derive(Component)]
struct ScheduleText;
#[derive(Component)]
struct ScoreText;
#[derive(Component)]
struct StatusText;
#[derive(Component)]
struct ComfortFill;
#[derive(Component)]
struct SteerFill;
#[derive(Component)]
struct ThrottleFill;
#[derive(Component)]
struct BrakeFill;
#[derive(Component)]
struct ToastText;
#[derive(Component)]
struct HintText;
#[derive(Component)]
struct InfoText;
#[derive(Component)]
struct MenuOverlay;
#[derive(Component)]
struct PauseOverlay;
#[derive(Component)]
struct ResultsOverlay;
#[derive(Component)]
struct ResultsText;

const PANEL: Color = Color::srgba(0.02, 0.03, 0.05, 0.62);
const ACCENT: Color = Color::srgb(1.0, 0.78, 0.15);
const GOOD: Color = Color::srgb(0.35, 0.95, 0.5);
const BAD: Color = Color::srgb(1.0, 0.35, 0.3);
const DIM: Color = Color::srgb(0.75, 0.78, 0.82);

/// Font sizes are given in px at a 900 px tall window and scale with window height.
fn text(s: impl Into<String>, size: f32, color: Color) -> (Text, TextFont, TextColor) {
    (Text::new(s), TextFont { font_size: bevy::text::FontSize::Vh(size / 9.0), ..default() }, TextColor(color))
}

fn panel(node: Node) -> (Node, BackgroundColor) {
    (Node { padding: UiRect::all(Val::Px(12.0)), row_gap: Val::Px(4.0), flex_direction: FlexDirection::Column, ..node }, BackgroundColor(PANEL))
}

fn spawn_hud(mut commands: Commands) {
    // ---- in-game HUD -----------------------------------------------------
    commands
        .spawn((
            HudRoot,
            Node { width: Val::Percent(100.0), height: Val::Percent(100.0), position_type: PositionType::Absolute, ..default() },
        ))
        .with_children(|root| {
            // Top-left: route
            root.spawn(panel(Node { position_type: PositionType::Absolute, left: Val::Px(16.0), top: Val::Px(16.0), min_width: Val::Px(300.0), ..default() }))
                .with_children(|p| {
                    p.spawn(text("ROUTE 7  ·  CITY LOOP", 14.0, ACCENT));
                    p.spawn((RouteText, text("", 20.0, Color::WHITE)));
                    p.spawn((ScheduleText, text("", 18.0, GOOD)));
                    p.spawn((ScoreText, text("", 16.0, DIM)));
                });

            // Bottom-right: speedometer
            root.spawn(panel(Node {
                position_type: PositionType::Absolute,
                right: Val::Px(16.0),
                bottom: Val::Px(16.0),
                width: Val::Px(250.0),
                align_items: AlignItems::FlexEnd,
                ..default()
            }))
            .with_children(|p| {
                p.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::FlexEnd, column_gap: Val::Px(8.0), ..default() })
                    .with_children(|r| {
                        r.spawn((SpeedText, text("0", 64.0, Color::WHITE)));
                        r.spawn(text("km/h", 18.0, DIM));
                    });
                p.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(10.0), align_items: AlignItems::Center, ..default() })
                    .with_children(|r| {
                        r.spawn((GearText, text("D1", 26.0, ACCENT)));
                        // RPM bar
                        r.spawn((Node { width: Val::Px(150.0), height: Val::Px(10.0), ..default() }, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12))))
                            .with_children(|b| {
                                b.spawn((RpmFill, Node { width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(ACCENT)));
                            });
                    });
                // Input display: steering (centered bar) + throttle / brake pedals.
                let track = |w: f32| (Node { width: Val::Px(w), height: Val::Px(6.0), ..default() }, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12)));
                p.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(8.0), align_items: AlignItems::Center, margin: UiRect::top(Val::Px(4.0)), ..default() })
                    .with_children(|r| {
                        r.spawn(text("STEER", 10.0, DIM));
                        r.spawn(track(110.0)).with_children(|b| {
                            b.spawn((SteerFill, Node { position_type: PositionType::Absolute, left: Val::Percent(50.0), width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(Color::WHITE)));
                            b.spawn((Node { position_type: PositionType::Absolute, left: Val::Percent(50.0), width: Val::Px(2.0), height: Val::Px(10.0), top: Val::Px(-2.0), ..default() }, BackgroundColor(ACCENT)));
                        });
                    });
                p.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(8.0), align_items: AlignItems::Center, ..default() })
                    .with_children(|r| {
                        r.spawn(text("THR", 10.0, DIM));
                        r.spawn(track(50.0)).with_children(|b| {
                            b.spawn((ThrottleFill, Node { width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(GOOD)));
                        });
                        r.spawn(text("BRK", 10.0, DIM));
                        r.spawn(track(50.0)).with_children(|b| {
                            b.spawn((BrakeFill, Node { width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(BAD)));
                        });
                    });
            });

            // Bottom-left: bus status + comfort
            root.spawn(panel(Node { position_type: PositionType::Absolute, left: Val::Px(16.0), bottom: Val::Px(16.0), min_width: Val::Px(260.0), ..default() }))
                .with_children(|p| {
                    p.spawn((StatusText, text("", 18.0, Color::WHITE)));
                    p.spawn(text("PASSENGER COMFORT", 12.0, DIM));
                    p.spawn((Node { width: Val::Px(230.0), height: Val::Px(8.0), ..default() }, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.12))))
                        .with_children(|b| {
                            b.spawn((ComfortFill, Node { width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(GOOD)));
                        });
                });

            // Top-right: fps / camera / help
            root.spawn((
                InfoText,
                text("", 13.0, DIM),
                Node { position_type: PositionType::Absolute, right: Val::Px(16.0), top: Val::Px(16.0), ..default() },
            ));

            // Center: toast + hint
            root.spawn(Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                top: Val::Percent(30.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(10.0),
                ..default()
            })
            .with_children(|c| {
                c.spawn((ToastText, text("", 26.0, Color::WHITE)));
                c.spawn((HintText, text("", 20.0, ACCENT)));
            });
        });

    // ---- overlays --------------------------------------------------------
    let overlay = |marker_bg: f32| Node {
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        position_type: PositionType::Absolute,
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        row_gap: Val::Px(marker_bg),
        ..default()
    };

    commands
        .spawn((MenuOverlay, overlay(14.0), BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55))))
        .with_children(|m| {
            m.spawn(text("CITY ROUTE", 72.0, ACCENT));
            m.spawn(text("Drive Route 7. Serve every stop on time and keep your passengers comfortable.", 20.0, Color::WHITE));
            m.spawn(Node { height: Val::Px(16.0), ..default() });
            m.spawn(text(
                "KEYBOARD   W/S throttle-brake (hold S when stopped to reverse)   A/D steer   Shift handbrake\n\
                 F / Space doors   Q/E indicators   H horn   C camera   M mirror   R reset bus   Esc pause\n\n\
                 GAMEPAD    RT/LT throttle-brake   Left stick steer   A doors   Y camera   LB/RB indicators\n\
                 B horn   X handbrake   D-pad down reset   Start pause",
                16.0,
                DIM,
            ));
            m.spawn(Node { height: Val::Px(20.0), ..default() });
            m.spawn(text("Press ENTER / START to begin", 26.0, Color::WHITE));
        });

    commands
        .spawn((PauseOverlay, overlay(12.0), BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)), Visibility::Hidden))
        .with_children(|m| {
            m.spawn(text("PAUSED", 56.0, ACCENT));
            m.spawn(text("Esc / Enter: resume      Q / Select: quit to menu", 20.0, Color::WHITE));
        });

    commands
        .spawn((ResultsOverlay, overlay(12.0), BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.65)), Visibility::Hidden))
        .with_children(|m| {
            m.spawn(text("ROUTE COMPLETE", 56.0, ACCENT));
            m.spawn((ResultsText, text("", 22.0, Color::WHITE)));
            m.spawn(text("Press ENTER / START to continue", 20.0, DIM));
        });
}

fn fmt_delta(d: f32) -> String {
    let sign = if d >= 0.0 { '+' } else { '-' };
    let s = d.abs().round() as i32;
    format!("{sign}{}:{:02}", s / 60, s % 60)
}

#[allow(clippy::too_many_arguments)]
fn update_hud(
    route: Res<Route>,
    progress: Res<RouteProgress>,
    input: Res<DriverInput>,
    mode: Res<CameraMode>,
    diagnostics: Res<DiagnosticsStore>,
    buses: Query<(&BusState, &Transform), With<Bus>>,
    mut texts: ParamSet<(
        Query<&mut Text, With<SpeedText>>,
        Query<&mut Text, With<GearText>>,
        Query<&mut Text, With<RouteText>>,
        Query<(&mut Text, &mut TextColor), With<ScheduleText>>,
        Query<&mut Text, With<ScoreText>>,
        Query<&mut Text, With<StatusText>>,
        Query<&mut Text, With<ToastText>>,
        Query<&mut Text, With<HintText>>,
    )>,
    mut info: Query<&mut Text, (With<InfoText>, Without<SpeedText>, Without<GearText>, Without<RouteText>, Without<ScheduleText>, Without<ScoreText>, Without<StatusText>, Without<ToastText>, Without<HintText>)>,
    mut bars: ParamSet<(
        Query<&mut Node, With<RpmFill>>,
        Query<(&mut Node, &mut BackgroundColor), With<ComfortFill>>,
    )>,
) {
    let Ok((st, tf)) = buses.single() else { return };

    for mut t in &mut texts.p0() {
        t.0 = format!("{:.0}", st.speed.abs() * 3.6);
    }
    for mut t in &mut texts.p1() {
        t.0 = match st.direction {
            DriveDirection::Reverse => "R".into(),
            DriveDirection::Forward if st.speed.abs() < 0.3 && st.throttle < 0.05 => "N".into(),
            DriveDirection::Forward => format!("D{}", st.gear + 1),
        };
    }
    let n = route.stops.len();
    let (route_line, dist) = if progress.next_stop < n {
        let stop = &route.stops[progress.next_stop];
        let d = (stop.s - progress.s).max(0.0);
        (format!("Next: {}  ({}/{})", stop.name, progress.next_stop + 1, n), d)
    } else {
        ("Route finished".to_string(), 0.0)
    };
    for mut t in &mut texts.p2() {
        t.0 = format!("{route_line}\n{dist:.0} m");
    }
    for (mut t, mut c) in &mut texts.p3() {
        let d = progress.live_delta(&route);
        let elapsed = progress.elapsed.round() as i32;
        let label = if d.abs() <= 20.0 { "on time" } else if d > 0.0 { "behind" } else { "ahead" };
        t.0 = format!("Schedule {} {label}   ·   Time {}:{:02}", fmt_delta(d), elapsed / 60, elapsed % 60);
        c.0 = if d.abs() <= 20.0 { GOOD } else if d > 0.0 { ACCENT } else { BAD };
    }
    for mut t in &mut texts.p4() {
        t.0 = format!("Score {:.0}   ·   On board {}", progress.score.total(), progress.on_board);
    }
    for mut t in &mut texts.p5() {
        let doors = if st.doors_open { "DOORS OPEN" } else { "Doors closed" };
        let ind = match st.indicator {
            Indicator::Left => "<<  ",
            Indicator::Right => "  >>",
            Indicator::Off => "",
        };
        let brake = if st.door_brake { "   DOOR BRAKE" } else if input.handbrake { "   HANDBRAKE" } else { "" };
        t.0 = format!("{doors}{brake}   {ind}");
    }
    for mut t in &mut texts.p6() {
        t.0 = progress.toast.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
    }
    // Context hint at the stop.
    for mut t in &mut texts.p7() {
        let mut hint = String::new();
        if progress.next_stop < n {
            let stop = &route.stops[progress.next_stop];
            let rel = tf.translation - stop.center;
            let near = rel.dot(stop.dir).abs() < 7.5 && rel.dot(stop.right).abs() < 2.2;
            match progress.phase {
                StopPhase::Approaching if near && st.speed.abs() < 0.8 => hint = "Press F / A to open the doors".into(),
                StopPhase::Approaching if near => hint = "Stop inside the yellow box".into(),
                StopPhase::Approaching if (stop.s - progress.s) < 60.0 && (stop.s - progress.s) > 0.0 => {
                    hint = format!("Stop ahead: {}", stop.name)
                }
                StopPhase::Boarding => hint = format!("Passengers boarding... ({} left)", progress.boarding_left),
                StopPhase::Ready => {
                    let d = progress.live_delta(&route);
                    hint = if d < -3.0 {
                        let w = (-d).round() as i32;
                        format!("Ahead of schedule - wait {}:{:02} before departing", w / 60, w % 60)
                    } else {
                        "All aboard - close the doors (F) and depart".into()
                    };
                }
                _ => {}
            }
        }
        if st.grounded_wheels < 2 {
            hint = "Bus stuck? Press R to reset".into();
        }
        t.0 = hint;
    }

    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    for mut t in &mut info {
        let cam = match *mode {
            CameraMode::Chase => "Chase",
            CameraMode::Cockpit => "Cockpit",
            CameraMode::High => "High",
        };
        let dev = if input.using_gamepad { "Gamepad" } else { "Keyboard" };
        t.0 = format!("{fps:.0} FPS   ·   Cam: {cam} (C)   ·   {dev}");
    }

    for mut node in &mut bars.p0() {
        let k = ((st.rpm - 600.0) / (2300.0 - 600.0)).clamp(0.0, 1.0);
        node.width = Val::Percent(k * 100.0);
    }
    for (mut node, mut bg) in &mut bars.p1() {
        node.width = Val::Percent(progress.comfort);
        bg.0 = if progress.comfort > 60.0 { GOOD } else if progress.comfort > 30.0 { ACCENT } else { BAD };
    }
}

fn update_overlays(
    state: Res<State<GameState>>,
    mut q: ParamSet<(
        Query<&mut Visibility, With<HudRoot>>,
        Query<&mut Visibility, With<MenuOverlay>>,
        Query<&mut Visibility, With<PauseOverlay>>,
        Query<&mut Visibility, With<ResultsOverlay>>,
    )>,
) {
    let s = *state.get();
    let vis = |on: bool| if on { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut q.p0() {
        *v = vis(matches!(s, GameState::Playing | GameState::Paused));
    }
    for mut v in &mut q.p1() {
        *v = vis(s == GameState::Menu);
    }
    for mut v in &mut q.p2() {
        *v = vis(s == GameState::Paused);
    }
    for mut v in &mut q.p3() {
        *v = vis(s == GameState::RouteComplete);
    }
}

fn update_results(progress: Res<RouteProgress>, mut q: Query<&mut Text, With<ResultsText>>) {
    let sc = &progress.score;
    let grade = match sc.total() {
        t if t >= 900.0 => "S",
        t if t >= 700.0 => "A",
        t if t >= 500.0 => "B",
        t if t >= 250.0 => "C",
        _ => "D",
    };
    for mut t in &mut q {
        t.0 = format!(
            "Punctuality          {:+.0}\n\
             Passengers ({:>2})      {:+.0}\n\
             Comfort              -{:.0}\n\
             Collisions ({:>2})      -{:.0}\n\
             Missed stops ({:>2})    -{:.0}\n\n\
             TOTAL  {:.0}      GRADE  {grade}\n\
             Time {}:{:02}   Stops served {}/{}",
            sc.punctuality,
            sc.passengers_carried,
            sc.passengers,
            sc.comfort_penalty,
            sc.collisions,
            sc.collision_penalty,
            sc.stops_missed,
            sc.missed_penalty,
            sc.total(),
            progress.elapsed as i32 / 60,
            progress.elapsed as i32 % 60,
            sc.stops_served,
            sc.stops_served + sc.stops_missed,
        );
    }
}

fn update_input_display(
    input: Res<DriverInput>,
    buses: Query<&BusState, With<Bus>>,
    mut q: ParamSet<(
        Query<&mut Node, With<SteerFill>>,
        Query<&mut Node, With<ThrottleFill>>,
        Query<&mut Node, With<BrakeFill>>,
    )>,
) {
    let Ok(st) = buses.single() else { return };
    let steer = input.steer.clamp(-1.0, 1.0);
    for mut n in &mut q.p0() {
        n.width = Val::Percent(steer.abs() * 50.0);
        n.left = Val::Percent(50.0 + steer.min(0.0) * 50.0);
    }
    for mut n in &mut q.p1() {
        n.width = Val::Percent(st.throttle * 100.0);
    }
    for mut n in &mut q.p2() {
        n.width = Val::Percent(st.brake * 100.0);
    }
}
