// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Troupe Contributors

//! Troupe Comu local Computer Use engine.
//!
//! Wraps the MIT-licensed platform drivers (`platform-macos`,
//! `platform-windows`, `platform-linux`), `cua-driver-core`, and
//! `cursor-overlay` behind a curated `comu_*` tool surface with zero telemetry,
//! zero external perception models, and zero redundant `browser_*` CDP tools.

pub mod guides;
pub mod permissions;

use std::sync::Arc;
use std::time::Duration;

use cua_driver_core::{
    authorization::PermissionMode,
    protocol::{Content, ToolResult as CoreToolResult},
    recording::StopBy,
    session_authorization::{
        EffectiveAuthorizationContext, SessionAuthorizationRegistry, SessionModeCeiling,
    },
    tool::{ToolRegistry, TrustedInvocationEvidence},
};
use cursor_overlay::CursorConfig;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub use guides::read_guide;
pub use permissions::{
    check_os_permissions, request_os_permission, OsPermissionKind, OsPermissionsStatus,
};

/// Description prefix prepended to every advertised `comu_*` MCP tool.
pub const DESCRIPTION_PREFIX: &str =
    "Troupe Comu (local Computer Use on this machine — drive native desktop apps): ";

/// Curated `(public_comu_name, driver_tool_name)` pairs exposed to Troupe AI agents.
pub const COMU_TOOL_PAIRS: &[(&str, &str)] = &[
    ("comu_list_apps", "list_apps"),
    ("comu_list_windows", "list_windows"),
    ("comu_launch_app", "launch_app"),
    ("comu_kill_app", "kill_app"),
    ("comu_bring_to_front", "bring_to_front"),
    ("comu_set_window_frame", "set_window_frame"),
    ("comu_invoke_menu", "invoke_menu"),
    ("comu_check_permissions", "check_permissions"),
    ("comu_get_window_state", "get_window_state"),
    ("comu_get_desktop_state", "get_desktop_state"),
    ("comu_get_screen_size", "get_screen_size"),
    ("comu_get_cursor_position", "get_cursor_position"),
    ("comu_zoom", "zoom"),
    ("comu_verify_state", "verify_state"),
    ("comu_click", "click"),
    ("comu_double_click", "double_click"),
    ("comu_right_click", "right_click"),
    ("comu_drag", "drag"),
    ("comu_scroll", "scroll"),
    ("comu_move_cursor", "move_cursor"),
    ("comu_type_text", "type_text"),
    ("comu_press_key", "press_key"),
    ("comu_hotkey", "hotkey"),
    ("comu_set_value", "set_value"),
    ("comu_clipboard_read", "clipboard_read"),
    ("comu_clipboard_write", "clipboard_write"),
    ("comu_run_steps", "run_steps"),
];

/// Map a public `comu_*` tool name to the underlying driver tool name.
#[must_use]
pub fn resolve_driver_tool_name(name: &str) -> Option<&'static str> {
    COMU_TOOL_PAIRS
        .iter()
        .find_map(|(public_name, raw_name)| (*public_name == name).then_some(*raw_name))
}

/// Map an underlying driver tool name (or already-prefixed `comu_*` name) inside
/// `comu_run_steps` to an allowed underlying driver tool name.
#[must_use]
pub fn resolve_allowed_step_tool(step_tool: &str) -> Option<&'static str> {
    if step_tool == "comu_run_steps" || step_tool == "run_steps" {
        return None;
    }
    COMU_TOOL_PAIRS.iter().find_map(|(public_name, raw_name)| {
        (*public_name == step_tool || *raw_name == step_tool).then_some(*raw_name)
    })
}

/// Options used to construct [`ComuEngine`].
#[derive(Debug, Clone)]
pub struct ComuEngineOptions {
    pub cursor_enabled: bool,
    pub host_bundle_id: Option<String>,
    pub prepare_desktop_environment: bool,
}

impl Default for ComuEngineOptions {
    fn default() -> Self {
        Self {
            cursor_enabled: true,
            host_bundle_id: Some("com.termul-manager.app".to_string()),
            prepare_desktop_environment: true,
        }
    }
}

/// One content block returned from a [`ComuEngine::call_tool`] invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ComuContentBlock {
    Text { text: String },
    Image { data: String, mime_type: String },
}

/// Result of a [`ComuEngine::call_tool`] invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComuCallOutput {
    pub ok: bool,
    pub blocks: Vec<ComuContentBlock>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub structured: Option<Value>,
}

impl ComuCallOutput {
    #[must_use]
    pub fn error_text(code: &str, message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            ok: false,
            blocks: vec![ComuContentBlock::Text {
                text: message.clone(),
            }],
            structured: Some(json!({
                "status": "refused",
                "refusal": {
                    "code": code,
                    "message": message,
                }
            })),
        }
    }
}

/// Window metadata snapshot used by Troupe's self-PID guard and per-app consent gate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowOwnerInfo {
    pub window_id: i64,
    pub pid: i64,
    pub app_name: String,
    pub bundle_id: Option<String>,
    pub bounds: Option<[f64; 4]>,
}

impl WindowOwnerInfo {
    /// True when `(x, y)` lies inside this window's `[x, y, width, height]` bounds.
    #[must_use]
    pub fn contains_point(&self, x: f64, y: f64) -> bool {
        let Some([wx, wy, ww, wh]) = self.bounds else {
            return false;
        };
        ww > 0.0 && wh > 0.0 && x >= wx && x < wx + ww && y >= wy && y < wy + wh
    }
}

/// Build the curated MCP `Tool` JSON definitions without starting any desktop
/// overlay or requiring a display server. Safe on headless hosts and in tests.
#[must_use]
pub fn tool_definitions() -> Vec<Value> {
    let options = ComuEngineOptions {
        cursor_enabled: false,
        host_bundle_id: None,
        prepare_desktop_environment: false,
    };
    let registry = build_registry(&options);
    extract_curated_definitions(&registry)
}

fn extract_curated_definitions(registry: &ToolRegistry) -> Vec<Value> {
    let list = registry.tools_list();
    let Some(raw_tools) = list.get("tools").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(COMU_TOOL_PAIRS.len());
    for (public_name, raw_name) in COMU_TOOL_PAIRS {
        let Some(found) = raw_tools
            .iter()
            .find(|entry| entry.get("name").and_then(Value::as_str) == Some(*raw_name))
        else {
            continue;
        };
        let mut tool = found.clone();
        if let Some(obj) = tool.as_object_mut() {
            obj.insert("name".to_string(), Value::String((*public_name).to_string()));
            // Remove session parameter from public schema: Troupe binds each call
            // to the owning ACP chat session automatically.
            if let Some(props) = obj
                .get_mut("inputSchema")
                .and_then(|s| s.get_mut("properties"))
                .and_then(Value::as_object_mut)
            {
                props.remove("session");
            }
            if let Some(Value::String(desc)) = obj.get_mut("description") {
                *desc = rewrite_description_tool_names(desc);
                desc.insert_str(0, DESCRIPTION_PREFIX);
            }
        }
        out.push(tool);
    }
    out
}

fn rewrite_description_tool_names(description: &str) -> String {
    let mut text = description.replace("Cua Driver", "Troupe Comu");
    for (public_name, raw_name) in COMU_TOOL_PAIRS {
        let backtick_raw = format!("`{raw_name}`");
        let backtick_pub = format!("`{public_name}`");
        text = text.replace(&backtick_raw, &backtick_pub);
    }
    text
}

/// Live in-process Troupe Comu runtime.
pub struct ComuEngine {
    registry: Arc<ToolRegistry>,
    #[allow(dead_code)]
    authorization_registry: Arc<SessionAuthorizationRegistry>,
    context: Arc<EffectiveAuthorizationContext>,
}

impl ComuEngine {
    /// Construct a new in-process [`ComuEngine`].
    pub fn new(options: ComuEngineOptions) -> Result<Arc<Self>, String> {
        let ceiling = SessionModeCeiling::for_trusted_sessions(
            [PermissionMode::Standard],
            false,
            Duration::from_secs(300),
            Duration::from_secs(60),
        )
        .map_err(|e| format!("invalid Comu authorization ceiling: {e}"))?;
        let authorization_registry = Arc::new(SessionAuthorizationRegistry::with_ceiling(ceiling));
        let context = authorization_registry
            .compatibility_context(PermissionMode::Standard, None)
            .map_err(|e| format!("invalid Comu authorization context: {e}"))?;
        let registry = Arc::new(cua_driver_core::tool::with_runtime_scope(
            context.runtime_scope_key(),
            || build_registry(&options),
        ));
        registry.init_self_weak();
        Ok(Arc::new(Self {
            registry,
            authorization_registry,
            context,
        }))
    }

    /// Attach the macOS click-through virtual cursor overlay to Tauri's already
    /// running `NSApplication` main runloop. No-op (returns `false`) off macOS.
    pub fn attach_macos_overlay_on_main_thread() -> bool {
        #[cfg(target_os = "macos")]
        {
            platform_macos::cursor::overlay::attach_to_existing_appkit()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    /// Return the curated MCP `Tool` definitions for this live registry.
    #[must_use]
    pub fn definitions(&self) -> Vec<Value> {
        extract_curated_definitions(&self.registry)
    }

    /// Execute one curated `comu_*` tool bound to `session_id`.
    pub async fn call_tool(
        &self,
        session_id: &str,
        comu_tool_name: &str,
        mut args: Value,
    ) -> ComuCallOutput {
        let Some(raw_name) = resolve_driver_tool_name(comu_tool_name) else {
            return ComuCallOutput::error_text(
                "unknown_tool",
                format!("unknown Troupe Comu tool `{comu_tool_name}`"),
            );
        };

        cua_driver_core::tool_args::sanitize_reserved_args(&mut args);
        if args.is_null() {
            args = Value::Object(serde_json::Map::new());
        }
        let Some(obj) = args.as_object_mut() else {
            return ComuCallOutput::error_text(
                "invalid_arguments",
                "Comu tool arguments must be a JSON object",
            );
        };

        if raw_name == "run_steps" {
            if let Err(err) = normalize_and_validate_run_steps(obj) {
                return ComuCallOutput::error_text("disallowed_step_tool", err);
            }
        }

        obj.insert("session".to_string(), Value::String(session_id.to_string()));
        let result = self
            .registry
            .invoke_with_context_and_evidence(
                raw_name,
                args,
                self.context.clone(),
                TrustedInvocationEvidence::default(),
            )
            .await;
        convert_result(result)
    }

    /// Snapshot currently visible/known desktop windows for self-PID protection
    /// and per-app consent resolution.
    pub async fn list_windows_snapshot(&self, session_id: &str) -> Vec<WindowOwnerInfo> {
        let args = json!({
            "on_screen_only": false,
            "session": session_id,
        });
        let result = self
            .registry
            .invoke_with_context_and_evidence(
                "list_windows",
                args,
                self.context.clone(),
                TrustedInvocationEvidence::default(),
            )
            .await;
        parse_windows_from_result(&result)
    }

    /// Configure the virtual agent cursor visibility and badge label for `session_id`.
    pub async fn configure_session_cursor(
        &self,
        session_id: &str,
        enabled: bool,
        badge_label: Option<&str>,
    ) {
        let _ = self
            .registry
            .invoke_with_context_and_evidence(
                "set_agent_cursor_enabled",
                json!({
                    "enabled": enabled,
                    "session": session_id,
                }),
                self.context.clone(),
                TrustedInvocationEvidence::default(),
            )
            .await;

        if enabled {
            if let Some(label) = badge_label.map(str::trim).filter(|s| !s.is_empty()) {
                let _ = self
                    .registry
                    .invoke_with_context_and_evidence(
                        "set_agent_cursor_badge",
                        json!({
                            "badge": {
                                "mode": "verbose",
                                "label": label,
                            },
                            "session": session_id,
                        }),
                        self.context.clone(),
                        TrustedInvocationEvidence::default(),
                    )
                    .await;
            }
        }
    }

    /// Tear down driver state, snapshots, recordings, and virtual cursor for `session_id`.
    pub async fn end_session(&self, session_id: &str) {
        let runtime_key = self.context.runtime_session_key(session_id);
        let _ = self
            .registry
            .invoke_with_context_and_evidence(
                "end_session",
                json!({ "session": session_id }),
                self.context.clone(),
                TrustedInvocationEvidence::default(),
            )
            .await;
        let recording = self.registry.recording.clone();
        let _ = tokio::task::spawn_blocking(move || recording.stop(StopBy::Owner(&runtime_key))).await;
    }
}

const STEP_META_KEYS: &[&str] = &["tool", "args", "arguments", "wait_for", "expect", "timeout_ms"];

const STEP_TOOL_SHORTHANDS: &[&str] = &[
    "press",
    "key",
    "keypress",
    "type",
    "set",
    "hover",
    "mouse_move",
    "return",
    "enter",
    "tab",
    "escape",
    "esc",
    "space",
    "backspace",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
    "screenshot",
];

fn normalize_step_tool_name(name: &str) -> Option<&'static str> {
    if let Some(raw) = resolve_allowed_step_tool(name) {
        return Some(raw);
    }
    STEP_TOOL_SHORTHANDS
        .iter()
        .find_map(|alias| (*alias == name).then_some(*alias))
}

fn sanitize_step_payload(val: &mut Value) {
    cua_driver_core::tool_args::sanitize_reserved_args(val);
    if let Some(obj) = val.as_object_mut() {
        obj.remove("session");
    }
}

fn normalize_and_validate_run_steps(
    obj: &mut serde_json::Map<String, Value>,
) -> Result<(), String> {
    let Some(steps) = obj.get_mut("steps").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    for (idx, step) in steps.iter_mut().enumerate() {
        let Some(step_obj) = step.as_object_mut() else {
            return Err(format!("step {idx} must be an object"));
        };
        step_obj.remove("session");
        if step_obj.get("args").is_none() {
            if let Some(arguments) = step_obj.remove("arguments") {
                step_obj.insert("args".to_string(), arguments);
            }
        }

        if let Some(tool_val) = step_obj.get("tool").cloned() {
            let Some(tool_name) = tool_val.as_str() else {
                return Err(format!("step {idx} `tool` must be a string"));
            };
            let Some(raw_step_tool) = normalize_step_tool_name(tool_name) else {
                return Err(format!(
                    "step {idx} references disallowed or unknown tool `{tool_name}`"
                ));
            };
            step_obj.insert("tool".to_string(), Value::String(raw_step_tool.to_string()));
            if let Some(step_args) = step_obj.get_mut("args") {
                sanitize_step_payload(step_args);
            }
        } else {
            let action_keys: Vec<String> = step_obj
                .keys()
                .filter(|k| !STEP_META_KEYS.contains(&k.as_str()))
                .cloned()
                .collect();
            if action_keys.len() == 1 {
                let key = &action_keys[0];
                let Some(raw_step_tool) = normalize_step_tool_name(key) else {
                    return Err(format!(
                        "step {idx} references disallowed or unknown tool `{key}`"
                    ));
                };
                if let Some(mut payload) = step_obj.remove(key) {
                    sanitize_step_payload(&mut payload);
                    step_obj.insert(raw_step_tool.to_string(), payload);
                }
            } else if action_keys.len() > 1 {
                for key in &action_keys {
                    if key == "run_steps" || key == "comu_run_steps" {
                        return Err(format!(
                            "step {idx} references disallowed or unknown tool `{key}`"
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

fn clean_driver_text(text: String) -> String {
    text.replace(
        "(tools/list, or `cua-driver describe <tool>`)",
        "(tools/list)",
    )
    .replace("`cua-driver describe <tool>`", "`tools/list`")
}

fn convert_result(result: CoreToolResult) -> ComuCallOutput {
    let ok = result.is_error != Some(true);
    let blocks = result
        .content
        .into_iter()
        .map(|item| match item {
            Content::Text { text, .. } => ComuContentBlock::Text {
                text: clean_driver_text(text),
            },
            Content::Image {
                data, mime_type, ..
            } => ComuContentBlock::Image { data, mime_type },
        })
        .collect();
    ComuCallOutput {
        ok,
        blocks,
        structured: result.structured_content,
    }
}

fn parse_windows_from_result(result: &CoreToolResult) -> Vec<WindowOwnerInfo> {
    let mut candidates: Vec<Value> = Vec::new();
    if let Some(structured) = &result.structured_content {
        collect_window_entries(structured, &mut candidates);
    }
    if candidates.is_empty() {
        for block in &result.content {
            if let Content::Text { text, .. } = block {
                if let Ok(parsed) = serde_json::from_str::<Value>(text) {
                    collect_window_entries(&parsed, &mut candidates);
                }
            }
        }
    }
    candidates
        .into_iter()
        .filter_map(|entry| {
            let pid = entry.get("pid").and_then(Value::as_i64)?;
            let window_id = entry
                .get("window_id")
                .or_else(|| entry.get("id"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let app_name = entry
                .get("app_name")
                .or_else(|| entry.get("app"))
                .or_else(|| entry.get("owner_name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let bundle_id = entry
                .get("bundle_id")
                .or_else(|| entry.get("app_id"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let bounds = parse_bounds(&entry);
            Some(WindowOwnerInfo {
                window_id,
                pid,
                app_name,
                bundle_id,
                bounds,
            })
        })
        .collect()
}

fn collect_window_entries(value: &Value, out: &mut Vec<Value>) {
    if let Some(arr) = value.as_array() {
        out.extend(arr.iter().cloned());
        return;
    }
    if let Some(arr) = value.get("windows").and_then(Value::as_array) {
        out.extend(arr.iter().cloned());
    }
}

fn parse_bounds(entry: &Value) -> Option<[f64; 4]> {
    if let Some(bounds) = entry.get("bounds").or_else(|| entry.get("frame")) {
        let x = bounds.get("x")?.as_f64()?;
        let y = bounds.get("y")?.as_f64()?;
        let w = bounds
            .get("width")
            .or_else(|| bounds.get("w"))?
            .as_f64()?;
        let h = bounds
            .get("height")
            .or_else(|| bounds.get("h"))?
            .as_f64()?;
        return Some([x, y, w, h]);
    }
    let x = entry.get("x")?.as_f64()?;
    let y = entry.get("y")?.as_f64()?;
    let w = entry.get("width")?.as_f64()?;
    let h = entry.get("height")?.as_f64()?;
    Some([x, y, w, h])
}

fn build_registry(options: &ComuEngineOptions) -> ToolRegistry {
    let cursor = CursorConfig {
        enabled: options.cursor_enabled,
        ..CursorConfig::default()
    };

    #[cfg(target_os = "macos")]
    let mut registry = platform_macos::register_tools_with_cursor_and_provider(
        None,
        cursor,
        false,
        true,
        options.host_bundle_id.clone(),
    );

    #[cfg(target_os = "windows")]
    let mut registry = platform_windows::register_tools_with_cursor_and_provider(None, cursor, false);

    #[cfg(all(target_os = "linux", not(target_env = "musl")))]
    let mut registry = {
        if options.prepare_desktop_environment {
            platform_linux::xauth::ensure_xauthority_discovered();
            platform_linux::session_bus::ensure_session_bus_discovered();
            if std::env::var_os("NO_AT_BRIDGE").as_deref() != Some(std::ffi::OsStr::new("1")) {
                platform_linux::a11y::ensure_chromium_accessibility_enabled();
                if let Err(error) = platform_linux::atspi::ensure_listener_active() {
                    tracing::warn!("could not activate the persistent AT-SPI listener: {error}");
                }
            }
        }
        platform_linux::register_tools_with_cursor_and_provider(None, cursor, false)
    };

    #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        all(target_os = "linux", not(target_env = "musl"))
    )))]
    let mut registry = {
        let _ = (options, cursor);
        ToolRegistry::new()
    };

    let recording = Arc::downgrade(&registry.recording);
    let recording_session_end =
        cua_driver_core::session::register_scoped_fallible_session_end_hook(
            "recording",
            move |session| {
                let Some(recording) = recording.upgrade() else {
                    return Ok(());
                };
                recording
                    .stop(StopBy::Owner(session))
                    .map_err(|error| error.to_string())
            },
        );
    registry.retain_session_end_hook(recording_session_end);
    registry
}

#[cfg(test)]
mod tests;
