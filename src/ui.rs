// The settings window. It only edits config.json; the background process applies it.
use crate::i18n::{set_language, tr};
use crate::{buttons, config_path, default_remaps, engine, load, remap, system, Config, Profile};
use eframe::egui::{self, Color32, RichText};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const ICON_PNG: &[u8] = include_bytes!("../icon.png");
const MODIFIERS: [&str; 4] = ["Shift (⇧)", "Control (^)", "Option (⌥)", "Command (⌘)"];
const KINDS: [(&str, &str); 5] = [("click", "Click"), ("double", "Double click"), ("hold", "Hold"), ("drag", "Drag"), ("scroll", "Scroll")];
const WARNING: Color32 = Color32::from_rgb(230, 150, 60);
const OK: Color32 = Color32::from_rgb(53, 208, 165);

/// `--screenshot` mode, used for the pictures in the README.
pub struct Shot {
    pub path: String,
    pub tab: String,
    pub language: String,
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    General,
    Buttons,
    Scroll,
    Pointer,
    Apps,
    About,
}

const TABS: [(Tab, &str, &str); 6] = [
    (Tab::General, "general", "General"),
    (Tab::Buttons, "buttons", "Buttons"),
    (Tab::Scroll, "scrolling", "Scrolling"),
    (Tab::Pointer, "pointer", "Pointer"),
    (Tab::Apps, "apps", "Apps"),
    (Tab::About, "about", "About"),
];

struct App {
    cfg: Config,
    tab: Tab,
    logo: egui::TextureHandle,
    new_button: u8,
    new_kind: usize,
    update: Option<Receiver<Option<String>>>,
    newer: Option<String>,
    shot: Option<Shot>,
    frames: u32,
    shot_img: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

fn button_name(b: u8) -> String {
    if b == 3 {
        tr("Middle button").into()
    } else {
        format!("{} {b}", tr("Button"))
    }
}

fn kind_name(kind: &str) -> &'static str {
    tr(KINDS.iter().find(|(k, _)| *k == kind).map_or("Click", |(_, n)| n))
}

impl App {
    fn save_config(&self) {
        let p = config_path();
        let Ok(text) = serde_json::to_string_pretty(&self.cfg) else { return };
        // Rename so the background process never reads half a file.
        let tmp = p.with_extension("tmp");
        let written = p
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(&tmp, text))
            .and_then(|_| std::fs::rename(&tmp, &p));
        if let Err(e) = written {
            eprintln!("could not save settings: {e}");
        }
    }

    fn general(&mut self, ui: &mut egui::Ui, trusted: bool) -> bool {
        let c = &mut self.cfg;
        let mut ch = false;
        if trusted {
            ui.colored_label(OK, tr("Accessibility Access granted"));
        } else {
            accessibility_guide(ui);
        }
        ui.add_space(8.0);
        ui.add_enabled_ui(trusted, |ui| {
            ch |= ui.checkbox(&mut c.enabled, RichText::new(tr("Enable Open Mac Mouse")).strong()).changed();
        });
        ui.weak(tr(if trusted {
            "Keeps working in the background after you close this window"
        } else {
            "Locked until Accessibility Access is granted (see the steps above)"
        }));
        ui.add_space(10.0);
        ch |= ui.checkbox(&mut c.buttons_on, tr("Buttons")).changed();
        ch |= ui.checkbox(&mut c.scroll_on, tr("Scrolling")).changed();
        ui.add_space(10.0);
        ch |= ui.checkbox(&mut c.open_at_login, tr("Open at Login")).changed();
        ch |= ui.checkbox(&mut c.menu_bar_icon, tr("Show in Menu Bar")).changed();
        ui.weak(tr("Without the icon, open the app again to see this window"));
        ui.add_space(10.0);
        ch |= ui.checkbox(&mut c.check_for_updates, tr("Check for Updates")).changed();
        ui.weak(tr("Asks GitHub for the latest version when this window opens"));
        if let Some(v) = &self.newer {
            ui.horizontal(|ui| {
                ui.colored_label(OK, format!("{} {v}", tr("A new version is available:")));
                if ui.button(tr("Download")).clicked() {
                    system::run("/usr/bin/open", &[system::RELEASES_URL]);
                }
            });
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let label = ui.label(tr("Language"));
            let names = [("auto", tr("Automatic")), ("en", "English"), ("pt", "Português")];
            let current = names.iter().find(|n| n.0 == c.language).map_or(names[0].1, |n| n.1);
            egui::ComboBox::from_id_salt("language")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for (value, name) in names {
                        ch |= ui.selectable_value(&mut c.language, value.to_string(), name).changed();
                    }
                })
                .response
                .labelled_by(label.id);
        });
        if ch {
            set_language(&c.language);
        }
        ch
    }

    fn buttons(&mut self, ui: &mut egui::Ui) -> bool {
        let mut ch = false;
        ui.label(RichText::new(tr("Extra buttons (middle and side buttons)")).strong());
        ui.add_space(6.0);
        let mut removed = None;
        egui::Grid::new("remaps").num_columns(3).striped(true).spacing([14.0, 8.0]).show(ui, |ui| {
            for (i, m) in self.cfg.remaps.iter_mut().enumerate() {
                ui.label(format!("{} · {}", button_name(m.button), kind_name(&m.kind)));
                egui::ComboBox::from_id_salt(i).selected_text(tr_effect(&m.effect)).width(220.0).show_ui(ui, |ui| {
                    for e in buttons::effects_for(&m.kind) {
                        ch |= ui.selectable_value(&mut m.effect, e.to_string(), tr(e)).changed();
                    }
                });
                if ui.small_button("−").on_hover_text(tr("Remove")).clicked() {
                    removed = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = removed {
            self.cfg.remaps.remove(i);
            ch = true;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("new button").selected_text(button_name(self.new_button)).show_ui(ui, |ui| {
                for b in 3..=8 {
                    ui.selectable_value(&mut self.new_button, b, button_name(b));
                }
            });
            egui::ComboBox::from_id_salt("new kind").selected_text(kind_name(KINDS[self.new_kind].0)).show_ui(ui, |ui| {
                for (i, (_, name)) in KINDS.iter().enumerate() {
                    ui.selectable_value(&mut self.new_kind, i, tr(name));
                }
            });
            let kind = KINDS[self.new_kind].0;
            let taken = self.cfg.remaps.iter().any(|m| m.button == self.new_button && m.kind == kind);
            if ui.add_enabled(!taken, egui::Button::new(tr("Add"))).clicked() {
                self.cfg.remaps.push(remap(self.new_button, kind, buttons::effects_for(kind)[0]));
                ch = true;
            }
        });
        ui.add_space(8.0);
        ch |= ui.checkbox(&mut self.cfg.lock_pointer_during_drag, tr("Lock the pointer during click and drag")).changed();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(tr("Restore defaults:"));
            for (five, name) in [(false, "3-button mouse"), (true, "5+ button mouse")] {
                if ui.button(tr(name)).clicked() {
                    self.cfg.remaps = default_remaps(five);
                    ch = true;
                }
            }
        });
        ch
    }

    fn scroll(&mut self, ui: &mut egui::Ui) -> bool {
        let c = &mut self.cfg;
        let mut ch = false;
        egui::Grid::new("scroll").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
            let name = ui.label(tr("Smoothness"));
            let slider = egui::Slider::new(&mut c.smoothness, 0.0..=100.0)
                .integer()
                .custom_formatter(|v, _| if v < 1.0 { tr("Off").into() } else { format!("{v:.0}") });
            ch |= ui.add(slider).labelled_by(name.id).changed();
            ui.end_row();
            let name = ui.label(tr("Speed"));
            ui.add_enabled_ui(!c.system_speed, |ui| {
                ch |= ui.add(egui::Slider::new(&mut c.speed_level, 0.0..=100.0).integer()).labelled_by(name.id).changed();
            });
            ui.end_row();
        });
        ch |= ui.checkbox(&mut c.system_speed, tr("Use system scroll speed")).changed();
        ui.add_space(8.0);
        ch |= ui.checkbox(&mut c.reverse_direction, tr("Reverse Direction")).changed();
        ch |= ui.checkbox(&mut c.trackpad_simulation, tr("Trackpad Simulation")).changed();
        ui.weak(tr("Sends smooth scrolling as trackpad gestures"));
        ch |= ui.checkbox(&mut c.precise, tr("Scroll Precisely")).changed();
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Keyboard modifiers")).strong());
        egui::Grid::new("mods").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
            for (label, v) in [
                ("Scroll Horizontally", &mut c.mod_horizontal),
                ("Scroll Swiftly", &mut c.mod_swift),
                ("Scroll Precisely", &mut c.mod_precise),
                ("Zoom In or Out", &mut c.mod_zoom),
            ] {
                ui.label(tr(label));
                egui::ComboBox::from_id_salt(label).selected_text(MODIFIERS[(*v).min(3)]).width(170.0).show_ui(ui, |ui| {
                    for (k, n) in MODIFIERS.iter().enumerate() {
                        ch |= ui.selectable_value(v, k, *n).changed();
                    }
                });
                ui.end_row();
            }
        });
        ch
    }

    fn pointer(&mut self, ui: &mut egui::Ui) -> bool {
        let c = &mut self.cfg;
        let mut ch = ui.checkbox(&mut c.custom_pointer, tr("Change the pointer speed")).changed();
        ui.weak(tr("Off: the value from System Settings is used"));
        ui.add_space(8.0);
        ui.add_enabled_ui(c.custom_pointer, |ui| {
            ch |= ui.checkbox(&mut c.no_acceleration, tr("Turn off acceleration")).changed();
            ui.add_enabled_ui(!c.no_acceleration, |ui| {
                ui.horizontal(|ui| {
                    let name = ui.label(tr("Tracking speed"));
                    ch |= ui.add(egui::Slider::new(&mut c.tracking_speed, 0.0..=3.0)).labelled_by(name.id).changed();
                });
            });
        });
        ui.add_space(8.0);
        ui.weak(tr("Applies to mice only. Quitting the app restores your system value."));
        ch
    }

    fn apps(&mut self, ui: &mut egui::Ui) -> bool {
        let mut ch = false;
        ui.label(tr("Different behaviour while a given app is in front."));
        ui.add_space(8.0);
        egui::ComboBox::from_id_salt("add app").selected_text(tr("Add an app that is open")).width(260.0).show_ui(ui, |ui| {
            for (app, name) in running_apps() {
                if !self.cfg.profiles.iter().any(|p| p.app == app) && ui.selectable_label(false, &name).clicked() {
                    let reverse_direction = self.cfg.reverse_direction;
                    self.cfg.profiles.push(Profile { app, name, reverse_direction, ..Profile::default() });
                    ch = true;
                }
            }
        });
        ui.add_space(8.0);
        if self.cfg.profiles.is_empty() {
            ui.weak(tr("No app profiles yet."));
        }
        let mut removed = None;
        for (i, p) in self.cfg.profiles.iter_mut().enumerate() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&p.name).strong()).on_hover_text(&p.app);
                    if ui.small_button("−").on_hover_text(tr("Remove")).clicked() {
                        removed = Some(i);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ch |= ui.checkbox(&mut p.scroll_on, tr("Scrolling")).changed();
                    ch |= ui.checkbox(&mut p.reverse_direction, tr("Reverse Direction")).changed();
                    ch |= ui.checkbox(&mut p.buttons_on, tr("Buttons")).changed();
                });
            });
        }
        if let Some(i) = removed {
            self.cfg.profiles.remove(i);
            ch = true;
        }
        ch
    }

    fn about(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.add(egui::Image::new((self.logo.id(), egui::vec2(112.0, 112.0))));
            ui.heading("Open Mac Mouse");
            ui.weak(format!("{} {}", tr("Version"), env!("CARGO_PKG_VERSION")));
            ui.add_space(10.0);
            ui.label(tr("Free and open source."));
            ui.hyperlink_to("github.com/buenotty/open-mac-mouse", "https://github.com/buenotty/open-mac-mouse");
            ui.add_space(8.0);
            ui.weak(tr("Inspired by Mac Mouse Fix by Noah Nuebling. Not affiliated."));
        });
    }
}

fn tr_effect(effect: &str) -> &'static str {
    buttons::CLICK_EFFECTS
        .iter()
        .chain(&buttons::DRAG_EFFECTS)
        .chain(&buttons::SCROLL_EFFECTS)
        .find(|e| **e == effect)
        .map_or("?", |e| tr(e))
}

fn running_apps() -> Vec<(String, String)> {
    use objc2_app_kit::{NSApplicationActivationPolicy, NSWorkspace};
    let mut apps: Vec<(String, String)> = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .filter_map(|a| Some((a.bundleIdentifier()?.to_string(), a.localizedName()?.to_string())))
        .filter(|(id, _)| id != "local.buenotty.openmacmouse")
        .collect();
    apps.sort_by_key(|a| a.1.to_lowercase());
    apps
}

fn accessibility_guide(ui: &mut egui::Ui) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.colored_label(WARNING, RichText::new(tr("Accessibility Access is off: the app can't change your mouse yet")).strong());
        for step in [
            "1. Click the button below, then choose \"Open System Settings\".",
            "2. In Privacy & Security > Accessibility, switch Open Mac Mouse on.",
            "3. Not listed? Click \"+\" under the list and pick the app.",
            "4. Come back here: this window notices within a second.",
        ] {
            ui.label(tr(step));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Ask macOS for permission")).clicked() {
                engine::ask_permission();
            }
            if ui.button(tr("Open Accessibility Settings")).clicked() {
                system::run("/usr/bin/open", &["x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"]);
            }
            if ui.button(tr("Show this app in Finder")).clicked() {
                if let Some(exe) = std::env::current_exe().ok().and_then(|p| p.to_str().map(str::to_string)) {
                    system::run("/usr/bin/open", &["-R", &exe]);
                }
            }
        });
        ui.weak(tr("Still locked after an update? Remove the app from the list and add it again."));
    });
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.frames += 1;
        if let Some(shot) = &self.shot {
            if self.frames == 60 {
                let slot = self.shot_img.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    *slot.lock().unwrap() = Some(img);
                })));
            }
            if let Some(img) = self.shot_img.lock().unwrap().take() {
                let (w, h) = (img.width() as u32, img.height() as u32);
                let raw: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(w, h, raw) {
                    if let Err(e) = buf.save(&shot.path) {
                        eprintln!("could not save the screenshot: {e}");
                    }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
        if let Some(Ok(result)) = self.update.as_ref().map(|r| r.try_recv()) {
            self.newer = result;
            self.update = None;
        }

        egui::Panel::top("tabs").show(root, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                for (t, _, name) in TABS {
                    if ui.selectable_label(self.tab == t, RichText::new(tr(name)).size(15.0)).clicked() {
                        self.tab = t;
                    }
                    ui.add_space(6.0);
                }
            });
            ui.add_space(4.0);
        });

        let trusted = self.shot.is_some() || engine::is_trusted();
        ctx.request_repaint_after(Duration::from_secs(1));
        let mut changed = false;
        egui::CentralPanel::default().show(root, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| match self.tab {
                    Tab::General => changed = self.general(ui, trusted),
                    Tab::Buttons => changed = self.buttons(ui),
                    Tab::Scroll => changed = self.scroll(ui),
                    Tab::Pointer => changed = self.pointer(ui),
                    Tab::Apps => changed = self.apps(ui),
                    Tab::About => self.about(ui),
                });
            });
        });
        if changed && self.shot.is_none() {
            self.save_config();
        }
    }
}

pub fn run(shot: Option<Shot>) -> eframe::Result {
    let cfg = if shot.is_some() { Config::default() } else { load() };
    set_language(shot.as_ref().map_or(&cfg.language, |s| &s.language));
    system::refresh_keyboard_layout();
    let icon = eframe::icon_data::from_png_bytes(ICON_PNG).expect("embedded icon");
    let logo = egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
    let tab = TABS.iter().find(|t| shot.as_ref().is_some_and(|s| s.tab == t.1)).map_or(Tab::General, |t| t.0);
    let update = (shot.is_none() && cfg.check_for_updates).then(|| {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || send.send(system::newer_release()));
        receive
    });
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([600.0, 560.0]).with_title("Open Mac Mouse").with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "Open Mac Mouse",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(Box::new(App {
                cfg,
                tab,
                logo: cc.egui_ctx.load_texture("logo", logo, egui::TextureOptions::LINEAR),
                new_button: 4,
                new_kind: 0,
                update,
                newer: None,
                shot,
                frames: 0,
                shot_img: Default::default(),
            }))
        }),
    )
}
