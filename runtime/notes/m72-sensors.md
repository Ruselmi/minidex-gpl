# M7.2 Sensor simulation (`src/sensors.rs`)

Status: implemented and tested. Standalone module (std only).

## Files

- `runtime/src/sensors.rs` — the simulation module (new file, not yet registered in `lib.rs`).
- `runtime/tests/m72_sensors.rs` — 22 unit tests. It compiles the module directly with
  `#[path = "../src/sensors.rs"] mod sensors;` so it runs without touching `lib.rs`.

## Integration

Add one line to `runtime/src/lib.rs` (main agent owns that file):

```rust
pub mod sensors;
```

The module has no `crate::` dependencies, so it does not conflict with anything else in the crate.
Once registered, callers use `minidex_runtime::sensors::*`; the test harness can then optionally
switch from `#[path]` to `use minidex_runtime::sensors::*` (both work today).

## What is simulated

`SensorType`: `Accelerometer`, `Gyroscope`, `Magnetometer`, `Light`, `Proximity`
(value counts 3/3/3/1/1, Android names exposed via `name()`).

`MotionProfile` is a plain deterministic description of device state:

- `orientation: Orientation` (azimuth, pitch, roll in radians; `from_degrees` helper)
- `earth_field_ut` world-frame earth field, default `[0, 22, -42]` µT (north + dipping down)
- `shake: Option<Shake>` sinusoidal linear acceleration (`amplitude_g`, `frequency_hz`, `axis`)
- `rotation: Option<Rotation>` constant gyroscope rate (`rate_rad_s`, `axis`)
- `light_lux` (default 320 lux), `proximity_cm` (default 5.0 cm far, 0 near)
- `noise_scale` (0 = clean) and `seed`

Builders: `MotionProfile::still()`, `::shaking(amp_g, hz)`, `::rotating(rad_s)`,
`.with_orientation_deg(az, pitch, roll)`, `.with_shake(..)`, `.with_shake_axis(..)`,
`.with_rotation_dps(..)`, `.with_light(..)`, `.with_proximity(..)`, `.with_noise(..)`, `.with_seed(..)`.

All generators are deterministic functions of `(profile, t_ns)`:

- `accelerometer_sample(profile, t_ns)` — gravity projected onto device axes
  (`[0, 0, +9.81]` flat) + shake sine + noise, m/s².
- `gyroscope_sample(profile, t_ns)` — rotation vector (rad/s) + noise.
- `magnetometer_sample(profile, t_ns)` — world earth field rotated into the device frame + noise.
- `light_sample` / `proximity_sample` — scalar values (lux / cm), noise only on light.
- `sample_values(sensor, profile, t_ns)` and `make_event(..) -> SensorEvent`
  (`sensor`, `timestamp_ns`, `accuracy`, `values: [f32; 3]`).
- Noise is a seeded hash of `(seed, sensor, channel, timestamp)` in `[-1, 1]`, so identical
  timestamps give identical samples and different seeds give different streams.

### Conventions (documented at the top of sensors.rs)

World: +X east, +Y north, +Z up. Device: +X right, +Y top, +Z out of screen.
`Orientation::rotation_matrix()` returns the world-from-device matrix
`W = Ry(roll) * Rx(pitch) * Rz(-azimuth)`; the accelerometer reads `g * row2(W)`.

- azimuth: heading of device top, positive clockwise from north (wraps).
- pitch: positive when the top tilts up.
- roll: positive when the screen normal (+Z) tilts toward +X (accelerometer X then reads negative).

### Orientation derivation

- `get_rotation_matrix(gravity, geomagnetic) -> Option<[[f32;3];3]>` — AOSP-style cross-product
  construction. Returns `None` below ~0.1 g (free fall) or when east is within 0.1 of zero
  (field parallel to gravity).
- `get_orientation(&R) -> Orientation` — azimuth `atan2(-R[1][0], R[1][1])`,
  pitch `asin(-R[1][2])`, roll `atan2(R[0][2], R[2][2])`.
- `derive_orientation(gravity, geomagnetic) -> Option<Orientation>` — the two combined.
- Exact inverse of `Orientation::rotation_matrix()` for pitch/roll in ±90° (verified to <0.05°
  on 12 orientations including combined azimuth+pitch+roll).

## SensorManager-style engine

Timestamps are nanoseconds since boot. Delays use Android microsecond constants:
`SENSOR_DELAY_FASTEST` (0 → clamped to `MIN_SAMPLE_PERIOD_NS` = 1 ms), `SENSOR_DELAY_GAME`
(20 ms), `SENSOR_DELAY_UI` (60 ms), `SENSOR_DELAY_NORMAL` (200 ms).

- `SensorManager::new(profile)`; clock starts at 0.
- `register_listener(sensor, delay_us, max_report_latency_us, callback) -> ListenerId`
  where `callback: FnMut(&[SensorEvent])`. First sample at `now + period`.
- `unregister_listener(id) -> bool` (drops pending events and stops sampling).
- `advance_to(t_ns)` / `advance_by(dt_ns)` — emit every due sample up to and including the
  target timestamp in global timestamp order across listeners (ties: registration order),
  then flush batches whose latency elapsed (end-of-advance flush included).
- `max_report_latency_us == 0`: each sample is delivered immediately as a 1-event slice.
- `max_report_latency_us > 0`: events accumulate per listener; a batch is delivered when
  `sample_time - first_event_time >= latency`, or when it reaches `MAX_BATCH_EVENTS` (64),
  whichever comes first. Pending events survive across `advance_*` calls.
- `flush(id) -> usize` / `flush_all() -> usize` — deliver pending batches now, return event counts.
- Introspection: `now_ns()`, `profile()`, `set_profile(..)`, `listeners()`, `registration(id)`,
  `pending_count(id)`, `sample_now(sensor)`, counters `events_generated`, `batches_delivered`.

## Shake detection

`ShakeDetector` tracks a low-pass gravity estimate (alpha 0.1) and measures
`|accel - gravity_estimate| / g`. Defaults: threshold 1.5 g, 3 hits within a 500 ms window,
1 s cooldown between detections. `with_params(threshold_g, required_hits, window_ns, cooldown_ns)`
for tuning, `on_sample(t_ns, accel) -> bool`, `on_event(&SensorEvent) -> bool` (ignores non
accelerometer events), `reset()`. The first sample only calibrates the gravity estimate, so
tilted devices are handled; a static tilted device never fires. A 2 g / 3 Hz shake sampled at
60 ms triggers in ~240–400 ms.

## Tests

Command: `cargo test --test m72_sensors --lib -j 1` (in `runtime/`).

Standalone equivalent (used while the crate lib was red from peers' WIP):

```
TMP=<temp dir> rustc --edition 2021 --test tests/m72_sensors.rs -o <out.exe>
<out.exe>
```

22 tests: static/gravity profiles and magnitudes, gyroscope rotation, magnetometer rotation and
magnitude invariance, light/proximity + value counts, seeded noise determinism and bounds,
orientation roundtrip (12 orientations), orthonormality + rotation stability, degenerate inputs,
per-delay sampling, `advance_by`/`sample_now`, unregister, fastest-delay clamping, interleaved
multi-listener ordering, batching by latency, end-of-advance flush, manual `flush`/`flush_all`,
64-event batch cap, live profile update, shake detection (static/tilted/shake/cooldown/window),
`on_event` filtering, and an end-to-end manager → shake detector run.

## Not done / limitations

- Rotation drives the gyroscope only; orientation is static per profile (no integration/drift).
- Light and proximity are constant per profile (plus light noise); no time-varying patterns.
- Accelerometer accuracy is always `Accuracy::High`.
- `pub mod sensors;` must be added to `runtime/src/lib.rs` by the file owner.
