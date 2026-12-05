//! System-wide Win32 `RegisterHotKey` manager on a dedicated message-loop thread.
//! Works even when the WebView2 window is closed to the system tray.

use crate::state::app_settings::GlobalHotkeys;
use crate::state::logging;
use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{mpsc, Mutex};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN, VK_ADD, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10, VK_F11,
    VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME, VK_INSERT, VK_LEFT,
    VK_MULTIPLY, VK_NEXT, VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4, VK_NUMPAD5,
    VK_NUMPAD6, VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD,
    VK_OEM_PLUS, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW,
    PostQuitMessage, RegisterClassExW, TranslateMessage, HWND_MESSAGE, MSG, WM_APP, WM_DESTROY,
    WM_HOTKEY, WNDCLASSEXW,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    MuteMic = 1,
    MuteAll = 2,
    NextScene = 3,
    ChatMixUp = 4,
    ChatMixDown = 5,
}

impl HotkeyAction {
    fn from_id(id: i32) -> Option<Self> {
        match id {
            1 => Some(Self::MuteMic),
            2 => Some(Self::MuteAll),
            3 => Some(Self::NextScene),
            4 => Some(Self::ChatMixUp),
            5 => Some(Self::ChatMixDown),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::MuteMic => "Mute Mic",
            Self::MuteAll => "Mute All",
            Self::NextScene => "Next Scene",
            Self::ChatMixUp => "ChatMix Up",
            Self::ChatMixDown => "ChatMix Down",
        }
    }
}

/// Parses a shortcut string such as `"Ctrl+Shift+M"` or `"Alt+F9"` into Win32 modifiers + VK.
pub fn parse_hotkey(spec: &str) -> Result<(HOT_KEY_MODIFIERS, u32), String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Hotkey cannot be empty".into());
    }
    let parts: Vec<&str> = trimmed.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return Err(format!("Invalid hotkey '{spec}'"));
    }

    let mut mods = MOD_NOREPEAT;
    let mut vk: Option<u32> = None;

    for (idx, part) in parts.iter().enumerate() {
        let lower = part.to_ascii_lowercase();
        let is_last = idx + 1 == parts.len();
        if !is_last {
            match lower.as_str() {
                "ctrl" | "control" => mods |= MOD_CONTROL,
                "alt" => mods |= MOD_ALT,
                "shift" => mods |= MOD_SHIFT,
                "win" | "meta" | "super" => mods |= MOD_WIN,
                _ => return Err(format!("Unknown modifier '{part}' in '{spec}'")),
            }
        } else {
            vk = Some(parse_vk(&lower).ok_or_else(|| format!("Unknown key '{part}' in '{spec}'"))?);
        }
    }

    let vk = vk.ok_or_else(|| format!("Missing key in '{spec}'"))?;
    if mods == MOD_NOREPEAT {
        return Err(format!("Hotkey '{spec}' must include at least one modifier (Ctrl, Alt, Shift, or Win)"));
    }
    Ok((mods, vk))
}

fn parse_vk(key: &str) -> Option<u32> {
    if key.len() == 1 {
        let b = key.as_bytes()[0];
        if b.is_ascii_alphanumeric() {
            return Some(u32::from(b.to_ascii_uppercase()));
        }
    }
    match key {
        "f1" => Some(u32::from(VK_F1.0)),
        "f2" => Some(u32::from(VK_F2.0)),
        "f3" => Some(u32::from(VK_F3.0)),
        "f4" => Some(u32::from(VK_F4.0)),
        "f5" => Some(u32::from(VK_F5.0)),
        "f6" => Some(u32::from(VK_F6.0)),
        "f7" => Some(u32::from(VK_F7.0)),
        "f8" => Some(u32::from(VK_F8.0)),
        "f9" => Some(u32::from(VK_F9.0)),
        "f10" => Some(u32::from(VK_F10.0)),
        "f11" => Some(u32::from(VK_F11.0)),
        "f12" => Some(u32::from(VK_F12.0)),
        "up" | "arrowup" => Some(u32::from(VK_UP.0)),
        "down" | "arrowdown" => Some(u32::from(VK_DOWN.0)),
        "left" | "arrowleft" => Some(u32::from(VK_LEFT.0)),
        "right" | "arrowright" => Some(u32::from(VK_RIGHT.0)),
        "space" => Some(u32::from(VK_SPACE.0)),
        "enter" | "return" => Some(u32::from(VK_RETURN.0)),
        "tab" => Some(u32::from(VK_TAB.0)),
        "esc" | "escape" => Some(u32::from(VK_ESCAPE.0)),
        "insert" => Some(u32::from(VK_INSERT.0)),
        "delete" | "del" => Some(u32::from(VK_DELETE.0)),
        "home" => Some(u32::from(VK_HOME.0)),
        "end" => Some(u32::from(VK_END.0)),
        "pageup" => Some(u32::from(VK_PRIOR.0)),
        "pagedown" => Some(u32::from(VK_NEXT.0)),
        "numpad0" => Some(u32::from(VK_NUMPAD0.0)),
        "numpad1" => Some(u32::from(VK_NUMPAD1.0)),
        "numpad2" => Some(u32::from(VK_NUMPAD2.0)),
        "numpad3" => Some(u32::from(VK_NUMPAD3.0)),
        "numpad4" => Some(u32::from(VK_NUMPAD4.0)),
        "numpad5" => Some(u32::from(VK_NUMPAD5.0)),
        "numpad6" => Some(u32::from(VK_NUMPAD6.0)),
        "numpad7" => Some(u32::from(VK_NUMPAD7.0)),
        "numpad8" => Some(u32::from(VK_NUMPAD8.0)),
        "numpad9" => Some(u32::from(VK_NUMPAD9.0)),
        "numpadadd" | "plus" | "=" => Some(u32::from(VK_OEM_PLUS.0)),
        "add" => Some(u32::from(VK_ADD.0)),
        "numpadsubtract" | "minus" | "-" => Some(u32::from(VK_OEM_MINUS.0)),
        "subtract" => Some(u32::from(VK_SUBTRACT.0)),
        "multiply" => Some(u32::from(VK_MULTIPLY.0)),
        "," | "comma" => Some(u32::from(VK_OEM_COMMA.0)),
        "." | "period" => Some(u32::from(VK_OEM_PERIOD.0)),
        _ => None,
    }
}

fn collect_bindings(hotkeys: &GlobalHotkeys) -> Result<Vec<(HotkeyAction, HOT_KEY_MODIFIERS, u32)>, String> {
    let entries = [
        (HotkeyAction::MuteMic, &hotkeys.mute_mic),
        (HotkeyAction::MuteAll, &hotkeys.mute_all),
        (HotkeyAction::NextScene, &hotkeys.next_scene),
        (HotkeyAction::ChatMixUp, &hotkeys.chat_mix_up),
        (HotkeyAction::ChatMixDown, &hotkeys.chat_mix_down),
    ];
    let mut parsed = Vec::new();
    for (action, spec) in entries {
        if let Some(s) = spec.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let (mods, vk) = parse_hotkey(s)?;
            parsed.push((action, mods, vk));
        }
    }
    Ok(parsed)
}

const WM_APP_RELOAD: u32 = WM_APP + 1;
const WM_APP_STOP: u32 = WM_APP + 2;

static HOTKEY_HWND: AtomicIsize = AtomicIsize::new(0);
static PENDING_BINDINGS: Mutex<Option<(GlobalHotkeys, mpsc::Sender<Result<(), String>>)>> =
    Mutex::new(None);

unsafe extern "system" fn hotkey_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_STOP => {
            unregister_all(hwnd);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            HOTKEY_HWND.store(0, Ordering::Release);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn unregister_all(hwnd: HWND) {
    for id in 1..=5 {
        let _ = UnregisterHotKey(hwnd, id);
    }
}

unsafe fn register_bindings(hwnd: HWND, hotkeys: &GlobalHotkeys) -> Result<(), String> {
    let bindings = collect_bindings(hotkeys)?;
    unregister_all(hwnd);
    for (action, mods, vk) in bindings {
        if let Err(err) = RegisterHotKey(hwnd, action as i32, mods, vk) {
            unregister_all(hwnd);
            return Err(format!(
                "Could not register global hotkey for {}: {err}",
                action.label()
            ));
        }
    }
    Ok(())
}

/// Starts the dedicated Win32 hotkey message-loop thread and registers `initial` hotkeys.
pub fn start<F>(initial: GlobalHotkeys, mut on_action: F)
where
    F: FnMut(HotkeyAction) + Send + 'static,
{
    let _ = std::thread::Builder::new()
        .name("global-hotkeys".into())
        .spawn(move || unsafe {
            let class_name = w!("StellarsHotkeyWindow");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(hotkey_wnd_proc),
                lpszClassName: class_name,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let hwnd = match CreateWindowExW(
                Default::default(),
                class_name,
                w!("StellarsHotkeys"),
                Default::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                None,
                None,
            ) {
                Ok(h) => h,
                Err(err) => {
                    logging::warn(&format!("Failed to create global hotkey window: {err}"));
                    return;
                }
            };

            HOTKEY_HWND.store(hwnd.0 as isize, Ordering::Release);
            if let Err(err) = register_bindings(hwnd, &initial) {
                logging::warn(&err);
            }

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_HOTKEY {
                    if let Some(action) = HotkeyAction::from_id(msg.wParam.0 as i32) {
                        on_action(action);
                    }
                    continue;
                }
                if msg.message == WM_APP_RELOAD {
                    let pending = PENDING_BINDINGS
                        .lock()
                        .ok()
                        .and_then(|mut g| g.take());
                    if let Some((next, reply)) = pending {
                        let res = register_bindings(hwnd, &next);
                        let _ = reply.send(res);
                    }
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            HOTKEY_HWND.store(0, Ordering::Release);
        });
}

/// Validates and applies a new set of global hotkeys on the running hotkey thread.
pub fn apply(hotkeys: &GlobalHotkeys) -> Result<(), String> {
    // Validate syntax first even if the hotkey thread hasn't finished initializing yet.
    let _ = collect_bindings(hotkeys)?;
    let raw = HOTKEY_HWND.load(Ordering::Acquire);
    if raw == 0 {
        return Ok(());
    }
    let (tx, rx) = mpsc::channel();
    {
        let mut guard = PENDING_BINDINGS
            .lock()
            .map_err(|_| "Hotkey lock poisoned".to_string())?;
        *guard = Some((hotkeys.clone(), tx));
    }
    unsafe {
        PostMessageW(
            HWND(raw as *mut c_void),
            WM_APP_RELOAD,
            WPARAM(0),
            LPARAM(0),
        )
        .map_err(|e| format!("Failed to notify hotkey thread: {e}"))?;
    }
    rx.recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|_| "Timed out applying global hotkeys".to_string())?
}

pub fn stop() {
    let raw = HOTKEY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut c_void),
                WM_APP_STOP,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_hotkeys() {
        let (mods, vk) = parse_hotkey("Ctrl+Shift+M").unwrap();
        assert_eq!(mods, MOD_NOREPEAT | MOD_CONTROL | MOD_SHIFT);
        assert_eq!(vk, u32::from(b'M'));

        let (mods, vk) = parse_hotkey("Alt+F9").unwrap();
        assert_eq!(mods, MOD_NOREPEAT | MOD_ALT);
        assert_eq!(vk, u32::from(VK_F9.0));
    }

    #[test]
    fn rejects_hotkey_without_modifier_or_unknown_key() {
        assert!(parse_hotkey("M").is_err());
        assert!(parse_hotkey("Ctrl+NotAKey").is_err());
        assert!(parse_hotkey("").is_err());
    }
}
