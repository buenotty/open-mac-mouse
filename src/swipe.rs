// Desktop switching as a simulated trackpad swipe: macOS animates it, follows the hand and
// rubber-bands at the first and last desktop, which the Control-arrow shortcut cannot do.
//
// Event layout from InstantSpaceSwitcher, MIT, Copyright (c) 2026 jurplel (THIRD_PARTY_NOTICES.md).
use crate::system::Ptr;
use objc2_foundation::{NSString, NSUserDefaults};
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn CGEventCreate(src: Ptr) -> Ptr;
    fn CGEventSetIntegerValueField(e: Ptr, field: u32, v: i64);
    fn CGEventSetDoubleValueField(e: Ptr, field: u32, v: f64);
    fn CGEventGetTimestamp(e: Ptr) -> u64;
    fn CGEventCreateData(alloc: *const c_void, e: Ptr) -> Ptr;
    fn CGEventCreateFromData(alloc: *const c_void, data: Ptr) -> Ptr;
    fn CGEventPost(tap: u32, e: Ptr);
    fn CFDataCreate(alloc: *const c_void, bytes: *const u8, len: isize) -> Ptr;
    fn CFDataGetBytePtr(data: Ptr) -> *const u8;
    fn CFDataGetLength(data: Ptr) -> isize;
    fn CFRelease(p: *const c_void);
}

extern "C" {
    fn mach_absolute_time() -> u64;
    fn sysctlbyname(name: *const u8, old: *mut u8, len: *mut usize, new: *const u8, new_len: usize) -> i32;
}

#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    Began = 1,
    Changed = 2,
    Ended = 4,
    Cancelled = 8,
}

const SESSION_TAP: u32 = 1;

/// Only macOS 27 and later take this format; older systems keep the keyboard shortcut.
pub fn available() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        let (mut buf, mut len) = ([0u8; 32], 32usize);
        let name = b"kern.osproductversion\0";
        if unsafe { sysctlbyname(name.as_ptr(), buf.as_mut_ptr(), &mut len, std::ptr::null(), 0) } != 0 {
            return false;
        }
        let version = String::from_utf8_lossy(&buf);
        version.split(['.', '\0']).next().and_then(|v| v.parse::<u32>().ok()).is_some_and(|major| major >= 27)
    })
}

// +1 progress goes to the next desktop; "natural scrolling" mirrors it.
fn sign() -> f64 {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = NSString::from_str("com.apple.swipescrolldirection");
    if defaults.objectForKey(&key).is_none() || defaults.boolForKey(&key) { -1.0 } else { 1.0 }
}

// 16.16 fixed point that never rounds a real movement down to nothing.
fn fixed(v: f64) -> i32 {
    match (v * 65536.0) as i32 {
        0 if v != 0.0 => v.signum() as i32,
        f => f,
    }
}

/// The IOHID record macOS 27 expects after the serialized event.
fn payload(timestamp: u64, phase: Phase, progress: f64, speed: f64) -> Vec<u8> {
    let ended = phase == Phase::Ended;
    let mut p = Vec::with_capacity(96);
    let u32s = |p: &mut Vec<u8>, v: &[u32]| v.iter().for_each(|v| p.extend(v.to_le_bytes()));
    p.extend(timestamp.to_le_bytes());
    p.extend(0u64.to_le_bytes()); // sender
    u32s(&mut p, &[0, 0, if ended { 2 } else { 1 }]); // options, attribute length, records
    u32s(&mut p, &[40, 23, (phase as u32) << 24, 0]); // fluid gesture record
    u32s(&mut p, &[fixed(0.1) as u32, 0, 0, 0]); // position, swipe mask
    p.extend(1u16.to_le_bytes()); // horizontal
    p.extend(3u16.to_le_bytes()); // Dock gesture
    p.extend(fixed(progress).to_le_bytes());
    if ended {
        u32s(&mut p, &[28, 9, 0, 1, fixed(speed) as u32, 0, 0]); // velocity record
    }
    p
}

/// One step of the gesture. `progress` and `speed` are in desktops, positive towards the next one.
pub fn post(phase: Phase, progress: f64, speed: f64) {
    let (progress, speed) = (progress * sign(), speed * sign());
    unsafe {
        let event = CGEventCreate(std::ptr::null_mut());
        if event.is_null() {
            return;
        }
        let now = mach_absolute_time();
        for (field, v) in [(55, 30), (110, 23), (132, phase as i64), (134, phase as i64), (123, 1)] {
            CGEventSetIntegerValueField(event, field, v);
        }
        for (field, v) in [(124, progress), (125, 0.1), (138, 3.0), (169, now as f64)] {
            CGEventSetDoubleValueField(event, field, v);
        }
        if phase == Phase::Ended {
            CGEventSetDoubleValueField(event, 129, speed);
        }
        let stamp = CGEventGetTimestamp(event);
        let record = payload(if stamp == 0 { now } else { stamp }, phase, progress, speed);
        let data = CGEventCreateData(std::ptr::null(), event);
        CFRelease(event);
        if data.is_null() {
            return;
        }
        let mut bytes = std::slice::from_raw_parts(CFDataGetBytePtr(data), CFDataGetLength(data) as usize).to_vec();
        CFRelease(data);
        // Only the serialization this layout was written for.
        if !bytes.starts_with(&[0, 0, 0, 2]) {
            return;
        }
        bytes.extend((record.len() as u16).to_be_bytes());
        bytes.extend(4205u16.to_be_bytes());
        bytes.extend(record);
        let data = CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize);
        if data.is_null() {
            return;
        }
        let full = CGEventCreateFromData(std::ptr::null(), data);
        CFRelease(data);
        // The Dock ignores the swipe without a companion gesture event.
        let companion = CGEventCreate(std::ptr::null_mut());
        if !full.is_null() && !companion.is_null() {
            CGEventSetIntegerValueField(companion, 55, 29);
            CGEventPost(SESSION_TAP, full);
            CGEventPost(SESSION_TAP, companion);
        }
        for e in [full, companion] {
            if !e.is_null() {
                CFRelease(e);
            }
        }
    }
}

const FLICK_FRAMES: u32 = 6;
const FLICK_DISTANCE: f64 = 0.3;
const FLICK_SPEED: f64 = 6.0;

/// A whole quick swipe to the next or previous desktop. Does not block the caller.
pub fn flick(next: bool) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let way = if next { 1.0 } else { -1.0 };
    std::thread::spawn(move || {
        let _guard = ONE_AT_A_TIME.lock().unwrap();
        for i in 1..=FLICK_FRAMES {
            let phase = if i == 1 { Phase::Began } else { Phase::Changed };
            post(phase, way * FLICK_DISTANCE * i as f64 / FLICK_FRAMES as f64, 0.0);
            std::thread::sleep(Duration::from_millis(8));
        }
        post(Phase::Ended, way * FLICK_DISTANCE, way * FLICK_SPEED);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_matches_the_expected_sizes_and_signs() {
        assert_eq!(payload(1, Phase::Began, 0.5, 0.0).len(), 68);
        let end = payload(1, Phase::Ended, -0.000_001, 6.0);
        assert_eq!(end.len(), 96);
        assert_eq!(i32::from_le_bytes(end[64..68].try_into().unwrap()), -1);
        assert_eq!(i32::from_le_bytes(end[84..88].try_into().unwrap()), 6 * 65536);
    }
}
