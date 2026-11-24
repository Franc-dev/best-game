# City Route

A 3D city bus driving game in Rust, built with **Bevy 0.20** and **avian3d 0.8** physics.

Drive Route 7 through a procedural city. Serve every stop on schedule, let your passengers board and alight, and drive smoothly enough to keep them comfortable.

## Download

Prebuilt games for Windows, macOS and Linux are on the [Releases page](https://github.com/Franc-dev/best-game-/releases). Extract the archive and run `city_route`.

## Build from source

```sh
cargo run --release      # best experience (first build takes a while)
cargo run                # dev build: dependencies optimized, faster rebuilds
cargo test               # unit tests (tire model, gearbox, input, scoring, route)
```

## Controls

| Action | Keyboard | Gamepad |
|---|---|---|
| Throttle / brake | W / S (or arrows) | RT / LT (analog) |
| Reverse | Hold **S** when stopped (then W brakes) | Hold LT when stopped |
| Steer | A / D | Left stick |
| Doors | F or Space | A |
| Indicators | Q / E (cancel automatically after the turn) | LB / RB |
| Handbrake | Left Shift | X |
| Horn | H | B |
| Camera (chase / cockpit / high) | C | Y or D-pad up |
| Rear-view mirror (cockpit) | M | — |
| Reset bus upright | R | D-pad down |
| Pause | Esc / P | Start |
| Fullscreen / vsync | F11 / V | — |

## How to play

1. Follow the green GPS line and the green beacon to the next stop.
2. Stop **inside the yellow box** (under 3 km/h) and open the doors.
3. Passengers walk on and off. If you're ahead of schedule, wait until the departure time shown in the HUD.
4. Close the doors and depart. Punctuality is scored at departure, within a ±20 s window.
5. You lose points for collisions, skipped stops, people left behind, and harsh acceleration, braking or cornering (the comfort meter). Clipping a curb costs a little comfort.

## Driving model

The bus is a custom **raycast-suspension vehicle**: a 12 t rigid body with 4 spring and damper wheels, simulated at 120 Hz and interpolated for smooth rendering.

- Simplified Pacejka tire curve with a friction circle, with grip scaled by wheel load (weight transfer, body roll and pitch)
- Ackermann steering with speed-sensitive lock and a limited steering rack rate
- Automatic 6-speed gearbox, diesel torque curve, torque converter, engine braking, 80 km/h governor
- Door brake: the bus can't move with the doors open, as on a real city bus
- Keyboard input is ramped to feel analog, with a steering rate that depends on speed. Gamepad input uses a dead zone and a response curve.

All driving constants live in `src/vehicle/tuning.rs` (`BusTuning`).

## Project layout

```
src/
  main.rs            app, window, plugins
  state.rs           Menu / Playing / Paused / RouteComplete
  input.rs           keyboard + gamepad -> smoothed driver input
  vehicle/
    mod.rs           bus spawn, visuals, doors, lights, indicators, reset
    physics.rs       suspension, tires, drivetrain, steering (unit tested)
    tuning.rs        BusTuning constants
  camera.rs          chase / cockpit / high cams, mirror, shake, speed FOV
  world.rs           grid city: roads, curbs, buildings, parks, lamps, sun
  people.rs          animated human figures, sidewalk pedestrians
  route.rs           route path, stops, timetable, passengers, scoring, GPS line
  hud.rs             HUD and menu / pause / results screens
  audio.rs           procedurally synthesized engine, horn, doors, brakes
  autopilot.rs       debug autopilot for automated play-testing
```

## Automated play-test

```sh
CITY_ROUTE_AUTOPILOT=1 CITY_ROUTE_AUTOPILOT_EXIT=400 cargo run --release
```

The autopilot drives the whole route, serves every stop, and logs FPS and telemetry (speed, gear, rpm, roll, schedule, score) every 2 seconds, then prints a result line.

## Releasing

Push a version tag. GitHub Actions builds all three platforms and publishes a release:

```sh
git tag v0.1.0
git push origin v0.1.0
```
