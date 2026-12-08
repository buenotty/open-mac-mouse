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
static TICK: Mutex<Tick> = Mutex::new(Tick { last: None, rate: 0.0 });
static LAST_ZOOM: Mutex<Option<Instant>> = Mutex::new(None);
static TAP: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

#[derive(Clone, Copy)]
struct Axis {
    left: f64, // pixels still to scroll, signed; 0 = idle
    carry: f64,
}
impl Axis {
    const NEW: Axis = Axis { left: 0.0, carry: 0.0 };
}
struct Tick {
    last: Option<Instant>,
    rate: f64, // ticks per second, averaged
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

// Tuned by hand. A pause longer than SPIN_GAP starts a new spin.
const SPIN_GAP: f64 = 0.2;
const FASTEST_GAP: f64 = 0.02;
const RATE_WEIGHT: f64 = 0.4; // how much the newest tick moves the average
const FAST_BOOST: f64 = 2.5; // a flat-out spin scrolls this much further per tick

// Pixels for one slow tick. The slider is exponential, so equal steps feel equal: 25 .. 100 px.
fn base_px(cfg: &Config) -> f64 {
    if cfg.precise {
        return 12.0;
    }
    if cfg.system_speed {
        return 10.0;
    }
    let px = 25.0 * 4f64.powf(cfg.speed_level as f64 / 100.0);
    // Without a glide the same jump looks bigger.
    if cfg.smoothness < 1.0 { px * 0.6 } else { px }
}

// Time constant of the glide in seconds; None means no glide.
fn glide_time(smoothness: f32) -> Option<f64> {
    (smoothness >= 1.0).then_some(0.025 + 0.0013 * smoothness as f64)
}

// 0 for single ticks, 1 for the fastest spin.
fn spin_amount(rate: f64) -> f64 {
    let (slow, fast) = (1.0 / SPIN_GAP, 1.0 / FASTEST_GAP);
    ((rate - slow) / (fast - slow)).clamp(0.0, 1.0)
}

fn px_for_tick(cfg: &Config) -> f64 {
    let now = Instant::now();
    let mut t = TICK.lock().unwrap();
    let gap = t.last.map(|l| now.duration_since(l).as_secs_f64());
    t.last = Some(now);
    t.rate = match gap {
        Some(g) if g <= SPIN_GAP => t.rate + RATE_WEIGHT * (1.0 / g.max(FASTEST_GAP) - t.rate),
        _ => 1.0 / SPIN_GAP,
    };
    if cfg.system_speed && !cfg.precise {
        return base_px(cfg);
    }
    let k = spin_amount(t.rate);
    base_px(cfg) * (1.0 + (FAST_BOOST - 1.0) * k * k)
}

fn add_distance(axis: usize, amount: f64) {
    let a = &mut AXES.lock().unwrap()[axis];
    if a.left * amount < 0.0 {
        *a = Axis::NEW; // turning the wheel back stops the running glide
    }
    a.left += amount;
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
    match glide_time(cfg.smoothness) {
        None => system::scroll(v.round() as i32, h.round() as i32, None),
        Some(_) => {
            if v != 0.0 {
                add_distance(0, v);
            }
            if h != 0.0 {
                add_distance(1, h);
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

// Each frame covers a fixed share of what is left (exponential ease-out).
fn glide_step(a: &mut Axis, dt: f64, tau: f64) -> i32 {
    if a.left == 0.0 {
        return 0;
    }
    let mut step = a.left * (1.0 - (-dt / tau).exp());
    if (a.left - step).abs() < 0.5 {
        step = a.left;
    }
    a.left -= step;
    let total = step + a.carry;
    a.carry = total - total.trunc();
    total.trunc() as i32
}

fn animate() {
    let mut last = Instant::now();
    let mut gesture = false; // a "began" was sent and still needs its "ended"
    loop {
        // Runs all day: sleep until a wheel tick instead of waking 125 times a second.
        if AXES.lock().unwrap().iter().all(|a| a.left == 0.0) {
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
        let config = CFG.lock().unwrap().as_ref().map(|c| (glide_time(c.smoothness), c.trackpad_simulation));
        let Some((Some(tau), trackpad)) = config else {
            *AXES.lock().unwrap() = [Axis::NEW; 2];
            continue;
        };
        let mut out = [0i32; 2];
        for (a, o) in AXES.lock().unwrap().iter_mut().zip(out.iter_mut()) {
            *o = glide_step(a, dt, tau);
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
    fn sliders_grow_in_the_expected_direction() {
        let at = |speed_level| base_px(&Config { speed_level, ..Config::default() });
        assert_eq!((at(0.0), at(50.0), at(100.0)), (25.0, 50.0, 100.0));
        assert_eq!(glide_time(0.0), None);
        assert!(glide_time(100.0) > glide_time(1.0));
        assert_eq!((spin_amount(1.0), spin_amount(1000.0)), (0.0, 1.0));
    }

    #[test]
    fn glide_covers_the_requested_distance_and_stops() {
        let mut a = Axis { left: -250.0, carry: 0.0 };
        let sum: i32 = (0..400).map(|_| glide_step(&mut a, 0.008, 0.11)).sum();
        assert!((sum + 250).abs() <= 1, "moved {sum}");
        assert_eq!(a.left, 0.0);
    }
}
