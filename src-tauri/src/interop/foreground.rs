//! Name of the executable that owns the foreground window, plus an event-driven
//! `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` watcher so scene auto-switching needs no polling.
//! Uses only `PROCESS_QUERY_LIMITED_INFORMATION` (via `query_process_image_info`).

use crate::interop::sessions::query_process_image_info;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    PostThreadMessageW, TranslateMessage, EVENT_SYSTEM_FOREGROUND, MSG, OBJID_WINDOW,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_QUIT,
};

/// Lower-cased exe name (e.g. `cs2.exe`) of the foreground window's process, if any.
pub fn foreground_exe_name() -> Option<String> {
    unsafe { exe_name_for_hwnd(GetForegroundWindow()) }
}

unsafe fn exe_name_for_hwnd(hwnd: HWND) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return None;
    }
    query_process_image_info(pid).map(|(name, _)| name.to_ascii_lowercase())
}

thread_local! {
    static FOREGROUND_CB: RefCell<Option<Box<dyn FnMut(String)>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if id_object != OBJID_WINDOW.0 {
        return;
    }
    if let Some(exe) = exe_name_for_hwnd(hwnd) {
        FOREGROUND_CB.with(|cell| {
            if let Some(cb) = cell.borrow_mut().as_mut() {
                cb(exe);
            }
        });
    }
}

pub struct ForegroundWatchHandle {
    thread_id: Arc<AtomicU32>,
}

impl ForegroundWatchHandle {
    pub fn stop(&self) {
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Spawns a dedicated message-loop thread with `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` and
/// invokes `on_change(exe_name)` whenever the foreground window's executable changes.
pub fn spawn_foreground_watcher<F>(on_change: F) -> ForegroundWatchHandle
where
    F: FnMut(String) + Send + 'static,
{
    let thread_id = Arc::new(AtomicU32::new(0));
    let tid_clone = Arc::clone(&thread_id);

    let _ = std::thread::Builder::new()
        .name("scene-watch".into())
        .spawn(move || unsafe {
            let current_tid = windows::Win32::System::Threading::GetCurrentThreadId();
            tid_clone.store(current_tid, Ordering::Release);

            FOREGROUND_CB.with(|cell| {
                *cell.borrow_mut() = Some(Box::new(on_change));
            });

            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );

            if hook.is_invalid() {
                crate::state::logging::warn("SetWinEventHook(EVENT_SYSTEM_FOREGROUND) failed");
            } else {
                // Emit initial foreground app once so an already-focused auto-app applies right away.
                if let Some(exe) = foreground_exe_name() {
                    FOREGROUND_CB.with(|cell| {
                        if let Some(cb) = cell.borrow_mut().as_mut() {
                            cb(exe);
                        }
                    });
                }

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                let _ = UnhookWinEvent(hook);
            }

            FOREGROUND_CB.with(|cell| {
                *cell.borrow_mut() = None;
            });
        });

    ForegroundWatchHandle { thread_id }
}
