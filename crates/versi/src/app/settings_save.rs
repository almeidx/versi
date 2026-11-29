use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::settings::AppSettings;

use super::Versi;

const SAVE_DEBOUNCE: Duration = Duration::from_millis(250);

/// The newest settings not yet written by a background save.
static PENDING: Mutex<Option<AppSettings>> = Mutex::new(None);
/// Held while writing; taken before reading `PENDING` so an older write never lands last.
static WRITING: Mutex<()> = Mutex::new(());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn save(settings: &AppSettings) {
    // Handler tests must never overwrite the developer's own settings file.
    if cfg!(test) {
        return;
    }
    if let Err(error) = settings.save() {
        log::error!("Failed to save settings: {error}");
    }
}

impl Versi {
    /// Saves the settings off the UI thread; rapid changes are written once.
    pub(crate) fn save_settings_with_log(&self) {
        let already_scheduled = lock(&PENDING).replace(self.settings.clone()).is_some();
        if already_scheduled {
            return;
        }
        std::thread::spawn(|| {
            std::thread::sleep(SAVE_DEBOUNCE);
            let _writing = lock(&WRITING);
            let pending = lock(&PENDING).take();
            if let Some(settings) = pending {
                save(&settings);
            }
        });
    }

    /// Saves the settings before returning, superseding any background save.
    pub(crate) fn save_settings_with_log_sync(&self) {
        let _writing = lock(&WRITING);
        *lock(&PENDING) = None;
        save(&self.settings);
    }
}
