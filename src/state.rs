//! High-level game flow: Menu -> Playing <-> Paused, Playing -> RouteComplete -> Menu.
//! Leaving the Menu starts a fresh run (route + bus are reset on `OnExit(Menu)`).

use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GameState {
    #[default]
    Menu,
    Playing,
    Paused,
    RouteComplete,
}

pub struct StatePlugin;

impl Plugin for StatePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<GameState>()
            .add_systems(Update, state_input)
            .add_systems(OnEnter(GameState::Playing), resume_physics)
            .add_systems(OnExit(GameState::Playing), pause_physics);
    }
}

fn confirm_pressed(keys: &ButtonInput<KeyCode>, pads: &Query<&Gamepad>) -> bool {
    keys.just_pressed(KeyCode::Enter)
        || keys.just_pressed(KeyCode::Space)
        || pads
            .iter()
            .any(|p| p.just_pressed(GamepadButton::Start) || p.just_pressed(GamepadButton::South))
}

fn state_input(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    state: Res<State<GameState>>,
    mut next: ResMut<NextState<GameState>>,
) {
    let pause_pressed = keys.just_pressed(KeyCode::Escape)
        || keys.just_pressed(KeyCode::KeyP)
        || pads.iter().any(|p| p.just_pressed(GamepadButton::Start));
    match state.get() {
        GameState::Menu => {
            if confirm_pressed(&keys, &pads) {
                next.set(GameState::Playing);
            }
        }
        GameState::Playing => {
            if pause_pressed {
                next.set(GameState::Paused);
            }
        }
        GameState::Paused => {
            if pause_pressed || keys.just_pressed(KeyCode::Enter) {
                next.set(GameState::Playing);
            } else if keys.just_pressed(KeyCode::KeyQ)
                || pads.iter().any(|p| p.just_pressed(GamepadButton::Select))
            {
                next.set(GameState::Menu);
            }
        }
        GameState::RouteComplete => {
            if confirm_pressed(&keys, &pads) {
                next.set(GameState::Menu);
            }
        }
    }
}

fn pause_physics(mut time: ResMut<Time<Physics>>) {
    time.pause();
}

fn resume_physics(mut time: ResMut<Time<Physics>>) {
    time.unpause();
}
