// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.2 sensor simulation.
//!
//! Deterministic generators for the five sensors a stubbed Android device
//! exposes (accelerometer, gyroscope, magnetometer, light, proximity), a
//! `SensorManager`-style listener engine with per-registration sampling
//! delays and batched delivery, orientation derivation from gravity and
//! geomagnetic vectors, and a shake detector.
//!
//! The module is standalone (only `std`): it can be registered in
//! `src/lib.rs` with `pub mod sensors;` or compiled directly by a test with
//! `#[path = "../src/sensors.rs"] mod sensors;`.
//!
//! Conventions
//! -----------
//! * World frame: +X east, +Y north, +Z up. Device frame: +X right, +Y top,
//!   +Z out of the screen. `Orientation::rotation_matrix()` returns the
//!   world-from-device matrix `W = Ry(roll) * Rx(pitch) * Rz(-azimuth)`
//!   whose rows are the world axes expressed in device coordinates.
//! * Therefore the accelerometer (which measures proper acceleration) reads
//!   `g * row2(W)`: `[0, 0, +9.81]` when the device lies flat facing up.
//! * `azimuth` (radians, wrapping) is the heading of the device top,
//!   positive clockwise from north; `pitch` (radians, -pi/2..pi/2) is
//!   positive when the top of the device tilts up; `roll` (radians,
//!   -pi/2..pi/2) is positive when the screen normal (+Z) tilts toward +X.
//! * `get_rotation_matrix` / `get_orientation` mirror
//!   `SensorManager.getRotationMatrix` / `getOrientation` and are exact
//!   inverses of `Orientation::rotation_matrix()` for the ranges above.
//! * Timestamps are nanoseconds since boot; sampling delays follow the
//!   Android microsecond constants (`SENSOR_DELAY_*`).

use std::f32::consts::TAU;

pub const GRAVITY_EARTH: f32 = 9.806_65;

/// Android `SensorManager` sampling period constants, in microseconds.
pub const SENSOR_DELAY_FASTEST: u32 = 0;
pub const SENSOR_DELAY_GAME: u32 = 20_000;
pub const SENSOR_DELAY_UI: u32 = 60_000;
pub const SENSOR_DELAY_NORMAL: u32 = 200_000;

/// Sampling period used when a registration asks for `SENSOR_DELAY_FASTEST`
/// (or any period below it).
pub const MIN_SAMPLE_PERIOD_NS: u64 = 1_000_000;

/// Maximum number of events a pending batch holds before it is delivered
/// early, regardless of `max_report_latency_us`.
pub const MAX_BATCH_EVENTS: usize = 64;

/// Accelerometer noise (in g) at `noise_scale == 1.0`.
pub const ACCEL_NOISE_G: f32 = 0.05;
/// Gyroscope noise (in rad/s) at `noise_scale == 1.0`.
pub const GYRO_NOISE_RAD_S: f32 = 0.2;
/// Magnetometer noise (in microtesla) at `noise_scale == 1.0`.
pub const MAG_NOISE_UT: f32 = 0.4;
/// Light sensor noise (in lux) at `noise_scale == 1.0`.
pub const LIGHT_NOISE_LUX: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SensorType {
    Accelerometer,
    Gyroscope,
    Magnetometer,
    Light,
    Proximity,
}

impl SensorType {
    pub const ALL: [SensorType; 5] = [
        SensorType::Accelerometer,
        SensorType::Gyroscope,
        SensorType::Magnetometer,
        SensorType::Light,
        SensorType::Proximity,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            SensorType::Accelerometer => "accelerometer",
            SensorType::Gyroscope => "gyroscope",
            SensorType::Magnetometer => "magnetometer",
            SensorType::Light => "light",
            SensorType::Proximity => "proximity",
        }
    }

    /// Number of meaningful entries in `SensorEvent::values`.
    pub const fn value_count(self) -> usize {
        match self {
            SensorType::Light | SensorType::Proximity => 1,
            _ => 3,
        }
    }

    fn tag(self) -> u32 {
        match self {
            SensorType::Accelerometer => 0,
            SensorType::Gyroscope => 1,
            SensorType::Magnetometer => 2,
            SensorType::Light => 3,
            SensorType::Proximity => 4,
        }
    }
}

/// Android `SensorManager` accuracy codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accuracy {
    Unreliable = 0,
    Low = 1,
    Medium = 2,
    High = 3,
}

impl Accuracy {
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

/// Device orientation in radians. See the module docs for the convention.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Orientation {
    pub azimuth: f32,
    pub pitch: f32,
    pub roll: f32,
}

impl Orientation {
    pub const fn new(azimuth: f32, pitch: f32, roll: f32) -> Orientation {
        Orientation {
            azimuth,
            pitch,
            roll,
        }
    }

    pub fn from_degrees(azimuth: f32, pitch: f32, roll: f32) -> Orientation {
        let deg = std::f32::consts::PI / 180.0;
        Orientation {
            azimuth: azimuth * deg,
            pitch: pitch * deg,
            roll: roll * deg,
        }
    }

    pub fn to_degrees(&self) -> [f32; 3] {
        let rad = 180.0 / std::f32::consts::PI;
        [self.azimuth * rad, self.pitch * rad, self.roll * rad]
    }

    /// World-from-device rotation matrix `W = Ry(roll) * Rx(pitch) * Rz(-azimuth)`.
    pub fn rotation_matrix(&self) -> [[f32; 3]; 3] {
        let (sa, ca) = (self.azimuth.sin(), self.azimuth.cos());
        let (sp, cp) = (self.pitch.sin(), self.pitch.cos());
        let (sr, cr) = (self.roll.sin(), self.roll.cos());

        // Rz(-azimuth)
        let rz = [[ca, sa, 0.0], [-sa, ca, 0.0], [0.0, 0.0, 1.0]];
        // Rx(pitch)
        let rx = [[1.0, 0.0, 0.0], [0.0, cp, -sp], [0.0, sp, cp]];
        // Ry(roll)
        let ry = [[cr, 0.0, sr], [0.0, 1.0, 0.0], [-sr, 0.0, cr]];

        mat_mul(ry, mat_mul(rx, rz))
    }
}

fn mat_mul(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut out = [[0.0f32; 3]; 3];
    let mut i = 0;
    while i < 3 {
        let mut j = 0;
        while j < 3 {
            out[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
            j += 1;
        }
        i += 1;
    }
    out
}

/// A sinusoidal shake added on top of gravity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shake {
    /// Peak linear acceleration in g.
    pub amplitude_g: f32,
    /// Oscillation frequency in Hz.
    pub frequency_hz: f32,
    /// Direction of the oscillation in device coordinates (normalized on use).
    pub axis: [f32; 3],
}

/// Constant angular velocity reported by the gyroscope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rotation {
    /// Angular speed in rad/s.
    pub rate_rad_s: f32,
    /// Rotation axis in device coordinates (normalized on use).
    pub axis: [f32; 3],
}

/// Deterministic description of the simulated device motion and environment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionProfile {
    pub orientation: Orientation,
    /// Earth magnetic field in the world frame (east, north, up) in
    /// microtesla. The default is a typical northern-hemisphere field.
    pub earth_field_ut: [f32; 3],
    pub shake: Option<Shake>,
    pub rotation: Option<Rotation>,
    pub light_lux: f32,
    /// Proximity reading in centimetres: 0 is "near", a positive value (5 cm
    /// by default) is "far".
    pub proximity_cm: f32,
    /// Multiplier on the per-sensor white noise (0.0 = clean signal).
    pub noise_scale: f32,
    /// Seed for the deterministic noise generator.
    pub seed: u32,
}

impl Default for MotionProfile {
    fn default() -> MotionProfile {
        MotionProfile {
            orientation: Orientation::default(),
            earth_field_ut: [0.0, 22.0, -42.0],
            shake: None,
            rotation: None,
            light_lux: 320.0,
            proximity_cm: 5.0,
            noise_scale: 0.0,
            seed: 0x51A7_5EED,
        }
    }
}

impl MotionProfile {
    /// Device at rest, lying flat facing up, no motion, no noise.
    pub fn still() -> MotionProfile {
        MotionProfile::default()
    }

    /// Device at rest but shaking with the given amplitude and frequency
    /// along the device X axis.
    pub fn shaking(amplitude_g: f32, frequency_hz: f32) -> MotionProfile {
        MotionProfile::still().with_shake(amplitude_g, frequency_hz)
    }

    /// Device rotating about the device Z axis at `rate_rad_s`.
    pub fn rotating(rate_rad_s: f32) -> MotionProfile {
        MotionProfile::still().with_rotation(rate_rad_s)
    }

    pub fn with_orientation(mut self, azimuth: f32, pitch: f32, roll: f32) -> MotionProfile {
        self.orientation = Orientation::new(azimuth, pitch, roll);
        self
    }

    pub fn with_orientation_deg(mut self, azimuth: f32, pitch: f32, roll: f32) -> MotionProfile {
        self.orientation = Orientation::from_degrees(azimuth, pitch, roll);
        self
    }

    pub fn with_shake(mut self, amplitude_g: f32, frequency_hz: f32) -> MotionProfile {
        self.shake = Some(Shake {
            amplitude_g,
            frequency_hz,
            axis: [1.0, 0.0, 0.0],
        });
        self
    }

    pub fn with_shake_axis(mut self, amplitude_g: f32, frequency_hz: f32, axis: [f32; 3]) -> MotionProfile {
        self.shake = Some(Shake {
            amplitude_g,
            frequency_hz,
            axis,
        });
        self
    }

    pub fn with_rotation(mut self, rate_rad_s: f32) -> MotionProfile {
        self.rotation = Some(Rotation {
            rate_rad_s,
            axis: [0.0, 0.0, 1.0],
        });
        self
    }

    pub fn with_rotation_axis(mut self, rate_rad_s: f32, axis: [f32; 3]) -> MotionProfile {
        self.rotation = Some(Rotation {
            rate_rad_s,
            axis,
        });
        self
    }

    /// Same as `with_rotation` but taking degrees per second.
    pub fn with_rotation_dps(self, rate_dps: f32) -> MotionProfile {
        self.with_rotation(rate_dps.to_radians())
    }

    pub fn with_earth_field(mut self, field_ut: [f32; 3]) -> MotionProfile {
        self.earth_field_ut = field_ut;
        self
    }

    pub fn with_light(mut self, lux: f32) -> MotionProfile {
        self.light_lux = lux;
        self
    }

    pub fn with_proximity(mut self, cm: f32) -> MotionProfile {
        self.proximity_cm = cm;
        self
    }

    pub fn with_noise(mut self, scale: f32) -> MotionProfile {
        self.noise_scale = scale;
        self
    }

    pub fn with_seed(mut self, seed: u32) -> MotionProfile {
        self.seed = seed;
        self
    }
}

/// One sensor sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SensorEvent {
    pub sensor: SensorType,
    pub timestamp_ns: u64,
    pub accuracy: Accuracy,
    pub values: [f32; 3],
}

impl SensorEvent {
    pub const fn value_count(&self) -> usize {
        self.sensor.value_count()
    }

    /// Euclidean norm of the three values.
    pub fn magnitude(&self) -> f32 {
        let v = self.values;
        (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
    }
}

fn normalize(v: [f32; 3]) -> Option<[f32; 3]> {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len < 1e-6 {
        return None;
    }
    Some([v[0] / len, v[1] / len, v[2] / len])
}

fn hash32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// Deterministic per-(seed, sensor, channel, timestamp) noise in [-1, 1].
fn noise(seed: u32, sensor: SensorType, channel: u32, t_ns: u64) -> f32 {
    let lo = t_ns as u32;
    let hi = (t_ns >> 32) as u32;
    let h = hash32(
        seed ^ (sensor.tag() + 1).wrapping_mul(0x9e37_79b9)
            ^ lo.rotate_left(5)
            ^ hi.rotate_right(3)
            ^ channel.wrapping_mul(0x85eb_ca6b),
    );
    (h as f32 / u32::MAX as f32) * 2.0 - 1.0
}

fn noisy3(profile: &MotionProfile, sensor: SensorType, t_ns: u64, base: [f32; 3], noise_level: f32) -> [f32; 3] {
    if profile.noise_scale == 0.0 {
        return base;
    }
    let scale = profile.noise_scale * noise_level;
    [
        base[0] + noise(profile.seed, sensor, 0, t_ns) * scale,
        base[1] + noise(profile.seed, sensor, 1, t_ns) * scale,
        base[2] + noise(profile.seed, sensor, 2, t_ns) * scale,
    ]
}

fn time_seconds(t_ns: u64) -> f32 {
    (t_ns as f64 / 1_000_000_000.0) as f32
}

/// Accelerometer sample: gravity projected onto the device axes, plus the
/// profile's shake oscillation, plus optional noise. Units are m/s^2.
pub fn accelerometer_sample(profile: &MotionProfile, t_ns: u64) -> [f32; 3] {
    let w = profile.orientation.rotation_matrix();
    let mut v = [
        GRAVITY_EARTH * w[2][0],
        GRAVITY_EARTH * w[2][1],
        GRAVITY_EARTH * w[2][2],
    ];
    if let Some(shake) = profile.shake {
        if let Some(axis) = normalize(shake.axis) {
            let t = time_seconds(t_ns);
            let amp = shake.amplitude_g * GRAVITY_EARTH * (TAU * shake.frequency_hz * t).sin();
            v[0] += axis[0] * amp;
            v[1] += axis[1] * amp;
            v[2] += axis[2] * amp;
        }
    }
    noisy3(profile, SensorType::Accelerometer, t_ns, v, ACCEL_NOISE_G)
}

/// Gyroscope sample in rad/s: the profile's rotation vector plus noise.
pub fn gyroscope_sample(profile: &MotionProfile, t_ns: u64) -> [f32; 3] {
    let base = match profile.rotation {
        Some(rotation) => {
            let axis = normalize(rotation.axis).unwrap_or([0.0, 0.0, 1.0]);
            [
                axis[0] * rotation.rate_rad_s,
                axis[1] * rotation.rate_rad_s,
                axis[2] * rotation.rate_rad_s,
            ]
        }
        None => [0.0, 0.0, 0.0],
    };
    noisy3(profile, SensorType::Gyroscope, t_ns, base, GYRO_NOISE_RAD_S)
}

/// Magnetometer sample in microtesla: the world earth field rotated into the
/// device frame, plus noise.
pub fn magnetometer_sample(profile: &MotionProfile, t_ns: u64) -> [f32; 3] {
    let w = profile.orientation.rotation_matrix();
    let b = profile.earth_field_ut;
    let base = [
        w[0][0] * b[0] + w[1][0] * b[1] + w[2][0] * b[2],
        w[0][1] * b[0] + w[1][1] * b[1] + w[2][1] * b[2],
        w[0][2] * b[0] + w[1][2] * b[1] + w[2][2] * b[2],
    ];
    noisy3(profile, SensorType::Magnetometer, t_ns, base, MAG_NOISE_UT)
}

/// Ambient light sample in lux.
pub fn light_sample(profile: &MotionProfile, t_ns: u64) -> f32 {
    let base = profile.light_lux.max(0.0);
    if profile.noise_scale == 0.0 {
        return base;
    }
    (base + noise(profile.seed, SensorType::Light, 0, t_ns) * profile.noise_scale * LIGHT_NOISE_LUX).max(0.0)
}

/// Proximity sample in centimetres (0.0 near, positive far).
pub fn proximity_sample(profile: &MotionProfile, _t_ns: u64) -> f32 {
    profile.proximity_cm.max(0.0)
}

/// Dispatch to the generator for `sensor`; light and proximity occupy
/// `values[0]` with the remaining entries zero.
pub fn sample_values(sensor: SensorType, profile: &MotionProfile, t_ns: u64) -> [f32; 3] {
    match sensor {
        SensorType::Accelerometer => accelerometer_sample(profile, t_ns),
        SensorType::Gyroscope => gyroscope_sample(profile, t_ns),
        SensorType::Magnetometer => magnetometer_sample(profile, t_ns),
        SensorType::Light => [light_sample(profile, t_ns), 0.0, 0.0],
        SensorType::Proximity => [proximity_sample(profile, t_ns), 0.0, 0.0],
    }
}

/// Build a complete event for one sensor at one timestamp.
pub fn make_event(sensor: SensorType, profile: &MotionProfile, t_ns: u64) -> SensorEvent {
    SensorEvent {
        sensor,
        timestamp_ns: t_ns,
        accuracy: Accuracy::High,
        values: sample_values(sensor, profile, t_ns),
    }
}

/// `SensorManager.getRotationMatrix`: build the world-from-device rotation
/// matrix from a gravity (accelerometer) and geomagnetic vector. Returns
/// `None` when the inputs are degenerate (near free-fall or a magnetic field
/// parallel to gravity).
pub fn get_rotation_matrix(gravity: [f32; 3], geomagnetic: [f32; 3]) -> Option<[[f32; 3]; 3]> {
    let [ax, ay, az] = gravity;
    let norm_sq_a = ax * ax + ay * ay + az * az;
    if norm_sq_a < 0.01 * GRAVITY_EARTH * GRAVITY_EARTH {
        return None;
    }
    let [ex, ey, ez] = geomagnetic;
    let mut hx = ey * az - ez * ay;
    let mut hy = ez * ax - ex * az;
    let mut hz = ex * ay - ey * ax;
    let norm_h = (hx * hx + hy * hy + hz * hz).sqrt();
    if norm_h < 0.1 {
        return None;
    }
    let inv_h = 1.0 / norm_h;
    hx *= inv_h;
    hy *= inv_h;
    hz *= inv_h;

    let inv_a = 1.0 / norm_sq_a.sqrt();
    let ax = ax * inv_a;
    let ay = ay * inv_a;
    let az = az * inv_a;

    let mx = ay * hz - az * hy;
    let my = az * hx - ax * hz;
    let mz = ax * hy - ay * hx;

    Some([[hx, hy, hz], [mx, my, mz], [ax, ay, az]])
}

/// `SensorManager.getOrientation`: extract (azimuth, pitch, roll) in radians
/// from a rotation matrix produced by `get_rotation_matrix`.
pub fn get_orientation(r: &[[f32; 3]; 3]) -> Orientation {
    let pitch = (-r[1][2]).clamp(-1.0, 1.0).asin();
    Orientation {
        azimuth: (-r[1][0]).atan2(r[1][1]),
        pitch,
        roll: r[0][2].atan2(r[2][2]),
    }
}

/// Derive the device orientation from raw accelerometer and magnetometer
/// samples. Returns `None` for degenerate input.
pub fn derive_orientation(gravity: [f32; 3], geomagnetic: [f32; 3]) -> Option<Orientation> {
    let r = get_rotation_matrix(gravity, geomagnetic)?;
    Some(get_orientation(&r))
}

/// Listener registration handle returned by `SensorManager::register_listener`.
pub type ListenerId = u32;

/// Callback receiving one delivered batch. With `max_report_latency_us == 0`
/// every batch holds exactly one event; otherwise a batch holds the events
/// accumulated up to the report latency (or `MAX_BATCH_EVENTS`).
pub type EventCallback = Box<dyn FnMut(&[SensorEvent])>;

/// One active listener registration.
pub struct Registration {
    pub id: ListenerId,
    pub sensor: SensorType,
    pub delay_us: u32,
    pub max_report_latency_us: u32,
    /// Effective sampling period in nanoseconds.
    pub period_ns: u64,
    /// Effective maximum report latency in nanoseconds (0 = deliver immediately).
    pub batch_latency_ns: u64,
    /// Timestamp of the next sample to emit.
    pub next_sample_ns: u64,
    pending: Vec<SensorEvent>,
    pending_since_ns: u64,
    callback: EventCallback,
}

/// `SensorManager`-style engine driving the simulated sensors.
pub struct SensorManager {
    profile: MotionProfile,
    now_ns: u64,
    listeners: Vec<Registration>,
    next_listener_id: ListenerId,
    /// Total events generated since construction.
    pub events_generated: u64,
    /// Total callback deliveries (batches) since construction.
    pub batches_delivered: u64,
}

impl SensorManager {
    pub fn new(profile: MotionProfile) -> SensorManager {
        SensorManager {
            profile,
            now_ns: 0,
            listeners: Vec::new(),
            next_listener_id: 1,
            events_generated: 0,
            batches_delivered: 0,
        }
    }

    pub fn now_ns(&self) -> u64 {
        self.now_ns
    }

    pub fn profile(&self) -> &MotionProfile {
        &self.profile
    }

    /// Replace the motion profile; affects samples generated from now on.
    pub fn set_profile(&mut self, profile: MotionProfile) {
        self.profile = profile;
    }

    pub fn listeners(&self) -> &[Registration] {
        &self.listeners
    }

    pub fn registration(&self, id: ListenerId) -> Option<&Registration> {
        self.listeners.iter().find(|r| r.id == id)
    }

    /// Number of events currently held in a registration's pending batch.
    pub fn pending_count(&self, id: ListenerId) -> usize {
        self.registration(id).map_or(0, |r| r.pending.len())
    }

    /// Sample one sensor right now without going through a listener.
    pub fn sample_now(&self, sensor: SensorType) -> SensorEvent {
        make_event(sensor, &self.profile, self.now_ns)
    }

    /// Register a listener for `sensor`. `delay_us` uses the
    /// `SENSOR_DELAY_*` constants (microseconds); `SENSOR_DELAY_FASTEST` maps
    /// to `MIN_SAMPLE_PERIOD_NS`. `max_report_latency_us` of 0 delivers each
    /// event as soon as it is sampled, otherwise events are batched and
    /// delivered once the latency elapses (or `MAX_BATCH_EVENTS` is reached).
    pub fn register_listener<F>(
        &mut self,
        sensor: SensorType,
        delay_us: u32,
        max_report_latency_us: u32,
        callback: F,
    ) -> ListenerId
    where
        F: FnMut(&[SensorEvent]) + 'static,
    {
        let period_ns = (delay_us as u64 * 1_000).max(MIN_SAMPLE_PERIOD_NS);
        let id = self.next_listener_id;
        self.next_listener_id += 1;
        self.listeners.push(Registration {
            id,
            sensor,
            delay_us,
            max_report_latency_us,
            period_ns,
            batch_latency_ns: max_report_latency_us as u64 * 1_000,
            next_sample_ns: self.now_ns + period_ns,
            pending: Vec::new(),
            pending_since_ns: 0,
            callback: Box::new(callback),
        });
        id
    }

    /// Unregister a listener; pending batched events are dropped. Returns
    /// false when the id is unknown (already unregistered).
    pub fn unregister_listener(&mut self, id: ListenerId) -> bool {
        let before = self.listeners.len();
        self.listeners.retain(|r| r.id != id);
        self.listeners.len() != before
    }

    /// Advance the simulated clock to `timestamp_ns`, generating every
    /// sample due up to and including that instant in timestamp order and
    /// delivering batches whose latency has elapsed.
    pub fn advance_to(&mut self, timestamp_ns: u64) {
        if timestamp_ns < self.now_ns {
            return;
        }
        loop {
            let mut best: Option<(usize, u64)> = None;
            for (i, reg) in self.listeners.iter().enumerate() {
                if reg.next_sample_ns <= timestamp_ns
                    && best.map_or(true, |(_, t)| reg.next_sample_ns < t)
                {
                    best = Some((i, reg.next_sample_ns));
                }
            }
            let Some((idx, t)) = best else { break };
            let event = make_event(self.listeners[idx].sensor, &self.profile, t);
            self.events_generated += 1;

            let reg = &mut self.listeners[idx];
            reg.next_sample_ns = t + reg.period_ns;
            if reg.batch_latency_ns == 0 {
                (reg.callback)(std::slice::from_ref(&event));
                self.batches_delivered += 1;
            } else {
                if reg.pending.is_empty() {
                    reg.pending_since_ns = t;
                }
                reg.pending.push(event);
                let batch_full = reg.pending.len() >= MAX_BATCH_EVENTS;
                let latency_elapsed = t.saturating_sub(reg.pending_since_ns) >= reg.batch_latency_ns;
                if batch_full || latency_elapsed {
                    self.deliver_pending(idx);
                }
            }
            self.now_ns = t;
        }
        self.now_ns = timestamp_ns;
        for idx in 0..self.listeners.len() {
            let reg = &self.listeners[idx];
            if !reg.pending.is_empty()
                && reg.batch_latency_ns > 0
                && timestamp_ns.saturating_sub(reg.pending_since_ns) >= reg.batch_latency_ns
            {
                self.deliver_pending(idx);
            }
        }
    }

    /// Advance the clock by `delta_ns`.
    pub fn advance_by(&mut self, delta_ns: u64) {
        self.advance_to(self.now_ns.saturating_add(delta_ns));
    }

    /// Deliver the pending batch of one listener immediately.
    /// Returns the number of events delivered.
    pub fn flush(&mut self, id: ListenerId) -> usize {
        if let Some(idx) = self.listeners.iter().position(|r| r.id == id) {
            return self.deliver_pending(idx);
        }
        0
    }

    /// Deliver every pending batch immediately. Returns the total number of
    /// events delivered.
    pub fn flush_all(&mut self) -> usize {
        let mut total = 0;
        for idx in 0..self.listeners.len() {
            total += self.deliver_pending(idx);
        }
        total
    }

    fn deliver_pending(&mut self, idx: usize) -> usize {
        let reg = &mut self.listeners[idx];
        if reg.pending.is_empty() {
            return 0;
        }
        let batch = std::mem::take(&mut reg.pending);
        let count = batch.len();
        (reg.callback)(&batch);
        reg.pending_since_ns = 0;
        self.batches_delivered += 1;
        count
    }
}

/// Detects phone shakes from accelerometer samples: the linear acceleration
/// (sample minus a low-pass gravity estimate) must exceed `threshold_g` for
/// `required_hits` samples within `window_ns`, and detections are spaced by
/// at least `cooldown_ns`.
#[derive(Clone, Debug)]
pub struct ShakeDetector {
    threshold_g: f32,
    required_hits: usize,
    window_ns: u64,
    cooldown_ns: u64,
    gravity_estimate: [f32; 3],
    initialized: bool,
    hit_times: Vec<u64>,
    last_shake_ns: Option<u64>,
}

impl Default for ShakeDetector {
    fn default() -> ShakeDetector {
        ShakeDetector::new()
    }
}

impl ShakeDetector {
    /// Defaults: threshold 1.5 g, 3 hits within 500 ms, 1 s cooldown.
    pub fn new() -> ShakeDetector {
        ShakeDetector::with_params(1.5, 3, 500_000_000, 1_000_000_000)
    }

    pub fn with_params(
        threshold_g: f32,
        required_hits: usize,
        window_ns: u64,
        cooldown_ns: u64,
    ) -> ShakeDetector {
        ShakeDetector {
            threshold_g,
            required_hits: required_hits.max(1),
            window_ns,
            cooldown_ns,
            gravity_estimate: [0.0; 3],
            initialized: false,
            hit_times: Vec::new(),
            last_shake_ns: None,
        }
    }

    pub fn reset(&mut self) {
        self.gravity_estimate = [0.0; 3];
        self.initialized = false;
        self.hit_times.clear();
        self.last_shake_ns = None;
    }

    /// Feed one accelerometer sample (m/s^2); returns true when this sample
    /// completes a shake detection.
    pub fn on_sample(&mut self, timestamp_ns: u64, accel: [f32; 3]) -> bool {
        if !self.initialized {
            self.gravity_estimate = accel;
            self.initialized = true;
            return false;
        }
        let linear = [
            accel[0] - self.gravity_estimate[0],
            accel[1] - self.gravity_estimate[1],
            accel[2] - self.gravity_estimate[2],
        ];
        let magnitude = (linear[0] * linear[0] + linear[1] * linear[1] + linear[2] * linear[2]).sqrt()
            / GRAVITY_EARTH;

        const ALPHA: f32 = 0.1;
        for i in 0..3 {
            self.gravity_estimate[i] += ALPHA * (accel[i] - self.gravity_estimate[i]);
        }

        if magnitude < self.threshold_g {
            return false;
        }
        self.hit_times.push(timestamp_ns);
        let cutoff = timestamp_ns.saturating_sub(self.window_ns);
        self.hit_times.retain(|&t| t >= cutoff);
        if self.hit_times.len() < self.required_hits {
            return false;
        }
        if let Some(last) = self.last_shake_ns {
            if timestamp_ns.saturating_sub(last) < self.cooldown_ns {
                return false;
            }
        }
        self.last_shake_ns = Some(timestamp_ns);
        self.hit_times.clear();
        true
    }

    /// Feed a sensor event; non-accelerometer events are ignored.
    pub fn on_event(&mut self, event: &SensorEvent) -> bool {
        event.sensor == SensorType::Accelerometer && self.on_sample(event.timestamp_ns, event.values)
    }
}
