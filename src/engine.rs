// System-wide wheel and button handling through a macOS event tap. Needs Accessibility access.
use crate::system::{self, CFRelease, CGEventGetIntegerValueField, Ptr, MARK};
use crate::{buttons, Config};
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static ANIMATOR: OnceLock<std::thread::Thread> = OnceLock::new();
static CFG: Mutex<Option<Config>> = Mutex::new(None);
static AXES: Mutex<[Axis; 2]> = Mutex::new([Axis::NEW; 2]); // vertical, horizontal
static TICK: Mutex<Tick> = Mutex::new(Tick { last: None, speed: 0.0, trend: 0.0 });
static LAST_ZOOM: Mutex<Option<Instant>> = Mutex::new(None);
static TAP: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

#[derive(Clone, Copy)]
struct Axis {
    x: f64,   // drag variable v^(1-e); 0 = idle
    dir: f64, // +1 / -1
    carry: f64,
}
impl Axis {
    const NEW: Axis = Axis { x: 0.0, dir: 1.0, carry: 0.0 };
}
struct Tick {
    last: Option<Instant>,
    speed: f64,
    trend: f64,
}

pub fn set_config(c: &Config) {
    *CFG.lock().unwrap() = Some(c.clone());
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, cb: extern "C" fn(Ptr, u32, Ptr, Ptr) -> Ptr, user: Ptr) -> Ptr;
    fn CGEventTapEnable(tap: Ptr, enable: bool);
    fn CGEventGetDoubleValueField(e: Ptr, field: u32) -> f64;
    fn CGEventGetFlags(e: Ptr) -> u64;
    fn CFMachPortCreateRunLoopSource(alloc: *const c_void, port: Ptr, order: isize) -> Ptr;
    fn CFRunLoopGetCurrent() -> Ptr;
    fn CFRunLoopAddSource(rl: Ptr, src: Ptr, mode: *const c_void);
    fn CFRunLoopRun();
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
    fn CFDictionaryCreate(alloc: *const c_void, keys: *const *const c_void, values: *const *const c_void, n: isize, key_cb: *const c_void, value_cb: *const c_void) -> *const c_void;
    static kAXTrustedCheckOptionPrompt: *const c_void;
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: [u8; 0];
    static kCFTypeDictionaryValueCallBacks: [u8; 0];
    static kCFRunLoopCommonModes: *const c_void;
}

const OTHER_DOWN: u32 = 25;
const OTHER_UP: u32 = 26;
const OTHER_DRAGGED: u32 = 27;
const SCROLL_WHEEL: u32 = 22;
const TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const F_BUTTON: u32 = 3;
const F_DELTA_X: u32 = 4;
const F_DELTA_Y: u32 = 5;
const F_DELTA_AXIS1: u32 = 11;
const F_DELTA_AXIS2: u32 = 12;
const F_USER_DATA: u32 = 42;
const F_IS_CONTINUOUS: u32 = 88;
const F_FIXED_AXIS1: u32 = 93;
const F_FIXED_AXIS2: u32 = 94;
const F_SCROLL_PHASE: u32 = 99;
const FLAGS: [u64; 4] = [system::SHIFT, system::CONTROL, system::OPTION, system::COMMAND];
const ZOOM_REPEAT: Duration = Duration::from_millis(80);

pub fn is_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// The tap exists but the permission was taken away.
pub fn lost_permission() -> bool {
    !TAP.load(Ordering::Relaxed).is_null() && !is_trusted()
}

// Shows the macOS permission window and adds this app to the Accessibility list.
pub fn ask_permission() {
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let opts = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            kCFTypeDictionaryKeyCallBacks.as_ptr() as *const c_void,
            kCFTypeDictionaryValueCallBacks.as_ptr() as *const c_void,
        );
        if !opts.is_null() {
            AXIsProcessTrustedWithOptions(opts);
            CFRelease(opts);
        }
    }
}

// Wheel timing and distances. Ticks closer than TICK_INTERVAL_MAX count as one continuous spin.
const TICK_INTERVAL_MAX: f64 = 0.16;
const TICK_INTERVAL_MIN: f64 = 0.001;
const ACCEL_END_INTERVAL: f64 = 0.015;
const SPEED_SMOOTHING_WEIGHT: f64 = 0.5;
const SPEED_TREND_WEIGHT: f64 = 0.2;

// Straight lines between (x, y) points; flat outside them.
fn curve(points: &[(f64, f64)], x: f64) -> f64 {
    for w in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if x <= x1 {
            return y0 + (y1 - y0) * ((x - x0) / (x1 - x0)).max(0.0);
        }
    }
    points[points.len() - 1].1
}

// Pixels for one tick: (slow spin, fast spin).
fn px_range(cfg: &Config) -> (f64, f64) {
    if cfg.precise {
        return (10.0, 20.0);
    }
    if cfg.system_speed {
        return (10.0, 10.0);
    }
    let y = if cfg.smoothness < 1.0 { [12.0, 20.0, 30.0, 40.0, 60.0] } else { [28.0, 44.0, 60.0, 88.0, 130.0] };
    let points = [(0.0, y[0]), (25.0, y[1]), (50.0, y[2]), (75.0, y[3]), (100.0, y[4])];
    let lo = curve(&points, cfg.speed_level as f64);
    (lo, 2.0 * lo)
}

// (drag coefficient, drag exponent, stop speed); less drag = longer glide.
fn drag(smoothness: f32) -> Option<(f64, f64, f64)> {
    if smoothness < 1.0 {
        return None;
    }
    Some((curve(&[(1.0, 90.0), (33.0, 60.0), (66.0, 40.0), (100.0, 18.0)], smoothness as f64), 0.7, 30.0))
}

fn px_for_tick(cfg: &Config) -> f64 {
    let now = Instant::now();
    let mut t = TICK.lock().unwrap();
    let dt = t.last.map(|l| now.duration_since(l).as_secs_f64());
    t.last = Some(now);
    let floor = 1.0 / TICK_INTERVAL_MAX;
    match dt {
        Some(d) if d <= TICK_INTERVAL_MAX => {
            let raw = 1.0 / d.max(TICK_INTERVAL_MIN);
            let level = SPEED_SMOOTHING_WEIGHT * raw + (1.0 - SPEED_SMOOTHING_WEIGHT) * (t.speed + t.trend);
            t.trend = SPEED_TREND_WEIGHT * (level - t.speed) + (1.0 - SPEED_TREND_WEIGHT) * t.trend;
            t.speed = level;
        }
        _ => {
            t.speed = floor;
            t.trend = 0.0;
        }
    }
    let (lo, hi) = px_range(cfg);
    let k = ((t.speed - floor) / (1.0 / ACCEL_END_INTERVAL - floor)).clamp(0.0, 1.0);
    lo + (hi - lo) * k
}

fn add_distance(axis: usize, amount: f64, (c, e, stop): (f64, f64, f64)) {
    let q = (2.0 - e) / (1.0 - e);
    let xs = stop.powf(1.0 - e);
    let mut axes = AXES.lock().unwrap();
    let a = &mut axes[axis];
    let sign = amount.signum();
    if a.x > xs && sign != a.dir {
        a.x = 0.0; // direction change cancels the running scroll
        a.carry = 0.0;
    }
    let rest = if a.x > xs { (a.x.powf(q) - xs.powf(q)) / ((2.0 - e) * c) } else { 0.0 };
    a.x = ((rest + amount.abs()) * (2.0 - e) * c + xs.powf(q)).powf(1.0 / q);
    a.dir = sign;
}

fn on_wheel(event: Ptr, cfg: &Config) -> bool {
    let lines = |fixed: u32, int: u32| unsafe {
        let f = CGEventGetDoubleValueField(event, fixed);
        if f != 0.0 { f } else { CGEventGetIntegerValueField(event, int) as f64 }
    };
    let (mut v, mut h) = (lines(F_FIXED_AXIS1, F_DELTA_AXIS1), lines(F_FIXED_AXIS2, F_DELTA_AXIS2));
    if v == 0.0 && h == 0.0 {
        return false;
    }
    if cfg.buttons_on && v != 0.0 && buttons::wheel(v) {
        return true;
    }
    if !cfg.scroll_on {
        return false;
    }
    let flags = unsafe { CGEventGetFlags(event) };
    let held = |i: usize| flags & FLAGS[i.min(3)] != 0;
    if held(cfg.mod_zoom) && v != 0.0 {
        let mut last = LAST_ZOOM.lock().unwrap();
        if last.is_none_or(|t| t.elapsed() >= ZOOM_REPEAT) {
            *last = Some(Instant::now());
            system::zoom(v > 0.0);
        }
        return true;
    }
    if held(cfg.mod_horizontal) {
        h += v;
        v = 0.0;
    } else if cfg.system_speed && cfg.smoothness < 1.0 && !cfg.reverse_direction {
        return false;
    }
    let mut k = px_for_tick(cfg);
    if cfg.reverse_direction {
        k = -k;
    }
    if held(cfg.mod_swift) {
        k *= 3.0;
    }
    if held(cfg.mod_precise) && !cfg.precise {
        k *= 0.3;
    }
    let (v, h) = (v * k, h * k);
    match drag(cfg.smoothness) {
        None => system::scroll(v.round() as i32, h.round() as i32, None),
        Some(d) => {
            if v != 0.0 {
                add_distance(0, v, d);
            }
            if h != 0.0 {
                add_distance(1, h, d);
            }
            if let Some(t) = ANIMATOR.get() {
                t.unpark();
            }
        }
    }
    true
}

extern "C" fn on_event(_proxy: Ptr, ty: u32, event: Ptr, _user: Ptr) -> Ptr {
    // Restart the tap only after a timeout, not when the user switched it off.
    if ty == TAP_DISABLED_BY_TIMEOUT {
        buttons::reset();
        unsafe { CGEventTapEnable(TAP.load(Ordering::Relaxed), true) };
        return event;
    }
    let field = |f: u32| unsafe { CGEventGetIntegerValueField(event, f) };
    if !matches!(ty, SCROLL_WHEEL | OTHER_DOWN | OTHER_UP | OTHER_DRAGGED) || field(F_USER_DATA) == MARK {
        return event;
    }
    // Event buttons count from 0; the settings count from 1, like the labels on mice.
    let button = || field(F_BUTTON).clamp(0, 30) as u8 + 1;
    // "Up" and "dragged" go through even with no config: a swallowed press must stay swallowed.
    let swallow = match ty {
        OTHER_UP => buttons::up(button()),
        OTHER_DRAGGED => buttons::dragged(button(), field(F_DELTA_X) as f64, field(F_DELTA_Y) as f64),
        _ => {
            let Some(cfg) = CFG.lock().unwrap().clone().filter(|c| c.enabled) else { return event };
            if ty == OTHER_DOWN {
                buttons::down(button(), &cfg)
            } else {
                // Trackpads and Magic Mouse already scroll in pixels and phases: leave them alone.
                field(F_IS_CONTINUOUS) == 0 && field(F_SCROLL_PHASE) == 0 && on_wheel(event, &cfg)
            }
        }
    };
    if swallow { std::ptr::null_mut() } else { event }
}

fn glide_step(a: &mut Axis, dt: f64, (c, e, stop): (f64, f64, f64)) -> i32 {
    let q = (2.0 - e) / (1.0 - e);
    let xs = stop.powf(1.0 - e);
    if a.x <= xs {
        a.x = 0.0;
        return 0;
    }
    let next = a.x - (1.0 - e) * c * dt;
    let dist = (a.x.powf(q) - next.max(xs).powf(q)) / ((2.0 - e) * c);
    a.x = if next <= xs { 0.0 } else { next };
    let total = dist * a.dir + a.carry;
    a.carry = total - total.trunc();
    total.trunc() as i32
}

fn animate() {
    let mut last = Instant::now();
    let mut gesture = false; // a "began" was sent and still needs its "ended"
    loop {
        // Runs all day: sleep until a wheel tick instead of waking 125 times a second.
        if AXES.lock().unwrap().iter().all(|a| a.x == 0.0) {
            if std::mem::take(&mut gesture) {
                system::scroll(0, 0, Some(4));
            }
            std::thread::park();
            last = Instant::now();
            continue;
        }
        std::thread::sleep(Duration::from_millis(8));
        let dt = last.elapsed().as_secs_f64();
        last = Instant::now();
        let config = CFG.lock().unwrap().as_ref().map(|c| (drag(c.smoothness), c.trackpad_simulation));
        let Some((Some(params), trackpad)) = config else {
            *AXES.lock().unwrap() = [Axis::NEW; 2];
            continue;
        };
        let mut out = [0i32; 2];
        for (a, o) in AXES.lock().unwrap().iter_mut().zip(out.iter_mut()) {
            *o = glide_step(a, dt, params);
        }
        if out == [0, 0] {
            continue;
        }
        let phase = trackpad.then(|| if std::mem::replace(&mut gesture, true) { 2 } else { 1 });
        system::scroll(out[0], out[1], phase);
    }
}

pub fn start() {
    let _ = ANIMATOR.set(std::thread::spawn(animate).thread().clone());
    std::thread::spawn(|| loop {
        if !is_trusted() {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        let mask = [SCROLL_WHEEL, OTHER_DOWN, OTHER_UP, OTHER_DRAGGED].iter().fold(0u64, |m, t| m | 1 << t);
        unsafe {
            let tap = CGEventTapCreate(1, 0, 0, mask, on_event, std::ptr::null_mut());
            if tap.is_null() {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
            TAP.store(tap, Ordering::Relaxed);
            let src = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
            CFRunLoopAddSource(CFRunLoopGetCurrent(), src, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);
            CFRunLoopRun();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliders_keep_the_presets() {
        assert_eq!(drag(0.0), None);
        assert_eq!(drag(66.0).unwrap().0, 40.0);
        assert_eq!(px_range(&Config::default()), (60.0, 120.0));
    }

    #[test]
    fn glide_covers_the_requested_distance() {
        let params = drag(66.0).unwrap();
        *AXES.lock().unwrap() = [Axis::NEW; 2];
        add_distance(0, -250.0, params);
        let mut a = AXES.lock().unwrap()[0];
        let sum: i32 = (0..400).map(|_| glide_step(&mut a, 0.008, params)).sum();
        assert!((sum + 250).abs() <= 1, "moved {sum}");
        assert_eq!(a.x, 0.0);
    }
}
