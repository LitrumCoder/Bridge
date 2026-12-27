//! Android device controller adapter for `bridge-feature-control`.
//!
//! Stores the latest local telemetry pushed from Kotlin (`BatteryManager`, `AudioManager`,
//! `KeyguardManager`) and forwards validated incoming [`bridge_protocol::fleet::ControlCommand`]s
//! to Kotlin as [`AndroidControlEvent`]s so `BridgeService` can execute them natively.

use std::sync::{Arc, Mutex};

use bridge_platform::{ControlError, DeviceController, LocalTelemetry, validate_open_url};
use bridge_protocol::fleet::{ControlCapabilities, MediaAction};

use crate::{AndroidControlEvent, FfiMediaAction, FfiNodeEvent};

type EventEmitter = Arc<dyn Fn(FfiNodeEvent) + Send + Sync>;

pub(crate) struct AndroidDeviceController {
    telemetry: Mutex<LocalTelemetry>,
    emit: EventEmitter,
}

impl AndroidDeviceController {
    pub(crate) fn new(emit: EventEmitter) -> Self {
        let caps = Self::android_capabilities();
        Self {
            telemetry: Mutex::new(LocalTelemetry {
                capabilities: caps,
                ..LocalTelemetry::default()
            }),
            emit,
        }
    }

    const fn android_capabilities() -> ControlCapabilities {
        ControlCapabilities {
            volume: true,
            media: true,
            lock_screen: true,
            sleep: false,
            display_off: false,
            open_url: true,
            ping: true,
            battery: true,
            wake_on_lan: false,
        }
    }

    pub(crate) fn update_telemetry(
        &self,
        battery_percent: Option<u8>,
        battery_charging: bool,
        volume: Option<u8>,
        muted: bool,
        screen_locked: Option<bool>,
        active_network: Option<String>,
    ) {
        let mut guard = self.telemetry.lock().unwrap_or_else(|p| p.into_inner());
        guard.battery_percent = battery_percent.map(|p| p.min(100));
        guard.battery_charging = battery_charging;
        guard.volume = volume.map(|v| v.min(100));
        guard.muted = muted;
        guard.screen_locked = screen_locked;
        guard.active_network = active_network
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        guard.capabilities = Self::android_capabilities();
    }
}

impl DeviceController for AndroidDeviceController {
    fn capabilities(&self) -> ControlCapabilities {
        Self::android_capabilities()
    }

    fn collect_telemetry(&self) -> LocalTelemetry {
        self.telemetry
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn set_volume(&self, percent: u8) -> Result<(), ControlError> {
        if percent > 100 {
            return Err(ControlError::InvalidArgument(
                "volume must be in 0..=100".into(),
            ));
        }
        {
            let mut guard = self.telemetry.lock().unwrap_or_else(|p| p.into_inner());
            guard.volume = Some(percent);
            if percent > 0 {
                guard.muted = false;
            }
        }
        (self.emit)(FfiNodeEvent::ControlCommand {
            command: AndroidControlEvent::SetVolume { percent },
        });
        Ok(())
    }

    fn set_mute(&self, muted: bool) -> Result<(), ControlError> {
        self.telemetry
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .muted = muted;
        (self.emit)(FfiNodeEvent::ControlCommand {
            command: AndroidControlEvent::SetMute { muted },
        });
        Ok(())
    }

    fn media_action(&self, action: MediaAction) -> Result<(), ControlError> {
        (self.emit)(FfiNodeEvent::ControlCommand {
            command: AndroidControlEvent::Media {
                action: map_media_to_ffi(action),
            },
        });
        Ok(())
    }

    fn lock_screen(&self) -> Result<(), ControlError> {
        (self.emit)(FfiNodeEvent::ControlCommand {
            command: AndroidControlEvent::LockScreen,
        });
        Ok(())
    }

    fn sleep(&self) -> Result<(), ControlError> {
        Err(ControlError::Unsupported(
            "sleep is not supported on Android".into(),
        ))
    }

    fn display_off(&self) -> Result<(), ControlError> {
        Err(ControlError::Unsupported(
            "display power off is not supported on Android".into(),
        ))
    }

    fn open_url(&self, url: &str) -> Result<(), ControlError> {
        validate_open_url(url)?;
        (self.emit)(FfiNodeEvent::ControlCommand {
            command: AndroidControlEvent::OpenUrl {
                url: url.to_owned(),
            },
        });
        Ok(())
    }

    fn ping(&self) -> Result<(), ControlError> {
        (self.emit)(FfiNodeEvent::ControlCommand {
            command: AndroidControlEvent::Ping,
        });
        Ok(())
    }
}

pub(crate) fn map_media_to_ffi(action: MediaAction) -> FfiMediaAction {
    match action {
        MediaAction::PlayPause => FfiMediaAction::PlayPause,
        MediaAction::Next => FfiMediaAction::Next,
        MediaAction::Prev => FfiMediaAction::Prev,
        MediaAction::Stop => FfiMediaAction::Stop,
    }
}

pub(crate) fn map_media_from_ffi(action: FfiMediaAction) -> MediaAction {
    match action {
        FfiMediaAction::PlayPause => MediaAction::PlayPause,
        FfiMediaAction::Next => MediaAction::Next,
        FfiMediaAction::Prev => MediaAction::Prev,
        FfiMediaAction::Stop => MediaAction::Stop,
    }
}
