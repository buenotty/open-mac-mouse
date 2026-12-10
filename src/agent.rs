// Background process: owns the event tap and the menu bar icon, and opens the settings window.
use crate::{buttons, config_path, engine, i18n, load, system, try_load, Config};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSApplicationDelegate, NSImage, NSMenu,
    NSMenuItem, NSRunningApplication, NSStatusBar, NSStatusItem, NSVariableStatusItemLength, NSWorkspace,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString, NSTimer};
use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::SystemTime;

const LOGIN_LABEL: &str = "local.buenotty.openmacmouse";
const POINTER_REFRESH_TICKS: u32 = 20; // 10 s: a mouse plugged in later gets the setting too

#[derive(Default)]
struct Ivars {
    settings: RefCell<Option<Child>>,
    status: OnceCell<Retained<NSStatusItem>>,
    modified: Cell<Option<SystemTime>>,
    config: RefCell<Config>,
    front: RefCell<String>,
    ticks: Cell<u32>,
    pointer: Cell<Option<f64>>, // what we last imposed on the system, if anything
    working: Cell<Option<bool>>,
    program: Cell<Option<SystemTime>>, // our own file when we started
    replaced: Cell<(Option<SystemTime>, u32)>,
}

const SETTLE_TICKS: u32 = 6; // 3 s without changes: the copy over the app is finished

fn program_time() -> Option<SystemTime> {
    std::fs::metadata(std::env::current_exe().ok()?).and_then(|m| m.modified()).ok()
}

// The window asks this file, not its own permission: only the agent's tap counts.
fn status_path() -> PathBuf {
    config_path().with_file_name("agent.status")
}

fn write_status(working: bool) {
    let _ = if working {
        std::fs::write(status_path(), std::process::id().to_string())
    } else {
        std::fs::remove_file(status_path())
    };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        // Opening the app again from Finder while it runs.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _app: &NSApplication, _visible: bool) -> bool {
            self.show_settings();
            false
        }
    }

    impl Delegate {
        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            self.show_settings();
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            if let Some(c) = self.ivars().settings.borrow_mut().as_mut() {
                let _ = c.kill();
            }
            self.set_pointer(None);
            buttons::reset();
            write_status(false);
            std::process::exit(0);
        }

        #[unsafe(method(tick:))]
        fn tick(&self, _timer: &NSTimer) {
            // Quit rather than keep a dead tap in the input path; launchd starts us again.
            if engine::lost_permission() {
                std::process::exit(1);
            }
            let v = self.ivars();
            self.restart_if_replaced();
            let working = engine::working();
            if v.working.get() != Some(working) {
                v.working.set(Some(working));
                write_status(working);
            }
            let ticks = v.ticks.get().wrapping_add(1);
            v.ticks.set(ticks);
            let mut dirty = false;
            let modified = std::fs::metadata(config_path()).and_then(|m| m.modified()).ok();
            if modified != v.modified.get() {
                v.modified.set(modified);
                if let Some(cfg) = try_load() {
                    self.apply(cfg);
                    dirty = true;
                }
            }
            let front = NSWorkspace::sharedWorkspace()
                .frontmostApplication()
                .and_then(|a| a.bundleIdentifier())
                .map(|s| s.to_string())
                .unwrap_or_default();
            if *v.front.borrow() != front {
                *v.front.borrow_mut() = front;
                dirty = true;
            }
            if dirty {
                self.push_engine();
            }
            system::refresh_keyboard_layout();
            if ticks.is_multiple_of(POINTER_REFRESH_TICKS) && v.pointer.get().is_some() {
                system::set_pointer_speed(v.pointer.get());
            }
        }
    }
);

impl Delegate {
    fn push_engine(&self) {
        let v = self.ivars();
        engine::set_config(&v.config.borrow().for_app(&v.front.borrow()));
    }

    // An update copied over the app must take effect without quitting by hand.
    fn restart_if_replaced(&self) {
        let v = self.ivars();
        let now = program_time();
        if now.is_none() || now == v.program.get() {
            return;
        }
        let (seen, ticks) = v.replaced.get();
        let ticks = if seen == now { ticks + 1 } else { 0 };
        v.replaced.set((now, ticks));
        if ticks < SETTLE_TICKS {
            return;
        }
        let window_open = v.settings.borrow_mut().as_mut().is_some_and(|c| {
            let open = matches!(c.try_wait(), Ok(None));
            let _ = c.kill();
            open
        });
        self.set_pointer(None);
        buttons::reset();
        write_status(false);
        // The login job is restarted by launchd itself after a failed exit.
        if std::env::var("XPC_SERVICE_NAME").is_ok_and(|n| n == LOGIN_LABEL) {
            std::process::exit(1);
        }
        let bundle = std::env::current_exe().ok().and_then(|p| p.ancestors().nth(3).map(PathBuf::from));
        if let Some(bundle) = bundle {
            let flag = if window_open { "" } else { "--args --background" };
            let _ = Command::new("/bin/sh").arg("-c").arg(format!("sleep 1; /usr/bin/open -n \"$0\" {flag}")).arg(bundle).spawn();
        }
        std::process::exit(0);
    }

    // Only touches the system value if the user asked for it, and puts it back afterwards.
    fn set_pointer(&self, speed: Option<f64>) {
        if self.ivars().pointer.get() != speed {
            if !system::set_pointer_speed(speed) {
                eprintln!("could not change the pointer speed");
            }
            self.ivars().pointer.set(speed);
        }
    }

    fn apply(&self, cfg: Config) {
        i18n::set_language(&cfg.language);
        sync_login_item(cfg.open_at_login);
        let custom = cfg.enabled && cfg.custom_pointer;
        self.set_pointer(custom.then(|| if cfg.no_acceleration { -1.0 } else { cfg.tracking_speed as f64 }));
        if let Some(s) = self.ivars().status.get() {
            s.setVisible(cfg.menu_bar_icon);
            if let Some(menu) = s.menu(self.mtm()) {
                for (i, title) in ["Open Settings…", "Quit Open Mac Mouse"].into_iter().enumerate() {
                    if let Some(item) = menu.itemAtIndex(i as isize) {
                        item.setTitle(&NSString::from_str(i18n::tr(title)));
                    }
                }
            }
        }
        *self.ivars().config.borrow_mut() = cfg;
    }

    fn show_settings(&self) {
        let mut slot = self.ivars().settings.borrow_mut();
        if let Some(child) = slot.as_mut() {
            if matches!(child.try_wait(), Ok(None)) {
                if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(child.id() as i32) {
                    app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
                }
                return;
            }
        }
        *slot = spawn_settings();
    }
}

const SIGTERM: i32 = 15;
extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
    fn proc_pidpath(pid: i32, buf: *mut u8, size: u32) -> i32;
}

fn exe_of(pid: i32) -> Option<PathBuf> {
    let mut buf = [0u8; 4096];
    let n = unsafe { proc_pidpath(pid, buf.as_mut_ptr(), buf.len() as u32) };
    (n > 0).then(|| PathBuf::from(String::from_utf8_lossy(&buf[..n as usize]).into_owned()))
}

// The window program sits next to this one inside the app bundle.
fn spawn_settings() -> Option<Child> {
    let program = std::env::current_exe().ok()?.with_file_name("OpenMacMouseSettings");
    Command::new(&program).spawn().map_err(|e| eprintln!("could not open {}: {e}", program.display())).ok()
}

fn plist(exe: &str) -> String {
    let exe = exe.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>{LOGIN_LABEL}</string>
    <key>ProgramArguments</key><array><string>{exe}</string><string>--background</string></array>
    <key>RunAtLoad</key><true/>
    <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
    <key>ProcessType</key><string>Interactive</string>
</dict>
</plist>
"#
    )
}

// launchd reads the file at the next login, so nothing is started twice now.
fn sync_login_item(on: bool) {
    let Ok(home) = std::env::var("HOME") else { return };
    let path = PathBuf::from(home).join(format!("Library/LaunchAgents/{LOGIN_LABEL}.plist"));
    if !on {
        let _ = std::fs::remove_file(path);
        return;
    }
    // Only an installed app: a copy run from the DMG or from cargo would leave a dead path behind.
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.to_string_lossy();
    if !exe.contains(".app/Contents/MacOS/") || exe.starts_with("/Volumes/") || exe.contains("/AppTranslocation/") {
        return;
    }
    let text = plist(&exe);
    if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&path, text) {
        eprintln!("could not write {}: {e}", path.display());
    }
}

pub fn run(background: bool) {
    // One engine only: two event taps would scroll twice.
    let lock_path = config_path().with_file_name("agent.lock");
    if let Some(dir) = lock_path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let open = || std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&lock_path);
    let Ok(mut lock) = open() else { return };
    if lock.try_lock().is_err() {
        // A copy from another place (an old disk image, say) holds the lock: the one just opened wins.
        let holder = std::fs::read_to_string(&lock_path).ok().and_then(|s| s.trim().parse::<i32>().ok());
        let other_copy = holder.is_some_and(|pid| exe_of(pid).is_some_and(|p| Some(p) != std::env::current_exe().ok()));
        if background || !other_copy {
            if !background {
                spawn_settings();
            }
            return;
        }
        unsafe { kill(holder.unwrap_or(0), SIGTERM) };
        if !(0..30).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            lock.try_lock().is_ok()
        }) {
            return;
        }
    }
    {
        use std::io::Write;
        let _ = lock.set_len(0).and_then(|_| write!(lock, "{}", std::process::id()));
    }

    let mtm = MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let this = Delegate::alloc(mtm).set_ivars(Ivars::default());
    let delegate: Retained<Delegate> = unsafe { msg_send![super(this), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));

    let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status.button(mtm) {
        let name = NSString::from_str("computermouse.fill");
        let label = NSString::from_str("Open Mac Mouse");
        match NSImage::imageWithSystemSymbolName_accessibilityDescription(&name, Some(&label)) {
            Some(image) => button.setImage(Some(&image)),
            None => button.setTitle(&NSString::from_str("OMM")),
        }
    }
    let menu = NSMenu::new(mtm);
    for (title, action) in [("Open Settings…", sel!(openSettings:)), ("Quit Open Mac Mouse", sel!(quit:))] {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(""),
            )
        };
        unsafe { item.setTarget(Some(&delegate)) };
        menu.addItem(&item);
    }
    status.setMenu(Some(&menu));
    let _ = delegate.ivars().status.set(status);

    delegate.ivars().program.set(program_time());
    system::refresh_keyboard_layout();
    delegate.apply(load());
    delegate.push_engine();
    engine::start();
    unsafe { NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(0.5, &delegate, sel!(tick:), None, true) };
    if !background {
        delegate.show_settings();
    }
    app.run();
}
