// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Troupe Contributors

//! OS-level permission inspection and user-initiated grant requests.

use serde::{Deserialize, Serialize};

/// Which OS permission the user explicitly asked Troupe to request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsPermissionKind {
    Accessibility,
    ScreenRecording,
}

/// Snapshot of OS-level desktop automation readiness on the current host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OsPermissionsStatus {
    pub platform: String,
    pub accessibility_granted: bool,
    pub screen_recording_granted: bool,
    pub display_available: bool,
    pub ready: bool,
    pub summary: String,
}

/// Inspect OS-level permissions without raising any system dialogs.
#[must_use]
pub fn check_os_permissions() -> OsPermissionsStatus {
    #[cfg(target_os = "macos")]
    {
        let status = platform_macos::permissions::status::current_status();
        let display_available = platform_macos::session::has_graphic_access();
        let ready = display_available && status.all_granted();
        let summary = if !display_available {
            "No graphical macOS WindowServer session is active.".to_string()
        } else if ready {
            "Accessibility and Screen Recording are granted.".to_string()
        } else if !status.accessibility && !status.screen_recording {
            "Grant Accessibility and Screen Recording to Troupe in System Settings.".to_string()
        } else if !status.accessibility {
            "Grant Accessibility to Troupe in System Settings.".to_string()
        } else {
            "Grant Screen Recording to Troupe in System Settings.".to_string()
        };
        return OsPermissionsStatus {
            platform: "macos".to_string(),
            accessibility_granted: status.accessibility,
            screen_recording_granted: status.screen_recording,
            display_available,
            ready,
            summary,
        };
    }

    #[cfg(target_os = "windows")]
    {
        let display_available = platform_windows::diagnostics::interactive_desktop_check().is_ok();
        let summary = if display_available {
            "Interactive Windows desktop session is ready.".to_string()
        } else {
            "No interactive Windows desktop session is available.".to_string()
        };
        return OsPermissionsStatus {
            platform: "windows".to_string(),
            accessibility_granted: display_available,
            screen_recording_granted: display_available,
            display_available,
            ready: display_available,
            summary,
        };
    }

    #[cfg(all(target_os = "linux", not(target_env = "musl")))]
    {
        let has_x11 = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
        let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        let display_available = has_x11 || has_wayland;
        let summary = if !display_available {
            "No X11 (DISPLAY) or Wayland (WAYLAND_DISPLAY) desktop session is active.".to_string()
        } else if has_x11 && has_wayland {
            "Linux desktop session is ready (X11 / Wayland).".to_string()
        } else if has_x11 {
            "Linux X11 desktop session is ready.".to_string()
        } else {
            "Linux Wayland desktop session is ready.".to_string()
        };
        return OsPermissionsStatus {
            platform: "linux".to_string(),
            accessibility_granted: display_available,
            screen_recording_granted: display_available,
            display_available,
            ready: display_available,
            summary,
        };
    }

    #[allow(unreachable_code)]
    OsPermissionsStatus {
        platform: std::env::consts::OS.to_string(),
        accessibility_granted: false,
        screen_recording_granted: false,
        display_available: false,
        ready: false,
        summary: "Computer Use is not supported on this platform build.".to_string(),
    }
}

/// Trigger a user-initiated OS permission prompt (macOS TCC) and return fresh status.
pub fn request_os_permission(kind: OsPermissionKind) -> OsPermissionsStatus {
    #[cfg(target_os = "macos")]
    {
        match kind {
            OsPermissionKind::Accessibility => {
                let _ = platform_macos::permissions::status::request_accessibility();
            }
            OsPermissionKind::ScreenRecording => {
                let _ = platform_macos::permissions::status::request_screen_recording();
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = kind;
    }
    check_os_permissions()
}
