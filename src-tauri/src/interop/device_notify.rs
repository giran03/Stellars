//! COM `IMMNotificationClient` listener for Windows audio endpoint add/remove/state/default changes.
//! Replaces periodic `enumerate_audio_endpoints()` polling with event-driven notifications.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use windows::core::{implement, PCWSTR};
use windows::Win32::Media::Audio::{
    EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
    MMDeviceEnumerator, DEVICE_STATE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

const DEBOUNCE_WINDOW: Duration = Duration::from_millis(200);
const MAX_DEBOUNCE_SPAN: Duration = Duration::from_millis(600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceNotifyEvent {
    TopologyChanged,
    DefaultChanged,
    Stop,
}

#[implement(IMMNotificationClient)]
struct NotificationClient {
    tx: mpsc::Sender<DeviceNotifyEvent>,
}

impl IMMNotificationClient_Impl for NotificationClient_Impl {
    fn OnDeviceStateChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _dwnewstate: DEVICE_STATE,
    ) -> windows::core::Result<()> {
        let _ = self.tx.send(DeviceNotifyEvent::TopologyChanged);
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.tx.send(DeviceNotifyEvent::TopologyChanged);
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.tx.send(DeviceNotifyEvent::TopologyChanged);
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        _flow: EDataFlow,
        _role: ERole,
        _pwstrdefaultdeviceid: &PCWSTR,
    ) -> windows::core::Result<()> {
        let _ = self.tx.send(DeviceNotifyEvent::DefaultChanged);
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

pub struct DeviceWatchHandle {
    tx: mpsc::Sender<DeviceNotifyEvent>,
    stopped: Arc<AtomicBool>,
}

impl DeviceWatchHandle {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.tx.send(DeviceNotifyEvent::Stop);
    }
}

/// Registers an `IMMNotificationClient` on a dedicated MTA thread and invokes `on_change(default_changed)`
/// debounced (~200ms) whenever audio endpoints are added, removed, change state, or change default.
pub fn spawn_device_watcher<F>(mut on_change: F) -> DeviceWatchHandle
where
    F: FnMut(bool) + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<DeviceNotifyEvent>();
    let stopped = Arc::new(AtomicBool::new(false));
    let handle = DeviceWatchHandle {
        tx: tx.clone(),
        stopped: Arc::clone(&stopped),
    };

    let _ = std::thread::Builder::new()
        .name("device-watch".into())
        .spawn(move || unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let com_ok = hr.is_ok();

            let enumerator: Option<IMMDeviceEnumerator> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
            let client: Option<IMMNotificationClient> = enumerator.as_ref().and_then(|e| {
                let c: IMMNotificationClient = NotificationClient { tx }.into();
                e.RegisterEndpointNotificationCallback(&c).ok().map(|()| c)
            });

            if enumerator.is_none() || client.is_none() {
                crate::state::logging::warn(
                    "IMMNotificationClient registration failed; device hotplug notifications unavailable",
                );
            }

            while !stopped.load(Ordering::Acquire) {
                let first = match rx.recv() {
                    Ok(ev) => ev,
                    Err(_) => break,
                };
                if first == DeviceNotifyEvent::Stop || stopped.load(Ordering::Acquire) {
                    break;
                }
                let mut default_changed = first == DeviceNotifyEvent::DefaultChanged;
                let burst_start = Instant::now();
                while burst_start.elapsed() < MAX_DEBOUNCE_SPAN {
                    match rx.recv_timeout(DEBOUNCE_WINDOW) {
                        Ok(DeviceNotifyEvent::Stop) => {
                            stopped.store(true, Ordering::Release);
                            break;
                        }
                        Ok(DeviceNotifyEvent::DefaultChanged) => {
                            default_changed = true;
                        }
                        Ok(DeviceNotifyEvent::TopologyChanged) => {}
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            stopped.store(true, Ordering::Release);
                            break;
                        }
                    }
                }
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                on_change(default_changed);
            }

            if let (Some(e), Some(c)) = (enumerator, client) {
                let _ = e.UnregisterEndpointNotificationCallback(&c);
            }
            if com_ok {
                CoUninitialize();
            }
        });

    handle
}
