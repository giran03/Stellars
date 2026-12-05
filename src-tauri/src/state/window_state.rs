//! Persists the main window's position, size, and maximized state in `window_state.json`.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONULL};

pub const MIN_WINDOW_WIDTH: u32 = 1024;
pub const MIN_WINDOW_HEIGHT: u32 = 700;
pub const DEFAULT_WINDOW_WIDTH: u32 = 1280;
pub const DEFAULT_WINDOW_HEIGHT: u32 = 820;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: 100,
            y: 100,
            width: DEFAULT_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
            maximized: false,
        }
    }
}

impl WindowState {
    pub fn path_in(data_dir: &Path) -> PathBuf {
        data_dir.join("window_state.json")
    }

    pub fn normalized(mut self) -> Self {
        self.width = self.width.max(MIN_WINDOW_WIDTH);
        self.height = self.height.max(MIN_WINDOW_HEIGHT);
        self
    }

    pub fn load(path: &Path) -> Option<Self> {
        let raw = std::fs::read_to_string(path).ok()?;
        let parsed: Self = serde_json::from_str(&raw).ok()?;
        Some(parsed.normalized())
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    /// True if at least one corner/center of the titlebar area sits on an active monitor,
    /// preventing off-screen restoration when a secondary display was unplugged.
    pub fn is_on_screen(&self) -> bool {
        let probes = [
            POINT { x: self.x + 32, y: self.y + 16 },
            POINT {
                x: self.x + (self.width as i32 / 2),
                y: self.y + 16,
            },
            POINT {
                x: self.x + self.width as i32 - 32,
                y: self.y + 16,
            },
        ];
        unsafe { probes.iter().any(|&pt| !MonitorFromPoint(pt, MONITOR_DEFAULTTONULL).is_invalid()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_min_size_clamp() {
        let state = WindowState {
            x: 120,
            y: 80,
            width: 500,
            height: 400,
            maximized: true,
        }
        .normalized();
        assert_eq!(state.width, MIN_WINDOW_WIDTH);
        assert_eq!(state.height, MIN_WINDOW_HEIGHT);
        assert!(state.maximized);

        let json = serde_json::to_string(&state).unwrap();
        let parsed: WindowState = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, state);
    }
}
