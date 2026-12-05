use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Behaviour of the window close (X) button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseBehavior {
    /// Close the window but keep the audio engine running in the system tray.
    Tray,
    /// Quit Stellars completely (engine included).
    Quit,
}

/// What Stellars does about new releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateMode {
    /// Never look for updates by itself (the "Check for updates" button still works).
    Off,
    /// Look for updates and tell the user; installing is the user's choice.
    #[default]
    Notify,
    /// Install a new version by itself once the PC has been idle for a while.
    Automatic,
}

/// How much of the interface is shown. The mode only hides or reveals controls; it never
/// changes audio values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InterfaceMode {
    Simple,
    Advanced,
}

/// Colour theme, kept here (as well as in the window) so the native tray menu can match the app
/// while the window is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    /// Follow the Windows app theme.
    System,
}

/// Settings files written before the modes existed belong to people already using the full
/// interface, so a missing field means "advanced" (new installs use `Default`, i.e. simple).
fn existing_install_mode() -> InterfaceMode {
    InterfaceMode::Advanced
}

fn existing_install_chosen() -> bool {
    true
}

/// Global keyboard shortcuts (e.g. `"Ctrl+Shift+M"`), active even when the window is closed to tray.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct GlobalHotkeys {
    pub mute_mic: Option<String>,
    pub mute_all: Option<String>,
    pub next_scene: Option<String>,
    pub chat_mix_up: Option<String>,
    pub chat_mix_down: Option<String>,
}

/// Application-level (non-audio) preferences, persisted next to `config.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub launch_on_startup: bool,
    pub start_minimized: bool,
    pub close_behavior: CloseBehavior,
    pub minimize_to_tray: bool,
    pub always_on_top: bool,
    pub confirm_before_reset: bool,
    pub show_notifications: bool,
    pub show_tooltips: bool,
    pub reduce_motion: bool,
    pub compact_mode: bool,
    pub auto_reconnect_devices: bool,
    /// Slow the live meters when the window is unfocused and stop them while it is hidden.
    pub save_resources_in_background: bool,
    pub onboarding_completed: bool,
    /// Older settings only; `update_mode` replaced it (see `load_from_path`).
    pub auto_check_updates: bool,
    pub update_mode: UpdateMode,
    pub last_update_check: Option<String>,
    #[serde(default = "existing_install_mode")]
    pub interface_mode: InterfaceMode,
    /// False until the user picks a mode (wizard or the side prompt); existing installs count as chosen.
    #[serde(default = "existing_install_chosen")]
    pub interface_mode_chosen: bool,
    /// Written by the window's theme switch (`set_app_theme`), never by the settings form.
    pub theme: ThemeMode,
    /// Set once the old software monitor gain has been reset to 1.0 (the slider is now the device
    /// volume). Internal: written by startup, never by the settings form.
    pub master_gain_reset: bool,
    /// Global keyboard shortcuts (active even when the window is closed to tray).
    #[serde(default)]
    pub hotkeys: GlobalHotkeys,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            launch_on_startup: false,
            start_minimized: false,
            close_behavior: CloseBehavior::Tray,
            minimize_to_tray: false,
            always_on_top: false,
            confirm_before_reset: true,
            show_notifications: true,
            show_tooltips: true,
            reduce_motion: false,
            compact_mode: false,
            auto_reconnect_devices: true,
            save_resources_in_background: true,
            onboarding_completed: false,
            auto_check_updates: true,
            update_mode: UpdateMode::Notify,
            last_update_check: None,
            interface_mode: InterfaceMode::Simple,
            interface_mode_chosen: false,
            theme: ThemeMode::Dark,
            master_gain_reset: false,
            hotkeys: GlobalHotkeys::default(),
        }
    }
}

impl AppSettings {
    pub fn default_path() -> PathBuf {
        match std::env::var("APPDATA") {
            Ok(appdata) => PathBuf::from(appdata)
                .join("StellarsSonar")
                .join("app_settings.json"),
            Err(_) => PathBuf::from("app_settings.json"),
        }
    }

    pub fn load_from_path(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| Self::from_json(&raw))
            .unwrap_or_default()
    }

    /// Parses a settings file. Files written before `updateMode` existed keep their choice:
    /// automatic checks switched off becomes `Off`.
    fn from_json(raw: &str) -> Option<Self> {
        let mut settings = serde_json::from_str::<AppSettings>(raw).ok()?;
        let has_mode = serde_json::from_str::<serde_json::Value>(raw)
            .ok()
            .is_some_and(|v| v.get("updateMode").is_some());
        if !has_mode && !settings.auto_check_updates {
            settings.update_mode = UpdateMode::Off;
        }
        Some(settings)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_files_keep_their_update_choice() {
        let off = AppSettings::from_json(r#"{"autoCheckUpdates":false}"#).unwrap();
        assert_eq!(off.update_mode, UpdateMode::Off);
        let on = AppSettings::from_json(r#"{"autoCheckUpdates":true}"#).unwrap();
        assert_eq!(on.update_mode, UpdateMode::Notify);
        let chosen = AppSettings::from_json(r#"{"autoCheckUpdates":false,"updateMode":"automatic"}"#).unwrap();
        assert_eq!(chosen.update_mode, UpdateMode::Automatic);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let parsed: AppSettings = serde_json::from_str(r#"{"startMinimized":true}"#).unwrap();
        assert!(parsed.start_minimized);
        assert_eq!(parsed.close_behavior, CloseBehavior::Tray);
        assert!(parsed.show_tooltips);
    }

    #[test]
    fn existing_settings_files_keep_the_advanced_interface() {
        let parsed: AppSettings = serde_json::from_str(r#"{"onboardingCompleted":true}"#).unwrap();
        assert_eq!(parsed.interface_mode, InterfaceMode::Advanced);
        assert!(parsed.interface_mode_chosen);
    }

    #[test]
    fn new_installs_start_simple_and_unchosen() {
        let fresh = AppSettings::default();
        assert_eq!(fresh.interface_mode, InterfaceMode::Simple);
        assert!(!fresh.interface_mode_chosen);
    }

    #[test]
    fn roundtrip_preserves_values() {
        let mut s = AppSettings::default();
        s.close_behavior = CloseBehavior::Quit;
        let restored: AppSettings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(restored, s);
    }
}
