// Thin wrappers over macOS: synthetic events, keyboard layout, pointer speed, updates.
use objc2_foundation::{NSNumber, NSString, NSUserDefaults};
use std::ffi::c_void;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};

pub type Ptr = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    pub fn CGEventGetIntegerValueField(e: Ptr, field: u32) -> i64;
    fn CGEventSetIntegerValueField(e: Ptr, field: u32, v: i64);
    pub fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
    fn CGEventCreate(src: Ptr) -> Ptr;
    fn CGEventGetLocation(e: Ptr) -> Point;
    fn CGEventCreateKeyboardEvent(src: Ptr, keycode: u16, down: bool) -> Ptr;
    fn CGEventCreateMouseEvent(src: Ptr, kind: u32, at: Point, button: u32) -> Ptr;
    fn CGEventCreateScrollWheelEvent2(src: Ptr, units: u32, count: u32, w1: i32, w2: i32, w3: i32) -> Ptr;
    fn CGEventSetFlags(e: Ptr, flags: u64);
    fn CGEventPost(tap: u32, e: Ptr);
    pub fn CFRelease(p: *const c_void);
    fn CFDataGetBytePtr(data: Ptr) -> *const u8;
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn TISCopyCurrentKeyboardLayoutInputSource() -> Ptr;
    fn TISGetInputSourceProperty(source: Ptr, key: *const c_void) -> Ptr;
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(layout: *const u8, key: u16, action: u16, modifiers: u32, kbd: u32, options: u32, dead: *mut u32, max: usize, len: *mut usize, out: *mut u16) -> i32;
}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOHIDEventSystemClientCreateSimpleClient(allocator: *const c_void) -> Ptr;
    fn IOHIDEventSystemClientSetProperty(client: Ptr, key: *const c_void, value: *const c_void) -> u8;
}

/// Marks our own events so the tap lets them through.
pub const MARK: i64 = 0x4F4D_4D31;
const F_USER_DATA: u32 = 42;
const F_SCROLL_PHASE: u32 = 99;

pub const SHIFT: u64 = 0x2_0000;
pub const CONTROL: u64 = 0x4_0000;
pub const OPTION: u64 = 0x8_0000;
pub const COMMAND: u64 = 0x10_0000;
const ARROW: u64 = 0x80_0000 | 0x20_0000; // fn + numeric pad, which the system expects on arrow keys

unsafe fn post(e: Ptr) {
    if e.is_null() {
        return;
    }
    CGEventSetIntegerValueField(e, F_USER_DATA, MARK);
    CGEventPost(1, e);
    CFRelease(e);
}

pub fn key(code: u16, flags: u64) {
    let flags = if (123..=126).contains(&code) { flags | ARROW } else { flags };
    for down in [true, false] {
        unsafe {
            let e = CGEventCreateKeyboardEvent(std::ptr::null_mut(), code, down);
            if !e.is_null() {
                CGEventSetFlags(e, flags);
            }
            post(e);
        }
    }
}

/// Click at the pointer. `button` counts from 0 (left, right, middle, ...).
pub fn click(button: u32) {
    let (down, up) = match button {
        0 => (1, 2),
        1 => (3, 4),
        _ => (25, 26),
    };
    unsafe {
        let probe = CGEventCreate(std::ptr::null_mut());
        if probe.is_null() {
            return;
        }
        let at = CGEventGetLocation(probe);
        CFRelease(probe);
        for kind in [down, up] {
            post(CGEventCreateMouseEvent(std::ptr::null_mut(), kind, at, button));
        }
    }
}

/// Pixel scroll. `phase` makes it look like a trackpad gesture: 1 began, 2 changed, 4 ended.
pub fn scroll(v: i32, h: i32, phase: Option<i64>) {
    if v == 0 && h == 0 && phase != Some(4) {
        return;
    }
    unsafe {
        let e = CGEventCreateScrollWheelEvent2(std::ptr::null_mut(), 0, 2, v, h, 0);
        if e.is_null() {
            return;
        }
        CGEventSetFlags(e, 0);
        if let Some(p) = phase {
            CGEventSetIntegerValueField(e, F_SCROLL_PHASE, p);
        }
        post(e);
    }
}

// Where "[", "]", "=" and "-" sit depends on the keyboard layout (they differ on ABNT2, for one).
static BRACKET_LEFT: AtomicU16 = AtomicU16::new(33);
static BRACKET_RIGHT: AtomicU16 = AtomicU16::new(30);
static PLUS: AtomicU16 = AtomicU16::new(24);
static MINUS: AtomicU16 = AtomicU16::new(27);

pub fn bracket_left() -> u16 {
    BRACKET_LEFT.load(Ordering::Relaxed)
}
pub fn bracket_right() -> u16 {
    BRACKET_RIGHT.load(Ordering::Relaxed)
}
pub fn zoom(zoom_in: bool) {
    key(if zoom_in { &PLUS } else { &MINUS }.load(Ordering::Relaxed), COMMAND);
}

/// Main thread only (Text Input Sources requirement).
pub fn refresh_keyboard_layout() {
    unsafe {
        let source = TISCopyCurrentKeyboardLayoutInputSource();
        if source.is_null() {
            return;
        }
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        if !data.is_null() {
            let layout = CFDataGetBytePtr(data);
            let kbd = LMGetKbdType() as u32;
            // Highest key code first, so the main block wins over the keypad.
            for code in (0..51u16).rev() {
                let (mut dead, mut len, mut out) = (0u32, 0usize, [0u16; 4]);
                if UCKeyTranslate(layout, code, 3, 0, kbd, 1, &mut dead, 4, &mut len, out.as_mut_ptr()) != 0 || len != 1 {
                    continue;
                }
                let slot = match char::from_u32(out[0] as u32) {
                    Some('[') => &BRACKET_LEFT,
                    Some(']') => &BRACKET_RIGHT,
                    Some('=') => &PLUS,
                    Some('-') => &MINUS,
                    _ => continue,
                };
                slot.store(code, Ordering::Relaxed);
            }
        }
        CFRelease(source);
    }
}

/// Starts a program with fixed arguments and collects it, so no zombies pile up.
pub fn run(program: &str, args: &[&str]) {
    match Command::new(program).args(args).stdin(Stdio::null()).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => eprintln!("could not run {program}: {e}"),
    }
}

/// The tracking speed chosen in System Settings.
fn system_tracking_speed() -> f64 {
    let defaults = NSUserDefaults::standardUserDefaults();
    let name = NSString::from_str("com.apple.mouse.scaling");
    if defaults.objectForKey(&name).is_none() {
        return 1.0;
    }
    defaults.doubleForKey(&name)
}

/// `None` puts the system value back. A negative speed turns acceleration off.
pub fn set_pointer_speed(speed: Option<f64>) -> bool {
    let speed = speed.unwrap_or_else(system_tracking_speed);
    let fixed = if speed < 0.0 { -65536 } else { (speed.min(5.0) * 65536.0) as i64 };
    let key = NSString::from_str("HIDMouseAcceleration");
    let value = NSNumber::new_i64(fixed);
    unsafe {
        let client = IOHIDEventSystemClientCreateSimpleClient(std::ptr::null());
        if client.is_null() {
            return false;
        }
        let ok = IOHIDEventSystemClientSetProperty(
            client,
            &*key as *const NSString as *const c_void,
            &*value as *const NSNumber as *const c_void,
        );
        CFRelease(client);
        ok != 0
    }
}

pub const RELEASES_URL: &str = "https://github.com/buenotty/open-mac-mouse/releases/latest";

fn version_numbers(v: &str) -> Option<Vec<u32>> {
    v.trim_start_matches('v').split('.').map(|p| p.parse().ok()).collect()
}

fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((version_numbers(candidate), version_numbers(current)), (Some(a), Some(b)) if a > b)
}

/// The newer release's version, if there is one. Blocks; call off the UI thread.
pub fn newer_release() -> Option<String> {
    let out = Command::new("/usr/bin/curl")
        .args(["-q", "-fsS", "--proto", "=https", "--max-time", "8", "--max-filesize", "1000000", "-A", "open-mac-mouse"])
        .arg("https://api.github.com/repos/buenotty/open-mac-mouse/releases/latest")
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let tag = json["tag_name"].as_str()?;
    // The tag is only shown after it parsed as numbers; the link opened is always RELEASES_URL.
    is_newer(tag, env!("CARGO_PKG_VERSION")).then(|| tag.trim_start_matches('v').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(!is_newer("v0.3.0", "0.3.0"));
        assert!(!is_newer("evil; rm -rf", "0.3.0"));
    }

    // Writes the value the system already has, so nothing changes for whoever runs the tests.
    #[test]
    fn pointer_speed_can_be_written() {
        assert!(set_pointer_speed(None));
    }
}
