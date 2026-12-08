// Menu bar texts. The window has its own table in settings/Settings.swift.
use objc2_foundation::NSLocale;
use std::sync::atomic::{AtomicBool, Ordering};

static PORTUGUESE: AtomicBool = AtomicBool::new(false);

pub fn set_language(choice: &str) {
    let pt = match choice {
        "pt" => true,
        "en" => false,
        _ => NSLocale::preferredLanguages().firstObject().is_some_and(|l| l.to_string().starts_with("pt")),
    };
    PORTUGUESE.store(pt, Ordering::Relaxed);
}

pub fn tr(english: &'static str) -> &'static str {
    if !PORTUGUESE.load(Ordering::Relaxed) {
        return english;
    }
    PT.iter().find(|(en, _)| *en == english).map_or(english, |(_, pt)| pt)
}

const PT: &[(&str, &str)] = &[
    ("Open Settings…", "Abrir Ajustes…"),
    ("Quit Open Mac Mouse", "Encerrar Open Mac Mouse"),
];
