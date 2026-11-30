//! City Route — a 3D bus driving game.
#![allow(clippy::type_complexity, clippy::too_many_arguments)] // standard for Bevy systems
// Release builds on Windows run as a GUI app (no console window).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod autopilot;
mod camera;
mod hud;
mod input;
mod people;
mod route;
mod state;
mod traffic;
mod vehicle;
mod world;

use avian3d::prelude::*;
use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::prelude::*;
use bevy::window::{PresentMode, WindowMode, WindowResolution};

/// Physics / vehicle simulation rate. High rate = crisp, stable suspension.
pub const SIM_HZ: f64 = 120.0;

fn main() {
    App::new()
        .add_plugins(
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "City Route".into(),
                    resolution: WindowResolution::new(1600, 900),
                    present_mode: PresentMode::AutoVsync,
                    ..default()
                }),
                ..default()
            }),
        )
        .add_plugins((
            PhysicsPlugins::default(),
            FrameTimeDiagnosticsPlugin::default(),
        ))
        .insert_resource(Time::<Fixed>::from_hz(SIM_HZ))
        .insert_resource(ClearColor(Color::srgb(0.62, 0.74, 0.86)))
        .add_plugins((
            state::StatePlugin,
            input::InputPlugin,
            world::WorldPlugin,
            vehicle::BusPlugin,
            camera::CameraPlugin,
            people::PeoplePlugin,
            route::RoutePlugin,
            hud::HudPlugin,
            audio::BusAudioPlugin,
            autopilot::AutopilotPlugin,
            traffic::TrafficPlugin,
        ))
        .add_systems(Update, window_toggles)
        .run();
}

/// F11 = fullscreen, V = toggle vsync.
fn window_toggles(keys: Res<ButtonInput<KeyCode>>, mut windows: Query<&mut Window>) {
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    if keys.just_pressed(KeyCode::F11) {
        window.mode = match window.mode {
            WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            _ => WindowMode::Windowed,
        };
    }
    if keys.just_pressed(KeyCode::KeyV) {
        window.present_mode = match window.present_mode {
            PresentMode::AutoVsync => PresentMode::AutoNoVsync,
            _ => PresentMode::AutoVsync,
        };
    }
}
