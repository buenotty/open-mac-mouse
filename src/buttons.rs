// Extra mouse buttons: click, double click, hold, drag and scroll-while-held.
use crate::swipe::{self, Phase};
use crate::{system, Config, Remap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const CLICK_EFFECTS: [&str; 12] = [
    "Back",
    "Forward",
    "Mission Control",
    "Application Windows",
    "Show Desktop",
    "Apps",
    "Move Left a Space",
    "Move Right a Space",
    "Look Up",
    "Primary Click",
    "Secondary Click",
    "Middle Click",
];
pub const DRAG_EFFECTS: [&str; 2] = ["Spaces & Mission Control", "Scroll & Navigate"];
pub const SCROLL_EFFECTS: [&str; 3] = ["Desktop & Apps", "Zoom In or Out", "Move Between Spaces"];

pub fn effects_for(kind: &str) -> &'static [&'static str] {
    match kind {
        "drag" => &DRAG_EFFECTS,
        "scroll" => &SCROLL_EFFECTS,
        _ => &CLICK_EFFECTS,
    }
}

const HOLD_AFTER: Duration = Duration::from_millis(400);
const DOUBLE_WITHIN: Duration = Duration::from_millis(300);
const DRAG_DISTANCE: f64 = 60.0;
const SCROLL_REPEAT: Duration = Duration::from_millis(250);
// A hand moves a little while clicking: below this the press is still a click, not a pan.
const PAN_DISTANCE: f64 = 12.0;
// A press this short that stayed under DRAG_DISTANCE was a click, even if a pan or swipe had started.
const CLICK_WITHIN: Duration = Duration::from_millis(250);
const SWIPE_START: f64 = 20.0; // sideways movement before the desktops start following the hand
const SWIPE_WIDTH: f64 = 500.0; // mouse points that drag one whole desktop
const SWIPE_COMMIT: f64 = 0.3; // let go past this much of a desktop, or with a flick, and it switches
const SWIPE_FLICK: f64 = 1.5; // desktops per second
// Holding a "next/previous desktop" button keeps flipping at this pace until release.
const SPACE_REPEAT: Duration = Duration::from_millis(350);
// macOS allows 16 desktops. Also stops the flipping if a "button up" event ever gets lost.
const SPACE_REPEAT_LIMIT: u32 = 15;

#[derive(Clone)]
struct Press {
    button: u8,
    id: u64,
    map: Vec<Remap>, // the remaps in force when the button went down
    lock: bool,
    moved: (f64, f64),
    used: bool,
    panning: bool,
    since: Instant,
    swipe: Option<Swipe>,
}

#[derive(Clone, Copy)]
struct Swipe {
    progress: f64, // desktops, positive towards the next one
    speed: f64,
    at: Instant,
}

struct State {
    held: Option<Press>,
    waiting: Option<(u8, u64)>, // a first click that may turn into a double click
    owned: u32,                 // buttons whose "down" we swallowed; their "up" must be swallowed too
    next_id: u64,
    last_scroll: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State { held: None, waiting: None, owned: 0, next_id: 0, last_scroll: None });

fn find<'a>(map: &'a [Remap], kind: &str) -> Option<&'a str> {
    map.iter().find(|m| m.kind == kind).map(|m| m.effect.as_str())
}

fn perform(effect: &str) {
    const MISSION_CONTROL: &str = "/System/Applications/Mission Control.app/Contents/MacOS/Mission Control";
    match effect {
        "Back" => system::key(system::bracket_left(), system::COMMAND),
        "Forward" => system::key(system::bracket_right(), system::COMMAND),
        "Mission Control" => system::run(MISSION_CONTROL, &[]),
        "Show Desktop" => system::run(MISSION_CONTROL, &["1"]),
        "Application Windows" => system::run(MISSION_CONTROL, &["2"]),
        "Apps" => {
            let apps = ["/System/Applications/Apps.app", "/System/Applications/Launchpad.app"];
            if let Some(app) = apps.iter().find(|p| std::path::Path::new(p).exists()) {
                system::run("/usr/bin/open", &[app]);
            }
        }
        "Move Left a Space" if swipe::available() => swipe::flick(false),
        "Move Right a Space" if swipe::available() => swipe::flick(true),
        "Move Left a Space" => system::key(123, system::CONTROL),
        "Move Right a Space" => system::key(124, system::CONTROL),
        "Look Up" => system::key(2, system::CONTROL | system::COMMAND),
        "Primary Click" => system::click(0),
        "Secondary Click" => system::click(1),
        "Middle Click" => system::click(2),
        _ => {}
    }
}

fn after(delay: Duration, f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        f();
    });
}

/// Returns true when the event must not reach the app.
pub fn down(button: u8, cfg: &Config) -> bool {
    if !cfg.enabled || !cfg.buttons_on || !(3..=31).contains(&button) {
        return false;
    }
    let map: Vec<Remap> = cfg.remaps.iter().filter(|m| m.button == button).cloned().collect();
    if map.is_empty() {
        return false;
    }
    let mut s = STATE.lock().unwrap();
    s.owned |= 1 << button;
    s.next_id += 1;
    let id = s.next_id;
    let mut press = Press { button, id, map, lock: cfg.lock_pointer_during_drag, moved: (0.0, 0.0), used: false, panning: false, since: Instant::now(), swipe: None };
    if s.waiting.is_some_and(|(b, _)| b == button) {
        s.waiting = None;
        if let Some(effect) = find(&press.map, "double") {
            perform(effect);
            press.used = true;
        }
    }
    if press.lock && find(&press.map, "drag").is_some() {
        unsafe { system::CGAssociateMouseAndMouseCursorPosition(0) };
    }
    // With nothing else to tell apart, a click acts as the button goes down, not when it comes up.
    let instant = !press.used && ["double", "hold", "drag", "scroll"].iter().all(|k| find(&press.map, k).is_none());
    let click_now = find(&press.map, "click").filter(|_| instant).map(str::to_string);
    press.used |= click_now.is_some();
    // Holding a button whose click flips desktops keeps flipping, unless "hold" has its own effect.
    let hold = find(&press.map, "hold").or_else(|| find(&press.map, "click").filter(|e| repeats(e)));
    let fired = click_now.is_some();
    if let Some(effect) = hold.filter(|e| !press.used || (fired && repeats(e))).map(str::to_string) {
        after(HOLD_AFTER, move || held_down(id, &effect, fired));
    }
    let previous = s.held.replace(press).filter(|p| p.button != button);
    drop(s);
    if let Some(p) = &previous {
        drop_swipe(p);
        if let Some(effect) = find(&p.map, "click").filter(|_| !p.used) {
            perform(effect);
        }
    }
    if let Some(effect) = click_now {
        perform(&effect);
    }
    true
}

fn repeats(effect: &str) -> bool {
    matches!(effect, "Move Left a Space" | "Move Right a Space")
}

/// Runs on its own thread once a press has lasted HOLD_AFTER.
fn held_down(id: u64, effect: &str, fired: bool) {
    {
        let mut s = STATE.lock().unwrap();
        let Some(p) = s.held.as_mut().filter(|p| p.id == id && (fired || !p.used)) else { return };
        // A hand already on its way is dragging, not holding: leave the press to the drag gesture.
        if find(&p.map, "drag").is_some() && p.moved.0.abs().max(p.moved.1.abs()) > PAN_DISTANCE {
            return;
        }
        p.used = true;
    }
    if !fired {
        perform(effect);
    }
    for _ in 0..SPACE_REPEAT_LIMIT {
        if !repeats(effect) {
            return;
        }
        std::thread::sleep(SPACE_REPEAT);
        if !STATE.lock().unwrap().held.as_ref().is_some_and(|p| p.id == id) {
            return;
        }
        perform(effect);
    }
}

fn drop_swipe(p: &Press) {
    if let Some(sw) = p.swipe {
        swipe::post(Phase::Cancelled, sw.progress, 0.0);
    }
}

/// Desktops under the hand, like three fingers on a trackpad.
fn follow(p: &mut Press, dx: f64) {
    let now = Instant::now();
    // Dragging left reveals the desktop on the right.
    let step = -dx / SWIPE_WIDTH;
    p.swipe = Some(match p.swipe {
        Some(sw) => {
            let dt = now.duration_since(sw.at).as_secs_f64().max(0.004);
            let next = Swipe { progress: sw.progress + step, speed: 0.5 * sw.speed + 0.5 * step / dt, at: now };
            swipe::post(Phase::Changed, next.progress, 0.0);
            next
        }
        None => {
            let progress = -p.moved.0 / SWIPE_WIDTH;
            swipe::post(Phase::Began, progress, 0.0);
            Swipe { progress, speed: 0.0, at: now }
        }
    });
}

/// The hand let go: finish the switch or spring back.
fn release(sw: Swipe) {
    let way = sw.progress.signum();
    if switches(sw.progress, sw.speed, sw.at.elapsed()) {
        swipe::post(Phase::Ended, sw.progress, way * (sw.speed * way).max(SWIPE_FLICK));
    } else {
        swipe::post(Phase::Cancelled, sw.progress, 0.0);
    }
}

fn switches(progress: f64, speed: f64, still_for: Duration) -> bool {
    let flicked = still_for < Duration::from_millis(100) && speed * progress.signum() > SWIPE_FLICK;
    flicked || progress.abs() > SWIPE_COMMIT
}

fn drag_direction((x, y): (f64, f64)) -> Option<&'static str> {
    if x.abs().max(y.abs()) < DRAG_DISTANCE {
        return None;
    }
    // Same directions as a three-finger swipe: dragging left reveals the Space on the right.
    Some(if x.abs() > y.abs() {
        if x < 0.0 { "Move Right a Space" } else { "Move Left a Space" }
    } else if y < 0.0 {
        "Mission Control"
    } else {
        "Application Windows"
    })
}

pub fn dragged(button: u8, dx: f64, dy: f64) -> bool {
    let mut s = STATE.lock().unwrap();
    if s.owned & (1 << button.min(31)) == 0 {
        return false;
    }
    if let Some(p) = s.held.as_mut().filter(|p| p.button == button) {
        p.moved = (p.moved.0 + dx, p.moved.1 + dy);
        match find(&p.map, "drag") {
            Some("Scroll & Navigate") => {
                if p.panning || (!p.used && p.moved.0.abs().max(p.moved.1.abs()) > PAN_DISTANCE) {
                    p.used = true;
                    p.panning = true;
                    system::scroll(dy as i32, dx as i32);
                }
            }
            Some("Spaces & Mission Control") if p.swipe.is_some() => follow(p, dx),
            Some("Spaces & Mission Control") if !p.used => {
                let (x, y) = (p.moved.0.abs(), p.moved.1.abs());
                if swipe::available() && x >= SWIPE_START && x > y {
                    p.used = true;
                    follow(p, dx);
                } else if let Some(effect) = drag_direction(p.moved) {
                    p.used = true;
                    perform(effect);
                }
            }
            _ => {}
        }
    }
    true
}

/// Wheel turned while a remapped button is held. `ticks` > 0 is wheel up.
pub fn wheel(ticks: f64) -> bool {
    let mut s = STATE.lock().unwrap();
    let now = Instant::now();
    let ready = s.last_scroll.is_none_or(|t| now - t >= SCROLL_REPEAT);
    let Some(p) = s.held.as_mut() else { return false };
    let Some(effect) = find(&p.map, "scroll") else { return false };
    let up = ticks > 0.0;
    p.used = true;
    match effect {
        "Zoom In or Out" => system::zoom(up),
        "Desktop & Apps" if ready => perform(if up { "Apps" } else { "Show Desktop" }),
        "Move Between Spaces" if ready => perform(if up { "Move Left a Space" } else { "Move Right a Space" }),
        _ => return true,
    }
    s.last_scroll = Some(now);
    true
}

pub fn up(button: u8) -> bool {
    let mut s = STATE.lock().unwrap();
    let bit = 1 << button.min(31);
    if s.owned & bit == 0 {
        return false;
    }
    s.owned &= !bit;
    if s.owned == 0 {
        unsafe { system::CGAssociateMouseAndMouseCursorPosition(1) };
    }
    let Some(press) = s.held.take_if(|p| p.button == button) else { return true };
    // A quick click with a shaky hand is still a click.
    let shaky = (press.panning || press.swipe.is_some())
        && press.since.elapsed() < CLICK_WITHIN
        && press.moved.0.abs().max(press.moved.1.abs()) < DRAG_DISTANCE;
    if shaky {
        drop_swipe(&press);
    } else if let Some(sw) = press.swipe {
        release(sw);
    }
    if press.used && !shaky {
        return true;
    }
    let click = find(&press.map, "click").map(str::to_string);
    let finish = move |button: u8| match click {
        Some(effect) => perform(&effect),
        // Only hold/drag/scroll are remapped: a plain click keeps its normal meaning.
        None => system::click(button as u32 - 1),
    };
    if find(&press.map, "double").is_some() {
        let id = press.id;
        s.waiting = Some((button, id));
        after(DOUBLE_WITHIN, move || {
            let mut s = STATE.lock().unwrap();
            if s.waiting == Some((button, id)) {
                s.waiting = None;
                drop(s);
                finish(button);
            }
        });
    } else {
        drop(s);
        finish(button);
    }
    true
}

/// Forget half-finished presses (the tap was interrupted, or the app is quitting).
pub fn reset() {
    let mut s = STATE.lock().unwrap();
    if let Some(p) = s.held.take() {
        drop_swipe(&p);
    }
    s.waiting = None;
    s.owned = 0;
    unsafe { system::CGAssociateMouseAndMouseCursorPosition(1) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swipe_switches_when_far_enough_or_flicked() {
        let (now, rested) = (Duration::ZERO, Duration::from_millis(300));
        assert!(switches(0.4, 0.0, rested));
        assert!(switches(-0.1, -3.0, now));
        assert!(!switches(0.1, 3.0, rested));
        assert!(!switches(0.1, -3.0, now)); // flicked back
    }

    #[test]
    fn drag_needs_distance_and_picks_the_main_axis() {
        assert_eq!(drag_direction((30.0, 10.0)), None);
        assert_eq!(drag_direction((-80.0, 10.0)), Some("Move Right a Space"));
        assert_eq!(drag_direction((5.0, -90.0)), Some("Mission Control"));
    }

    #[test]
    fn only_remapped_extra_buttons_are_swallowed() {
        let cfg = Config { remaps: vec![], ..Config::default() };
        assert!(!down(4, &cfg));
        assert!(!down(1, &Config::default()));
        assert!(!up(4));
        assert!(!wheel(1.0));
    }
}
