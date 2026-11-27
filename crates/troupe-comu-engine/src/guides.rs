// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Troupe Contributors

//! Embedded Troupe Comu guides for AI agents.

pub const OVERVIEW_GUIDE: &str = r#"# Troupe Comu — Local Computer Use Guide

Operate native desktop applications on this machine in the background without stealing the user's focus or hijacking their physical cursor.

## Core Loop

1. **Discover the target**: call `comu_list_apps` or `comu_list_windows` to obtain the exact `pid` and `window_id` (launch first with `comu_launch_app` if not running).
2. **Observe narrowly**: call `comu_get_window_state({ pid, window_id, query: "Save" })` to receive a compact `[N]` accessibility tree with snapshot-bound `element_token`s (`"<snapshot_id>:N"`) and a window screenshot. Bound large trees with `max_elements` / `max_depth`.
3. **Act by `element_token` first**: pass `element_token` + `target: { kind: "window", pid, window_id }` to `comu_click`, `comu_type_text`, `comu_set_value`, or `comu_invoke_menu`. Use pixel `x, y` only for custom canvases missing from the accessibility tree (use `comu_zoom` first for dense UI).
4. **Batch multi-step sequences**: use `comu_run_steps({ pid, window_id, steps: [{ tool: "comu_click", args: ... }, ...], observe: {} })` to execute known actions in one turn and receive only what changed (`since: "latest"`).
5. **Verify postconditions**: confirm outcomes with `comu_verify_state({ pid, window_id, expect: [...] })` or a targeted `comu_get_window_state({ pid, window_id, since: "latest" })`.

## Rules & Boundaries

- **Background-first**: keep `delivery_mode: "background"` (default) whenever possible. Foreground delivery (`delivery_mode: "foreground"`, `comu_bring_to_front`) and whole-desktop capture/input (`comu_get_desktop_state`, `target: { kind: "desktop" }`) take visible desktop control and require user approval when policy asks first.
- **Never target Troupe itself**: Troupe blocks reading, clicking, typing into, or terminating its own windows and OS security/permission dialogs (`self_target_forbidden`, `security_prompt_protected`).
- **Web pages belong to Troupe's `browser` tool**: for web browsing, use the `browser` tool on the `troupe` MCP server rather than driving a desktop browser window unless the user explicitly asks to test an external desktop browser GUI.
- **Read platform & workflow topics on demand**: call `comu_guide({ topic: "workflow" | "macos" | "windows" | "linux" })`.
"#;

pub const WORKFLOW_GUIDE: &str = r#"# Troupe Comu — Workflow & Action Reference

## Choosing the Action Route

1. **Semantic element action (preferred)**:
   - Read `comu_get_window_state({ pid, window_id, query })`.
   - Each interactive node prints `[N] <Role> "<Label>"` and corresponds to `element_token: "<snapshot_id>:N"` (for example `"s0000002a:11"`, never bare `"11"`).
   - Call `comu_click`, `comu_set_value`, or `comu_type_text` with that exact `element_token` and `target: { kind: "window", pid, window_id }`.
   - Every fresh `comu_get_window_state` on the same window invalidates previous snapshot tokens for this session (unless `include_accessibility_tree: false` is passed for a screenshot-only check).

2. **Native menu bar**:
   - Call `comu_invoke_menu({ pid, window_id, path: ["File", "Save..."] })` instead of opening menus via pixel clicks.

3. **Batching with `comu_run_steps`**:
   - Pass up to 64 steps:
     ```json
     {
       "pid": 1234,
       "window_id": 56,
       "steps": [
         { "tool": "comu_set_value", "args": { "element_token": "s00000001:4", "value": "hello" } },
         { "tool": "comu_click", "args": { "element_token": "s00000001:9" } }
       ],
       "observe": {}
     }
     ```
   - Execution halts on the first failed step and returns an incremental accessibility diff when `observe` is provided.

4. **Background vs. Foreground Recovery**:
   - If a toolkit rejects synthetic background pixel events (`background_unavailable`), switch to semantic `element_token` actions or `comu_invoke_menu` first. Request `delivery_mode: "foreground"` only when background routes cannot operate the control.
"#;

pub const MACOS_GUIDE: &str = r#"# Troupe Comu — macOS Notes

- **Permissions**: macOS requires **Accessibility** and **Screen Recording** grants for `Troupe.app`. If `comu_check_permissions` or a tool reports missing grants, ask the user to open **Settings -> Agents -> Computer Use** in Troupe to grant them.
- **Coordinate System**: Window pixel clicks map from captured screenshot coordinates automatically; desktop coordinates use Quartz points with top-left origin on the primary display.
- **Background Operation**: AppKit, SwiftUI, Catalyst, and Electron apps accept background AX actions and SkyLight-routed events without raising the window or stealing focus from Troupe.
"#;

pub const WINDOWS_GUIDE: &str = r#"# Troupe Comu — Windows Notes

- **UI Automation & Capture**: Windows windows are observed via UI Automation (`InvokePattern`, `ValuePattern`, `TogglePattern`, `SelectionItemPattern`) and captured via `PrintWindow` / `Windows.Graphics.Capture` even when occluded.
- **Elevation (UIPI)**: Standard-integrity Troupe cannot inject input into Administrator-elevated windows (`background_uipi_blocked`). Ask the user before interacting with elevated tools.
- **App Launch**: `comu_launch_app` supports Win32 executables (`path` / `name`) as well as UWP/MSIX `aumid` identifiers.
"#;

pub const LINUX_GUIDE: &str = r#"# Troupe Comu — Linux Notes

- **AT-SPI Accessibility**: Semantic element inspection and actions run over the session AT-SPI D-Bus (`comu_get_window_state`, `element_token`).
- **X11 vs. Wayland**:
  - On **X11 / XWayland**, per-window `XComposite` + `MIT-SHM` capture and background actions work without stealing focus.
  - On **Wayland** (GNOME, KDE, Sway, niri), semantic AT-SPI actions work in the background while pointer/keyboard injection through `xdg-desktop-portal` / `libei` may be focus-bound (`background_unavailable` is returned rather than leaking input to the wrong window).
"#;

/// Read a Troupe Comu guide topic (`None` or `"overview"`, `"workflow"`, `"macos"`, `"windows"`, `"linux"`).
pub fn read_guide(topic: Option<&str>) -> Result<&'static str, String> {
    match topic.map(str::trim).filter(|s| !s.is_empty()) {
        None | Some("overview") => Ok(OVERVIEW_GUIDE),
        Some("workflow") => Ok(WORKFLOW_GUIDE),
        Some("macos") => Ok(MACOS_GUIDE),
        Some("windows") => Ok(WINDOWS_GUIDE),
        Some("linux") => Ok(LINUX_GUIDE),
        Some(other) => Err(format!(
            "unknown comu guide topic `{other}`; expected one of: overview, workflow, macos, windows, linux"
        )),
    }
}
