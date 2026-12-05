//! Reads, sets, and watches the Windows (hardware) volume of an output device, the same level
//! as the Windows volume mixer. A missing or unset device falls back to the Windows default
//! output, exactly like the audio engine does.

use crate::interop::sessions::resolve_mmdevice;
use serde::Serialize;
use std::sync::mpsc;
use tauri::{AppHandle, Emitter};
use windows::core::implement;
use windows::Win32::Media::Audio::{eRender, AUDIO_VOLUME_NOTIFICATION_DATA};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputVolume {
    /// Device volume as a 0.0..=1.0 scalar (the percentage Windows shows).
    pub volume: f32,
    pub muted: bool,
}

fn endpoint(device_id: Option<&str>) -> Result<IAudioEndpointVolume, String> {
    let device = resolve_mmdevice(device_id, eRender)?;
    unsafe { device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }
        .map_err(|e| format!("Could not open the device volume: {e}"))
}

pub fn get_output_volume(device_id: Option<&str>) -> Result<OutputVolume, String> {
    let volume = endpoint(device_id)?;
    unsafe {
        Ok(OutputVolume {
            volume: volume
                .GetMasterVolumeLevelScalar()
                .map_err(|e| format!("Could not read the device volume: {e}"))?,
            muted: volume.GetMute().map(|m| m.as_bool()).unwrap_or(false),
        })
    }
}

pub fn set_output_volume(device_id: Option<&str>, level: f32) -> Result<f32, String> {
    let level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 0.0 };
    let volume = endpoint(device_id)?;
    unsafe {
        volume
            .SetMasterVolumeLevelScalar(level, std::ptr::null())
            .map_err(|e| format!("Could not set the device volume: {e}"))?;
    }
    Ok(level)
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    app: AppHandle,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if pnotify.is_null() {
            return Ok(());
        }
        let data = unsafe { &*pnotify };
        let payload = OutputVolume {
            volume: data.fMasterVolume.clamp(0.0, 1.0),
            muted: data.bMuted.as_bool(),
        };
        let _ = self.app.emit("hardware-volume-changed", payload);
        Ok(())
    }
}

enum WatchCmd {
    Rebind(Option<String>),
    Stop,
}

/// Manages an `IAudioEndpointVolumeCallback` subscription on a dedicated MTA COM thread so
/// hardware volume/mute changes push `"hardware-volume-changed"` to the frontend without polling.
pub struct EndpointVolumeWatcher {
    tx: mpsc::Sender<WatchCmd>,
}

impl EndpointVolumeWatcher {
    pub fn spawn(app: AppHandle, initial_device_id: Option<String>) -> Self {
        let (tx, rx) = mpsc::channel::<WatchCmd>();
        let _ = tx.send(WatchCmd::Rebind(initial_device_id));

        let _ = std::thread::Builder::new()
            .name("endpoint-vol-watch".into())
            .spawn(move || unsafe {
                let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                let com_ok = hr.is_ok();
                let mut current: Option<(IAudioEndpointVolume, IAudioEndpointVolumeCallback)> = None;

                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        WatchCmd::Rebind(device_id) => {
                            if let Some((vol, cb)) = current.take() {
                                let _ = vol.UnregisterControlChangeNotify(&cb);
                            }
                            if let Ok(vol) = endpoint(device_id.as_deref()) {
                                let cb: IAudioEndpointVolumeCallback =
                                    VolumeCallback { app: app.clone() }.into();
                                if vol.RegisterControlChangeNotify(&cb).is_ok() {
                                    if let (Ok(level), muted) = (
                                        vol.GetMasterVolumeLevelScalar(),
                                        vol.GetMute().map(|m| m.as_bool()).unwrap_or(false),
                                    ) {
                                        let _ = app.emit(
                                            "hardware-volume-changed",
                                            OutputVolume {
                                                volume: level.clamp(0.0, 1.0),
                                                muted,
                                            },
                                        );
                                    }
                                    current = Some((vol, cb));
                                }
                            }
                        }
                        WatchCmd::Stop => break,
                    }
                }

                if let Some((vol, cb)) = current.take() {
                    let _ = vol.UnregisterControlChangeNotify(&cb);
                }
                if com_ok {
                    CoUninitialize();
                }
            });

        Self { tx }
    }

    pub fn rebind(&self, device_id: Option<String>) {
        let _ = self.tx.send(WatchCmd::Rebind(device_id));
    }

    pub fn stop(&self) {
        let _ = self.tx.send(WatchCmd::Stop);
    }
}
