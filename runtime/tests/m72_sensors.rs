// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.2 sensor simulation tests. The module is compiled straight from
//! `src/sensors.rs` so the tests run before `lib.rs` registers it.

#[path = "../src/sensors.rs"]
mod sensors;

use sensors::*;
use std::cell::RefCell;
use std::rc::Rc;

const MS: u64 = 1_000_000;

fn approx(a: f32, b: f32, tol: f32) {
    assert!(
        (a - b).abs() <= tol,
        "expected {a} ≈ {b} (tol {tol}, diff {})",
        (a - b).abs()
    );
}

fn approx3(a: [f32; 3], b: [f32; 3], tol: f32) {
    for i in 0..3 {
        approx(a[i], b[i], tol);
    }
}

fn angle_delta_deg(a: f32, b: f32) -> f32 {
    let d = (a.to_degrees() - b.to_degrees()) % 360.0;
    let d = if d > 180.0 { d - 360.0 } else if d < -180.0 { d + 360.0 } else { d };
    d.abs()
}

#[test]
fn accelerometer_static_gravity_profiles() {
    let flat = accelerometer_sample(&MotionProfile::still(), 0);
    approx3(flat, [0.0, 0.0, GRAVITY_EARTH], 1e-4);

    let pitched = MotionProfile::still().with_orientation_deg(0.0, 30.0, 0.0);
    let v = accelerometer_sample(&pitched, 5 * MS);
    approx3(
        v,
        [0.0, GRAVITY_EARTH * 0.5, GRAVITY_EARTH * 0.866_025_4],
        1e-4,
    );

    let rolled = MotionProfile::still().with_orientation_deg(0.0, 0.0, 45.0);
    let v = accelerometer_sample(&rolled, 0);
    approx3(
        v,
        [
            -GRAVITY_EARTH * std::f32::consts::FRAC_1_SQRT_2,
            0.0,
            GRAVITY_EARTH * std::f32::consts::FRAC_1_SQRT_2,
        ],
        1e-4,
    );

    // Azimuth must not change the gravity vector on a flat device.
    let rotated = accelerometer_sample(
        &MotionProfile::still().with_orientation_deg(123.0, 0.0, 0.0),
        0,
    );
    approx3(rotated, [0.0, 0.0, GRAVITY_EARTH], 1e-4);

    // Magnitude is always 1 g regardless of orientation.
    for (az, pitch, roll) in [(20.0, 15.0, -10.0), (-140.0, -50.0, 35.0), (75.0, 0.0, 60.0)] {
        let p = MotionProfile::still().with_orientation_deg(az, pitch, roll);
        let v = accelerometer_sample(&p, 0);
        approx((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(), GRAVITY_EARTH, 1e-3);
    }
}

#[test]
fn gyroscope_rotation_profile() {
    approx3(gyroscope_sample(&MotionProfile::still(), 0), [0.0; 3], 1e-6);

    let p = MotionProfile::rotating(90.0f32.to_radians());
    let v = gyroscope_sample(&p, 0);
    approx3(v, [0.0, 0.0, 90.0f32.to_radians()], 1e-5);

    let p = MotionProfile::still().with_rotation_dps(45.0).with_rotation_axis(45.0f32.to_radians(), [1.0, 1.0, 0.0]);
    let v = gyroscope_sample(&p, 1_000 * MS);
    let s = 45.0f32.to_radians() * std::f32::consts::FRAC_1_SQRT_2;
    approx3(v, [s, s, 0.0], 1e-5);

    // Rotation is constant over time.
    approx3(gyroscope_sample(&p, 0), gyroscope_sample(&p, 7_000 * MS), 1e-6);
}

#[test]
fn magnetometer_profiles_rotate_with_orientation() {
    let p = MotionProfile::still();
    let v = magnetometer_sample(&p, 0);
    approx3(v, [0.0, 22.0, -42.0], 1e-4);

    // Turning the device 90° of azimuth swings the horizontal field into X
    // (device right points south, so the reading is -22 µT).
    let p = MotionProfile::still().with_orientation_deg(90.0, 0.0, 0.0);
    let v = magnetometer_sample(&p, 0);
    approx3(v, [-22.0, 0.0, -42.0], 1e-3);

    // Field strength is preserved under any orientation.
    let expected = (22.0f32 * 22.0 + 42.0 * 42.0).sqrt();
    for (az, pitch, roll) in [(0.0, 0.0, 0.0), (30.0, 20.0, 10.0), (-100.0, -40.0, 25.0)] {
        let p = MotionProfile::still().with_orientation_deg(az, pitch, roll);
        let v = magnetometer_sample(&p, 3 * MS);
        approx((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(), expected, 1e-2);
    }

    // Custom earth field.
    let p = MotionProfile::still().with_earth_field([1.0, 2.0, 3.0]);
    approx3(magnetometer_sample(&p, 0), [1.0, 2.0, 3.0], 1e-5);
}

#[test]
fn light_proximity_and_value_counts() {
    let p = MotionProfile::still().with_light(12.5).with_proximity(0.0);
    approx(light_sample(&p, 0), 12.5, 1e-6);
    approx(proximity_sample(&p, 0), 0.0, 1e-6);

    let p = MotionProfile::still().with_light(-5.0).with_proximity(5.0);
    approx(light_sample(&p, 0), 0.0, 1e-6);
    approx(proximity_sample(&p, 0), 5.0, 1e-6);

    let p = MotionProfile::still().with_light(100.0).with_proximity(3.0);
    assert_eq!(sample_values(SensorType::Light, &p, 0), [100.0, 0.0, 0.0]);
    assert_eq!(sample_values(SensorType::Proximity, &p, 0), [3.0, 0.0, 0.0]);

    assert_eq!(SensorType::Accelerometer.value_count(), 3);
    assert_eq!(SensorType::Gyroscope.value_count(), 3);
    assert_eq!(SensorType::Magnetometer.value_count(), 3);
    assert_eq!(SensorType::Light.value_count(), 1);
    assert_eq!(SensorType::Proximity.value_count(), 1);
    assert_eq!(SensorType::ALL.len(), 5);

    let ev = make_event(SensorType::Light, &p, 42);
    assert_eq!(ev.value_count(), 1);
    assert_eq!(ev.timestamp_ns, 42);
    assert_eq!(ev.accuracy, Accuracy::High);
    assert_eq!(ev.accuracy.as_i32(), 3);
}

#[test]
fn deterministic_noise_is_seeded_and_bounded() {
    let clean = MotionProfile::still();
    assert_eq!(accelerometer_sample(&clean, 7 * MS), accelerometer_sample(&clean, 7 * MS));
    approx3(accelerometer_sample(&clean, 7 * MS), [0.0, 0.0, GRAVITY_EARTH], 1e-6);

    let noisy = MotionProfile::still().with_noise(1.0).with_seed(7);
    let a = accelerometer_sample(&noisy, 7 * MS);
    let b = accelerometer_sample(&noisy, 7 * MS);
    assert_eq!(a, b, "same seed + timestamp must reproduce the same sample");
    assert_ne!(a, accelerometer_sample(&noisy, 8 * MS));

    // Noise stays within one nominal noise step of the clean signal.
    for t in 0..50u64 {
        let v = accelerometer_sample(&noisy, t * MS);
        approx(v[0], 0.0, ACCEL_NOISE_G + 1e-5);
        approx(v[1], 0.0, ACCEL_NOISE_G + 1e-5);
        approx(v[2], GRAVITY_EARTH, ACCEL_NOISE_G + 1e-5);
    }
    for t in 0..20u64 {
        let g = gyroscope_sample(&noisy, t * MS);
        for c in g {
            approx(c, 0.0, GYRO_NOISE_RAD_S + 1e-5);
        }
        let l = light_sample(&noisy, t * MS);
        approx(l, 320.0, LIGHT_NOISE_LUX + 1e-4);
    }
    // Proximity is unaffected by noise.
    approx(proximity_sample(&noisy, 3 * MS), 5.0, 1e-6);

    // A different seed yields a different noise sequence.
    let other = MotionProfile::still().with_noise(1.0).with_seed(8);
    assert_ne!(accelerometer_sample(&other, 7 * MS), a);

    // Noise scale 0 keeps the signal clean.
    approx3(accelerometer_sample(&MotionProfile::still().with_noise(0.0), 7 * MS), [0.0, 0.0, GRAVITY_EARTH], 1e-6);
}

#[test]
fn orientation_matrix_roundtrips_through_sensors() {
    let cases = [
        (0.0, 0.0, 0.0),
        (90.0, 0.0, 0.0),
        (-120.0, 0.0, 0.0),
        (0.0, 30.0, 0.0),
        (0.0, -45.0, 0.0),
        (0.0, 0.0, 25.0),
        (0.0, 0.0, -40.0),
        (30.0, 20.0, 10.0),
        (200.0, -35.0, -15.0),
        (-75.0, 15.0, -25.0),
        (120.0, 40.0, 30.0),
        (-10.0, -60.0, 50.0),
    ];
    for (az, pitch, roll) in cases {
        let profile = MotionProfile::still().with_orientation_deg(az, pitch, roll);
        let gravity = accelerometer_sample(&profile, 0);
        let mag = magnetometer_sample(&profile, 0);
        let expected = Orientation::from_degrees(az, pitch, roll);

        let derived = derive_orientation(gravity, mag).expect("orientation");
        let d_az = angle_delta_deg(derived.azimuth, expected.azimuth);
        assert!(d_az < 0.05, "azimuth {az}: got {} err {d_az}", derived.azimuth.to_degrees());
        approx(derived.pitch.to_degrees(), pitch, 0.05);
        approx(derived.roll.to_degrees(), roll, 0.05);

        let r = get_rotation_matrix(gravity, mag).expect("matrix");
        let expected_r = expected.rotation_matrix();
        for i in 0..3 {
            approx3(r[i], expected_r[i], 1e-3);
        }
        let o = get_orientation(&r);
        approx(o.pitch, expected.pitch, 1e-3);
    }
}

#[test]
fn rotation_matrix_is_orthonormal_and_orientation_is_stable_over_time() {
    let p = MotionProfile::still()
        .with_orientation_deg(40.0, 25.0, -30.0)
        .with_rotation_dps(60.0);
    let w = p.orientation.rotation_matrix();
    for i in 0..3 {
        for j in 0..3 {
            let dot: f32 = (0..3).map(|k| w[i][k] * w[j][k]).sum();
            approx(dot, if i == j { 1.0 } else { 0.0 }, 1e-5);
        }
    }
    // Rotation only shows up on the gyroscope; gravity/mag stay fixed.
    assert_eq!(
        accelerometer_sample(&p, 0),
        accelerometer_sample(&p, 2_000 * MS)
    );
    let o = derive_orientation(accelerometer_sample(&p, 0), magnetometer_sample(&p, 0)).unwrap();
    approx(o.pitch.to_degrees(), 25.0, 0.05);
    approx(o.roll.to_degrees(), -30.0, 0.05);
    assert!(angle_delta_deg(o.azimuth, p.orientation.azimuth) < 0.05);
}

#[test]
fn degenerate_sensor_inputs_yield_no_orientation() {
    // Free fall: gravity magnitude far below 1 g.
    assert!(get_rotation_matrix([0.0, 0.0, 0.5], [0.0, 22.0, -42.0]).is_none());
    assert!(derive_orientation([0.0, 0.0, 0.0], [0.0, 22.0, -42.0]).is_none());
    // Magnetic field parallel to gravity: no east component.
    assert!(get_rotation_matrix([0.0, 0.0, GRAVITY_EARTH], [0.0, 0.0, 47.0]).is_none());
    assert!(derive_orientation([0.0, 0.0, GRAVITY_EARTH], [0.0, 0.0, -47.0]).is_none());
}

#[test]
fn register_emits_samples_at_the_requested_delay() {
    let mut mgr = SensorManager::new(MotionProfile::still());
    let got: Rc<RefCell<Vec<SensorEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = got.clone();
    let id = mgr.register_listener(SensorType::Accelerometer, SENSOR_DELAY_UI, 0, move |batch| {
        sink.borrow_mut().extend_from_slice(batch);
    });
    assert_eq!(id, 1);
    assert_eq!(mgr.listeners().len(), 1);
    let reg = mgr.registration(id).unwrap();
    assert_eq!(reg.delay_us, SENSOR_DELAY_UI);
    assert_eq!(reg.period_ns, 60 * MS);
    assert_eq!(reg.next_sample_ns, 60 * MS);

    mgr.advance_to(300 * MS);
    let events = got.borrow();
    let times: Vec<u64> = events.iter().map(|e| e.timestamp_ns).collect();
    assert_eq!(times, vec![60 * MS, 120 * MS, 180 * MS, 240 * MS, 300 * MS]);
    assert!(events.iter().all(|e| e.sensor == SensorType::Accelerometer));
    approx3(events[0].values, [0.0, 0.0, GRAVITY_EARTH], 1e-4);
    assert_eq!(mgr.events_generated, 5);
    assert_eq!(mgr.batches_delivered, 5);
    assert_eq!(mgr.now_ns(), 300 * MS);

    // Advancing without reaching the next deadline produces nothing.
    mgr.advance_to(330 * MS);
    assert_eq!(got.borrow().len(), 5);
    // advacing to an earlier timestamp is a no-op.
    mgr.advance_to(100 * MS);
    assert_eq!(mgr.now_ns(), 330 * MS);
    assert_eq!(got.borrow().len(), 5);
}

#[test]
fn advance_by_and_sample_now() {
    let mut mgr = SensorManager::new(MotionProfile::still().with_light(50.0));
    let got = Rc::new(RefCell::new(0usize));
    let sink = got.clone();
    mgr.register_listener(SensorType::Light, SENSOR_DELAY_NORMAL, 0, move |batch| {
        *sink.borrow_mut() += batch.len();
    });
    mgr.advance_by(1_000 * MS);
    assert_eq!(*got.borrow(), 5, "1s at 200ms period");
    assert_eq!(mgr.now_ns(), 1_000 * MS);

    let ev = mgr.sample_now(SensorType::Light);
    assert_eq!(ev.timestamp_ns, 1_000 * MS);
    approx(ev.values[0], 50.0, 1e-6);
    assert_eq!(mgr.events_generated, 5, "sample_now does not count as an emitted event");
}

#[test]
fn unregister_stops_delivery() {
    let mut mgr = SensorManager::new(MotionProfile::still());
    let got = Rc::new(RefCell::new(Vec::new()));
    let sink = got.clone();
    let id = mgr.register_listener(SensorType::Accelerometer, SENSOR_DELAY_GAME, 0, move |batch| {
        sink.borrow_mut().extend_from_slice(batch);
    });
    mgr.advance_to(45 * MS);
    assert_eq!(got.borrow().len(), 2);

    assert!(mgr.unregister_listener(id));
    assert!(!mgr.unregister_listener(id));
    assert!(mgr.listeners().is_empty());

    mgr.advance_to(200 * MS);
    assert_eq!(got.borrow().len(), 2);
    assert_eq!(mgr.now_ns(), 200 * MS);
}

#[test]
fn fastest_delay_uses_min_period() {
    let mut mgr = SensorManager::new(MotionProfile::still());
    let got = Rc::new(RefCell::new(Vec::new()));
    let sink = got.clone();
    let id = mgr.register_listener(SensorType::Gyroscope, SENSOR_DELAY_FASTEST, 0, move |batch| {
        sink.borrow_mut().extend_from_slice(batch);
    });
    assert_eq!(mgr.registration(id).unwrap().period_ns, MIN_SAMPLE_PERIOD_NS);
    mgr.advance_to(10 * MS);
    assert_eq!(got.borrow().len(), 10);
    let events = got.borrow();
    for (i, ev) in events.iter().enumerate() {
        assert_eq!(ev.timestamp_ns, (i as u64 + 1) * MS);
    }
}

#[test]
fn multiple_listeners_are_interleaved_in_timestamp_order() {
    let mut mgr = SensorManager::new(MotionProfile::still());
    let order = Rc::new(RefCell::new(Vec::new()));
    let s1 = order.clone();
    let s2 = order.clone();
    mgr.register_listener(SensorType::Accelerometer, SENSOR_DELAY_GAME, 0, move |batch| {
        for ev in batch {
            s1.borrow_mut().push((ev.timestamp_ns / MS, ev.sensor));
        }
    });
    mgr.register_listener(SensorType::Light, 50_000, 0, move |batch| {
        for ev in batch {
            s2.borrow_mut().push((ev.timestamp_ns / MS, ev.sensor));
        }
    });

    mgr.advance_to(200 * MS);
    let got = order.borrow();
    // 20, 40, 60, ... from accel; 50, 100, 150, 200 from light.
    let times: Vec<u64> = got.iter().map(|(t, _)| *t).collect();
    let mut sorted = times.clone();
    sorted.sort();
    assert_eq!(times, sorted, "events must be delivered in timestamp order");
    assert_eq!(
        got.clone(),
        vec![
            (20, SensorType::Accelerometer),
            (40, SensorType::Accelerometer),
            (50, SensorType::Light),
            (60, SensorType::Accelerometer),
            (80, SensorType::Accelerometer),
            (100, SensorType::Accelerometer),
            (100, SensorType::Light),
            (120, SensorType::Accelerometer),
            (140, SensorType::Accelerometer),
            (150, SensorType::Light),
            (160, SensorType::Accelerometer),
            (180, SensorType::Accelerometer),
            (200, SensorType::Accelerometer),
            (200, SensorType::Light),
        ]
    );
}

#[test]
fn batching_groups_events_until_max_report_latency() {
    let mut mgr = SensorManager::new(MotionProfile::still());
    let batches: Rc<RefCell<Vec<Vec<u64>>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = batches.clone();
    let id = mgr.register_listener(SensorType::Accelerometer, SENSOR_DELAY_GAME, 100_000, move |batch| {
        sink.borrow_mut().push(batch.iter().map(|e| e.timestamp_ns).collect());
    });
    assert_eq!(mgr.registration(id).unwrap().batch_latency_ns, 100 * MS);

    mgr.advance_to(1_080 * MS);
    let got = batches.borrow();
    // 20ms period, 100ms latency: the first batch closes at 120ms with the
    // samples from 20..120, so every full batch holds 6 events.
    assert_eq!(got.len(), 9);
    for batch in got.iter() {
        assert_eq!(batch.len(), 6, "batch {batch:?}");
        for w in batch.windows(2) {
            assert_eq!(w[1] - w[0], 20 * MS);
        }
    }
    assert_eq!(got[0][0], 20 * MS);
    assert_eq!(got[1][0], 140 * MS);
    assert_eq!(got[8][5], 1_080 * MS);
    assert_eq!(mgr.events_generated, 54);
    assert_eq!(mgr.batches_delivered, 9);
    assert_eq!(mgr.pending_count(id), 0);
}

#[test]
fn pending_batch_waits_for_latency_then_flushes_at_end_of_advance() {
    let mut mgr = SensorManager::new(MotionProfile::still());
    let batches: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = batches.clone();
    let id = mgr.register_listener(SensorType::Accelerometer, SENSOR_DELAY_GAME, 250_000, move |batch| {
        sink.borrow_mut().push(batch.len());
    });
    // 5 samples at 20..100ms, none reach the 250ms report latency yet.
    mgr.advance_to(100 * MS);
    assert!(batches.borrow().is_empty());
    assert_eq!(mgr.pending_count(id), 5);

    // The batch opened at 20ms closes once a sample lands 250ms later:
    // samples 20..280 arrive by 280ms (14 events).
    mgr.advance_to(280 * MS);
    assert_eq!(*batches.borrow(), vec![14]);
    assert_eq!(mgr.pending_count(id), 0);

    // A slower sensor shows the end-of-advance flush: with a 200ms period
    // and 50ms latency the single pending event is delivered when the clock
    // reaches its deadline even though no new sample is due.
    let mut mgr = SensorManager::new(MotionProfile::still());
    let delivered: Rc<RefCell<Vec<u64>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = delivered.clone();
    mgr.register_listener(SensorType::Accelerometer, SENSOR_DELAY_NORMAL, 50_000, move |batch| {
        sink.borrow_mut().extend(batch.iter().map(|e| e.timestamp_ns));
    });
    mgr.advance_to(200 * MS);
    assert!(delivered.borrow().is_empty());
    assert_eq!(mgr.pending_count(1), 1);
    mgr.advance_to(240 * MS);
    assert!(delivered.borrow().is_empty());
    mgr.advance_to(250 * MS);
    assert_eq!(*delivered.borrow(), vec![200 * MS]);
    assert_eq!(mgr.pending_count(1), 0);
}

#[test]
fn flush_delivers_pending_batch_immediately() {
    let mut mgr = SensorManager::new(MotionProfile::still());
    let batches: Rc<RefCell<Vec<Vec<u64>>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = batches.clone();
    let id = mgr.register_listener(SensorType::Accelerometer, SENSOR_DELAY_GAME, 1_000_000, move |batch| {
        sink.borrow_mut().push(batch.iter().map(|e| e.timestamp_ns).collect());
    });
    mgr.advance_to(100 * MS);
    assert!(batches.borrow().is_empty());
    assert_eq!(mgr.pending_count(id), 5);

    assert_eq!(mgr.flush(id), 5);
    assert_eq!(batches.borrow().len(), 1);
    assert_eq!(batches.borrow()[0], vec![20 * MS, 40 * MS, 60 * MS, 80 * MS, 100 * MS]);
    assert_eq!(mgr.pending_count(id), 0);

    // Flushing an empty batch or unknown id is a no-op.
    assert_eq!(mgr.flush(id), 0);
    assert_eq!(mgr.flush(999), 0);
    assert_eq!(mgr.batches_delivered, 1);

    // flush_all covers every listener.
    let id2 = mgr.register_listener(SensorType::Light, SENSOR_DELAY_NORMAL, 1_000_000, |_| {});
    mgr.advance_to(500 * MS);
    // Accel resumed at 120ms and ran to 500ms (20 samples); light sampled
    // at 300ms and 500ms (2 samples).
    assert_eq!(mgr.pending_count(id), 20);
    assert_eq!(mgr.pending_count(id2), 2);
    assert_eq!(mgr.flush_all(), 22);
    assert_eq!(mgr.pending_count(id), 0);
    assert_eq!(mgr.pending_count(id2), 0);
}

#[test]
fn oversized_batch_is_delivered_at_max_batch_events() {
    let mut mgr = SensorManager::new(MotionProfile::still());
    let batches: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = batches.clone();
    mgr.register_listener(SensorType::Accelerometer, SENSOR_DELAY_FASTEST, 10_000_000, move |batch| {
        sink.borrow_mut().push(batch.len());
    });
    // 1ms period for 100ms: 100 samples => one full 64-event batch plus 36
    // left pending until flushed or the latency deadline passes.
    mgr.advance_to(100 * MS);
    assert_eq!(*batches.borrow(), vec![MAX_BATCH_EVENTS]);
    assert_eq!(mgr.pending_count(1), 36);
    assert_eq!(mgr.flush(1), 36);
    assert_eq!(*batches.borrow(), vec![MAX_BATCH_EVENTS, 36]);
    assert_eq!(mgr.events_generated, 100);
}

#[test]
fn profile_update_changes_subsequent_samples() {
    let mut mgr = SensorManager::new(MotionProfile::still());
    let got: Rc<RefCell<Vec<SensorEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = got.clone();
    mgr.register_listener(SensorType::Accelerometer, SENSOR_DELAY_GAME, 0, move |batch| {
        sink.borrow_mut().extend_from_slice(batch);
    });
    mgr.advance_to(100 * MS);
    assert_eq!(got.borrow().len(), 5);

    let mut shake = MotionProfile::shaking(2.0, 3.0);
    shake.noise_scale = 0.0;
    mgr.set_profile(shake);
    mgr.advance_to(400 * MS);
    let events = got.borrow();
    assert!(events.len() > 5);
    // Still flat gravity on Z, but X now oscillates around zero.
    let max_x = events[5..].iter().map(|e| e.values[0].abs()).fold(0.0f32, f32::max);
    assert!(max_x > GRAVITY_EARTH, "shake should push X past 1 g, got {max_x}");
    for ev in &events[5..] {
        approx(ev.values[2], GRAVITY_EARTH, 1e-3);
    }
}

#[test]
fn shake_detector_ignores_static_and_detects_shaking() {
    // Static, flat or tilted: never fires.
    for profile in [
        MotionProfile::still(),
        MotionProfile::still().with_orientation_deg(25.0, 15.0, -10.0),
    ] {
        let mut det = ShakeDetector::new();
        for i in 1..=40u64 {
            let t = i * 50 * MS;
            assert!(!det.on_sample(t, accelerometer_sample(&profile, t)));
        }
    }

    // Shaking at 2 g / 3 Hz sampled every 60ms triggers within 500 ms.
    let shake = MotionProfile::shaking(2.0, 3.0);
    let mut det = ShakeDetector::new();
    let mut triggers = Vec::new();
    for i in 1..=40u64 {
        let t = i * 60 * MS;
        if det.on_sample(t, accelerometer_sample(&shake, t)) {
            triggers.push(t);
        }
    }
    assert!(!triggers.is_empty(), "shake profile must trigger the detector");
    assert!(triggers[0] <= 500 * MS, "first shake at {:?}", triggers[0]);
    // Cooldown of 1s spaces detections.
    for w in triggers.windows(2) {
        assert!(w[1] - w[0] >= 1_000 * MS, "cooldown violated: {w:?}");
    }
    assert!(triggers.len() <= 3, "too many detections in 2.4s: {triggers:?}");

    // A tilted device that is also shaken still triggers.
    let tilted_shake = MotionProfile::shaking(2.0, 3.0).with_orientation_deg(30.0, 20.0, 0.0);
    let mut det = ShakeDetector::new();
    let mut fired = false;
    for i in 1..=15u64 {
        fired |= det.on_sample(i * 60 * MS, accelerometer_sample(&tilted_shake, i * 60 * MS));
    }
    assert!(fired, "tilted shake must still trigger");
}

#[test]
fn shake_detector_requires_sustained_impulses_within_window() {
    let mut det = ShakeDetector::with_params(1.5, 3, 200_000_000, 500_000_000);
    let g = GRAVITY_EARTH;
    let base = [0.0, 0.0, g];

    // One isolated impulse is not a shake.
    assert!(!det.on_sample(0, base));
    assert!(!det.on_sample(20 * MS, [3.0 * g, 0.0, g]));
    assert!(!det.on_sample(40 * MS, base));
    assert!(!det.on_sample(60 * MS, base));

    // Three hits spread wider than the 200ms window never accumulate.
    assert!(!det.on_sample(100 * MS, [3.0 * g, 0.0, g]));
    assert!(!det.on_sample(200 * MS, base));
    assert!(!det.on_sample(250 * MS, [3.0 * g, 0.0, g]));
    assert!(!det.on_sample(300 * MS, base));
    assert!(!det.on_sample(400 * MS, [3.0 * g, 0.0, g]));

    // Three hits inside the window trigger; the next ones inside the
    // cooldown are suppressed.
    det.reset();
    assert!(!det.on_sample(1_000 * MS, base));
    assert!(!det.on_sample(1_020 * MS, [3.0 * g, 0.0, g]));
    assert!(!det.on_sample(1_040 * MS, [3.0 * g, 0.0, g]));
    assert!(det.on_sample(1_060 * MS, [3.0 * g, 0.0, g]));
    assert!(!det.on_sample(1_080 * MS, [3.0 * g, 0.0, g]));
    assert!(!det.on_sample(1_100 * MS, [3.0 * g, 0.0, g]));
    assert!(!det.on_sample(1_120 * MS, [3.0 * g, 0.0, g]));
    assert!(!det.on_sample(1_140 * MS, [3.0 * g, 0.0, g]));
}

#[test]
fn shake_detector_on_event_filters_sensor_type() {
    let mut det = ShakeDetector::new();
    let shake = MotionProfile::shaking(2.0, 3.0);
    let mut fired = false;
    for i in 1..=20u64 {
        let t = i * 60 * MS;
        let accel = make_event(SensorType::Accelerometer, &shake, t);
        let light = make_event(SensorType::Light, &shake, t);
        // Light events are ignored without disturbing state.
        assert!(!det.on_event(&light));
        fired |= det.on_event(&accel);
    }
    assert!(fired);
}

#[test]
fn end_to_end_manager_with_orientation_and_shake_detector() {
    // A SensorManager listener feeds accelerometer batches into a
    // ShakeDetector; orientation comes from derived gravity + magnetometer.
    let profile = MotionProfile::shaking(2.0, 3.0).with_orientation_deg(20.0, 10.0, -5.0);
    let mut mgr = SensorManager::new(profile);
    let detector = Rc::new(RefCell::new(ShakeDetector::new()));
    let shaken = Rc::new(RefCell::new(Vec::new()));
    let det_sink = detector.clone();
    let shake_sink = shaken.clone();
    mgr.register_listener(SensorType::Accelerometer, 50_000, 100_000, move |batch| {
        let mut d = det_sink.borrow_mut();
        for ev in batch {
            if d.on_event(ev) {
                shake_sink.borrow_mut().push(ev.timestamp_ns);
            }
        }
    });
    mgr.advance_to(2_500 * MS);
    assert!(!shaken.borrow().is_empty(), "shake detected through the manager");
    assert!(shaken.borrow()[0] <= 600 * MS);

    let still = MotionProfile::still().with_orientation_deg(20.0, 10.0, -5.0);
    let o = derive_orientation(
        accelerometer_sample(&still, 0),
        magnetometer_sample(&still, 0),
    )
    .expect("orientation");
    approx(o.pitch.to_degrees(), 10.0, 0.05);
    approx(o.roll.to_degrees(), -5.0, 0.05);
    assert!(angle_delta_deg(o.azimuth, still.orientation.azimuth) < 0.05);
}
