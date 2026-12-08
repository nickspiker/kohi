//! Android's sensors as physical sources: every one an application reads with no permission asked, each axis its own source.
//! Thru the NDK's C sensor interface (ASensorManager, ASensorEventQueue, ALooper in libandroid), declared here; no JNI and no Java, so any thread can call it.
//! Compiled and linked against the NDK; never run on a device.
//!
//! # Which sensors need a permission
//!
//! Used here, none needing a permission (they have no required permission in the sensor service, whose `canAccessSensor` answers true for a sensor with none):
//! - accelerometer (type 1) and accelerometer uncalibrated (35)
//! - gyroscope (4) and gyroscope uncalibrated (16)
//! - magnetic field (2) and magnetic field uncalibrated (14)
//! - pressure (6)
//! - ambient temperature (13)
//! - relative humidity (12)
//! - light (5)
//! - proximity (8)
//!
//! Needing no permission and left out by choice:
//! - gravity (9), linear acceleration (10), rotation vector (11), game rotation vector (15), geomagnetic rotation vector (20), heading (42): each is computed from the accelerometer, gyroscope and magnetometer readings already taken, so it holds no noise of its own and its credit would count theirs twice.
//! - significant motion (17), stationary detect (29), motion detect (30): one-shot triggers, an event at a gesture and nothing between.
//! - hinge angle (36), pose (28), the limited-axes kinds (38 to 41), low-latency off-body (34): not on a handset, or a fused or one-bit answer.
//!
//! Needing a permission, never opened here:
//! - heart rate (21) and heart beat (31): BODY_SENSORS, a runtime permission (android.permission.health.READ_HEART_RATE from SDK 36).
//! - step counter (19) and step detector (18): ACTIVITY_RECOGNITION, a runtime permission since Android 10.
//! - head tracker (37): "typically not available for apps to use".
//! - any accelerometer, gyroscope or magnetometer faster than 200 Hz: for an application targeting Android 12 (API 31) or later the rate is limited to 200 Hz unless it declares HIGH_SAMPLING_RATE_SENSORS, and with the user's microphone toggle off it is limited whatever is declared.
//!
//! So every sensor is asked for a reading each 5000 microseconds (200 Hz), the fastest that needs nothing.
//! A request faster than that from a debuggable application without the permission is refused outright (PERMISSION_DENIED), which is why the request is exactly the limit and not "fastest".
//! A sensor slower than 200 Hz is run at its own fastest by the sensor service, and an on-change sensor (light, proximity, on most devices temperature and humidity) reports when its value changes whatever period is asked.
//!
//! One more limit that is no permission: from Android 9 (API 28) an application in the background receives no sensor events, continuous or on-change.
//! `gather` then answers 0 and nothing is credited; gather in the foreground or from a foreground service.
//!
//! Relied on (read 2026-12-08):
//! - developer.android.com/reference/android/hardware/Sensor: the permission sentences of TYPE_HEART_RATE, TYPE_STEP_COUNTER, TYPE_STEP_DETECTOR, TYPE_HEAD_TRACKER; `getMinDelay` "capped at 5000 microseconds (200 Hz)" without HIGH_SAMPLING_RATE_SENSORS; "TYPE_PROXIMITY ... This is a wake up sensor".
//! - developer.android.com/develop/sensors-and-location/sensors/sensors_overview: "Sensor Rate-Limiting" (the 200 Hz limit, the microphone toggle) and "Only gather sensor data in the foreground" (Android 9).
//! - android.googlesource.com platform/frameworks/native services/sensorservice/SensorService.cpp: `canAccessSensor`, `isRateCappedBasedOnPermission`, `adjustSamplingPeriodBasedOnMicAndPermission` (the debuggable refusal).
//! - The NDK's own android/sensor.h and android/looper.h (r25c) for every declaration below.
//!
//! # Families
//!
//! A family is what shares its noise, and a guess that joins two chips only costs a family, where a guess that splits one chip would count one egg twice; so the guesses here join.
//! - "imu": accelerometer and gyroscope, one chip on nearly every handset.
//! - "magnetometer", "barometer": each its own chip.
//! - "climate": ambient temperature and relative humidity, one chip where a device has them.
//! - "optical": light and proximity, one chip behind the glass on most handsets.
//! - "sensor clock": the events' timestamps, which every sensor takes from the one sensor hub's clock.
//!
//! Of a calibrated and an uncalibrated kind of one chip only one is opened, the uncalibrated where the device has it: the two are the same readings less a bias, and both credited would be one noise counted twice.
//! The uncalibrated kinds' three bias values are an estimate computed from the readings, and are not fed.
//!
//! # What is fed
//!
//! Each axis is a source: the reading is the float's bit pattern (`f32::to_bits`), so nothing of its low bits is lost.
//! The timestamp (nanoseconds) of the first sensor opened in a chip's family is that chip's clock source in the "sensor clock" family; the other sensors of the chip are sampled on the same interrupt, so their timestamps are mixed and never credited.
//! A sensor's default is asked for as a non-wake-up sensor first, so a gather wakes nothing; a kind the device has only as a wake-up sensor (proximity, often) is opened as that, and wakes the device at a change for as long as the `Sensors` lives.

use crate::{Pool, Source};
use alloc::vec::Vec;
use core::ffi::{c_char, c_int, c_void, CStr};
use core::ptr;

#[repr(C)]
struct ASensorManager {
    _opaque: [u8; 0],
}
#[repr(C)]
struct ASensorEventQueue {
    _opaque: [u8; 0],
}
#[repr(C)]
struct ASensor {
    _opaque: [u8; 0],
}
#[repr(C)]
struct ALooper {
    _opaque: [u8; 0],
}

/// android/sensor.h's ASensorEvent, its unions taken as the sixteen floats that are their widest member.
#[repr(C)]
#[derive(Clone, Copy)]
struct ASensorEvent {
    version: i32,
    sensor: i32,
    kind: i32,
    reserved0: i32,
    timestamp: i64,
    data: [f32; 16],
    flags: u32,
    reserved1: [i32; 3],
}
// The header's layout: 16 bytes of words, the timestamp, 64 of data, 16 of flags and reserve.
const _: () = assert!(core::mem::size_of::<ASensorEvent>() == 16 + 8 + 64 + 16);

type LooperCallback = Option<unsafe extern "C" fn(c_int, c_int, *mut c_void) -> c_int>;

#[link(name = "android")]
extern "C" {
    fn ASensorManager_getInstanceForPackage(package: *const c_char) -> *mut ASensorManager;
    fn ASensorManager_getDefaultSensorEx(manager: *mut ASensorManager, kind: c_int, wake_up: bool) -> *const ASensor;
    fn ASensorManager_createEventQueue(manager: *mut ASensorManager, looper: *mut ALooper, ident: c_int, callback: LooperCallback, data: *mut c_void) -> *mut ASensorEventQueue;
    fn ASensorManager_destroyEventQueue(manager: *mut ASensorManager, queue: *mut ASensorEventQueue) -> c_int;
    fn ASensorEventQueue_registerSensor(queue: *mut ASensorEventQueue, sensor: *const ASensor, sampling_period_us: i32, max_batch_report_latency_us: i64) -> c_int;
    fn ASensorEventQueue_disableSensor(queue: *mut ASensorEventQueue, sensor: *const ASensor) -> c_int;
    fn ASensorEventQueue_getEvents(queue: *mut ASensorEventQueue, events: *mut ASensorEvent, count: usize) -> isize;
    fn ALooper_prepare(opts: c_int) -> *mut ALooper;
    fn ALooper_acquire(looper: *mut ALooper);
    fn ALooper_release(looper: *mut ALooper);
    fn ALooper_pollOnce(timeout_ms: c_int, out_fd: *mut c_int, out_events: *mut c_int, out_data: *mut *mut c_void) -> c_int;
}

/// ALOOPER_PREPARE_ALLOW_NON_CALLBACKS: the queue is read by its caller after a poll, not by a callback.
const ALLOW_NON_CALLBACKS: c_int = 1 << 0;
/// What a poll answers when this queue has events; any number from 0 up, and nothing here reads it back.
const IDENT: c_int = 1 << 4;
/// The period asked of every sensor, microseconds: 200 Hz, the platform's limit without HIGH_SAMPLING_RATE_SENSORS (the header above), so not a knob of ours.
const PERIOD_US: i32 = 5000;
/// Events taken from the queue a call: 2^4.
const BATCH: usize = 1 << 4;

/// One sensor type as a chip may be had, and its axes' names.
struct Kind {
    kind: c_int,
    axes: &'static [&'static str],
}

/// One thing measured: its kinds in the order they are tried (the first found is the one opened), its family, and its clock's name.
struct Chip {
    kinds: &'static [Kind],
    family: &'static str,
    clock: &'static str,
}

const CLOCK_FAMILY: &str = "sensor clock";

/// Every sensor opened, in the order tried.
const CHIPS: &[Chip] = &[
    Chip {
        kinds: &[
            Kind { kind: 35, axes: &["accelerometer x, uncalibrated", "accelerometer y, uncalibrated", "accelerometer z, uncalibrated"] },
            Kind { kind: 1, axes: &["accelerometer x", "accelerometer y", "accelerometer z"] },
        ],
        family: "imu",
        clock: "imu clock",
    },
    Chip {
        kinds: &[
            Kind { kind: 16, axes: &["gyroscope x, uncalibrated", "gyroscope y, uncalibrated", "gyroscope z, uncalibrated"] },
            Kind { kind: 4, axes: &["gyroscope x", "gyroscope y", "gyroscope z"] },
        ],
        family: "imu",
        clock: "imu clock",
    },
    Chip {
        kinds: &[
            Kind { kind: 14, axes: &["magnetic field x, uncalibrated", "magnetic field y, uncalibrated", "magnetic field z, uncalibrated"] },
            Kind { kind: 2, axes: &["magnetic field x", "magnetic field y", "magnetic field z"] },
        ],
        family: "magnetometer",
        clock: "magnetometer clock",
    },
    Chip { kinds: &[Kind { kind: 6, axes: &["pressure"] }], family: "barometer", clock: "barometer clock" },
    Chip { kinds: &[Kind { kind: 13, axes: &["ambient temperature"] }], family: "climate", clock: "climate clock" },
    Chip { kinds: &[Kind { kind: 12, axes: &["relative humidity"] }], family: "climate", clock: "climate clock" },
    Chip { kinds: &[Kind { kind: 5, axes: &["light"] }], family: "optical", clock: "optical clock" },
    Chip { kinds: &[Kind { kind: 8, axes: &["proximity"] }], family: "optical", clock: "optical clock" },
];

/// A sensor that is open: its type as its events carry it, and where its readings go.
struct Open {
    kind: c_int,
    sensor: *const ASensor,
    family: &'static str,
    axes: Vec<Source>,
    /// This sensor's timestamps as a source, for the first sensor of its family; the rest are mixed.
    clock: Option<Source>,
}

/// The sensor service could not be reached: no manager, no looper for this thread, or no event queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unopened;

/// The device's sensors, open and reporting to this thread's looper.
/// It holds raw pointers, so it stays on the thread that opened it: the queue is polled thru that thread's looper.
/// Dropping it (or `close`) stops every sensor it started.
pub struct Sensors {
    manager: *mut ASensorManager,
    queue: *mut ASensorEventQueue,
    looper: *mut ALooper,
    open: Vec<Open>,
}

impl Sensors {
    /// Every usable sensor found, started at 200 Hz, a source registered in `pool` for each axis and one clock a family.
    /// `package` is the application's package name, which the sensor service checks its rules against; `None` leaves the service to look it up from the process's user.
    /// The calling thread gets a looper if it has none; it needs no Java environment.
    /// A device with no sensor at all opens with none: see `sensors`.
    pub fn open(pool: &mut Pool, package: Option<&CStr>) -> Result<Sensors, Unopened> {
        let name = match package {
            Some(p) => p.as_ptr(),
            None => ptr::null(),
        };
        // SAFETY: `name` is a C string that outlives the call, or null, which the function takes for "this process's package".
        let manager = unsafe { ASensorManager_getInstanceForPackage(name) };
        // WHY the null checks here and below: these pointers come from the platform, which answers null when the sensor service is not there or refuses; going on would hand null to the next call.
        if manager.is_null() {
            return Err(Unopened);
        }
        // SAFETY: no pointer goes in; the looper answered is this thread's own, made now if it had none.
        let looper = unsafe { ALooper_prepare(ALLOW_NON_CALLBACKS) };
        if looper.is_null() {
            return Err(Unopened);
        }
        // SAFETY: `manager` and `looper` were just answered non-null by the platform; no callback, so the data pointer is never read.
        let queue = unsafe { ASensorManager_createEventQueue(manager, looper, IDENT, None, ptr::null_mut()) };
        if queue.is_null() {
            return Err(Unopened);
        }
        // SAFETY: `looper` is live (this thread holds it); the reference taken here is given back in `drop`, so the looper outlives the queue even if the thread's own reference goes first.
        unsafe { ALooper_acquire(looper) };
        let mut sensors = Sensors { manager, queue, looper, open: Vec::new() };
        for chip in CHIPS {
            for kind in chip.kinds {
                // SAFETY: `manager` is the live manager; the answer is null or a sensor that lives as long as the process.
                let mut sensor = unsafe { ASensorManager_getDefaultSensorEx(manager, kind.kind, false) };
                if sensor.is_null() {
                    // SAFETY: as above.
                    sensor = unsafe { ASensorManager_getDefaultSensorEx(manager, kind.kind, true) };
                }
                // WHY: null is the platform saying the device has no sensor of this kind, which is most devices for some kind.
                if sensor.is_null() {
                    continue;
                }
                // SAFETY: `queue` and `sensor` are live and non-null; a latency of 0 asks for each event as it comes.
                let started = unsafe { ASensorEventQueue_registerSensor(queue, sensor, PERIOD_US, 0) };
                // WHY: the service may refuse a sensor (a rule of the device's maker, a sensor that failed); it is then left out and the next kind tried.
                if started != 0 {
                    continue;
                }
                let axes: Vec<Source> = kind.axes.iter().map(|&name| pool.physical(name, chip.family)).collect();
                let first_of_family = !sensors.open.iter().any(|o| o.family == chip.family);
                let clock = first_of_family.then(|| pool.physical(chip.clock, CLOCK_FAMILY));
                sensors.open.push(Open { kind: kind.kind, sensor, family: chip.family, axes, clock });
                break;
            }
        }
        Ok(sensors)
    }

    /// How many sensors are open (not sources: a sensor of three axes is one).
    pub fn sensors(&self) -> usize {
        self.open.len()
    }

    /// Waits up to `wait_ms` milliseconds for events (0 answers at once, a negative number waits without end), then feeds every event queued into `pool`.
    /// Answers the events fed.
    /// `pool` is the pool given to `open`: the sources are its.
    /// The wait is the looper's own poll and the only one here; on a thread whose looper has other work, that work's callbacks run inside it.
    pub fn gather(&mut self, pool: &mut Pool, wait_ms: i32) -> usize {
        // SAFETY: the three out pointers may be null (android/looper.h); the poll is of this thread's looper, which `open` prepared, and `Sensors` cannot leave its thread.
        unsafe { ALooper_pollOnce(wait_ms, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) };
        // Whatever the poll answered (this queue, another's, a timeout), the queue is drained: reading an empty queue costs one call.
        let mut fed = 0;
        loop {
            let mut events = [ASensorEvent { version: 0, sensor: 0, kind: 0, reserved0: 0, timestamp: 0, data: [0.; 16], flags: 0, reserved1: [0; 3] }; BATCH];
            // SAFETY: `queue` is live; `events` is `BATCH` events of the header's layout (asserted above), and the platform writes at most the count given.
            let got = unsafe { ASensorEventQueue_getEvents(self.queue, events.as_mut_ptr(), BATCH) };
            // WHY: the platform answers a negative error (nothing pending, the service gone) or 0 when the queue is empty; either ends the drain.
            if got <= 0 {
                break;
            }
            // A count over `BATCH` would be the platform breaking its word: the slice then panics, which is right.
            for event in &events[..got as usize] {
                // An event of a type not opened (a flush's meta event) has no source and is passed over.
                let Some(open) = self.open.iter().find(|o| o.kind == event.kind) else { continue };
                for (i, &axis) in open.axes.iter().enumerate() {
                    pool.sample(axis, event.data[i].to_bits() as u64);
                }
                match open.clock {
                    Some(clock) => pool.sample(clock, event.timestamp as u64),
                    None => pool.mix(&event.timestamp.to_le_bytes()),
                }
                fed += 1;
            }
        }
        fed
    }

    /// Stops every sensor and gives the queue back.
    pub fn close(self) {}
}

impl Drop for Sensors {
    fn drop(&mut self) {
        for open in &self.open {
            // SAFETY: `queue` and the sensor are the live ones `open` started.
            unsafe { ASensorEventQueue_disableSensor(self.queue, open.sensor) };
        }
        // SAFETY: `manager` and `queue` are live, and the queue is not used after this; the looper reference is the one `open` took.
        unsafe {
            ASensorManager_destroyEventQueue(self.manager, self.queue);
            ALooper_release(self.looper);
        }
    }
}
