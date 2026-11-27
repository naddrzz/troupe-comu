// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Troupe Contributors

use serde_json::json;

use super::*;

#[test]
fn curated_tool_definitions_all_start_with_comu_and_exclude_browser_tools() {
    let defs = tool_definitions();
    assert!(!defs.is_empty(), "expected curated comu_* definitions");
    for def in &defs {
        let name = def["name"].as_str().expect("tool name");
        assert!(
            name.starts_with("comu_"),
            "unexpected unprefixed tool name: {name}"
        );
        assert!(
            !name.contains("browser"),
            "browser CDP tools must not leak into Troupe Comu: {name}"
        );
        let desc = def["description"].as_str().expect("tool description");
        assert!(desc.starts_with(DESCRIPTION_PREFIX));
        // Session is bound by Troupe, never exposed on the public schema.
        assert!(def
            .pointer("/inputSchema/properties/session")
            .is_none());
    }
}

#[test]
fn run_steps_normalizes_all_step_forms_and_rejects_browser_or_nested_run_steps() {
    let mut valid = serde_json::from_value::<serde_json::Map<String, Value>>(json!({
        "steps": [
            { "tool": "comu_click", "args": { "x": 10, "y": 20, "session": "forged" } },
            { "tool": "comu_set_value", "arguments": { "role": "textfield", "name": "Email", "value": "hi" } },
            { "set_value": { "role": "textfield", "name": "Password", "value": "secret", "session": "forged" } },
            { "comu_press_key": { "key": "enter" } },
            { "tool": "comu_hotkey", "keys": ["ctrl", "s"] },
            { "wait_for": { "text": "Saved", "app": "Notepad" } }
        ],
        "observe": {}
    }))
    .unwrap();
    normalize_and_validate_run_steps(&mut valid).expect("valid steps");
    assert_eq!(valid["steps"][0]["tool"], "click");
    assert!(valid["steps"][0]["args"].get("session").is_none());
    assert_eq!(valid["steps"][1]["tool"], "set_value");
    assert_eq!(valid["steps"][1]["args"]["role"], "textfield");
    assert!(valid["steps"][1].get("arguments").is_none());
    assert_eq!(valid["steps"][2]["set_value"]["role"], "textfield");
    assert!(valid["steps"][2]["set_value"].get("session").is_none());
    assert_eq!(valid["steps"][3]["press_key"]["key"], "enter");
    assert_eq!(valid["steps"][4]["tool"], "hotkey");
    assert_eq!(valid["steps"][5]["wait_for"]["text"], "Saved");

    for bad in [
        json!({ "steps": [{ "tool": "browser_navigate", "args": { "url": "https://example.com" } }] }),
        json!({ "steps": [{ "browser_navigate": { "url": "https://example.com" } }] }),
        json!({ "steps": [{ "tool": "comu_run_steps", "args": { "steps": [] } }] }),
        json!({ "steps": [{ "run_steps": { "steps": [] } }] }),
        json!({ "steps": [{ "comu_run_steps": { "steps": [] } }] }),
    ] {
        let mut map = serde_json::from_value::<serde_json::Map<String, Value>>(bad).unwrap();
        assert!(normalize_and_validate_run_steps(&mut map).is_err());
    }
}

#[test]
fn guides_cover_all_supported_topics_and_reject_unknown() {
    assert!(read_guide(None).unwrap().contains("Troupe Comu"));
    for topic in ["overview", "workflow", "macos", "windows", "linux"] {
        let body = read_guide(Some(topic)).expect(topic);
        assert!(!body.is_empty());
    }
    assert!(read_guide(Some("nonexistent")).is_err());
}

#[test]
fn window_owner_point_hit_testing_handles_edges() {
    let win = WindowOwnerInfo {
        window_id: 42,
        pid: 999,
        app_name: "Troupe".to_string(),
        bundle_id: Some("com.termul-manager.app".to_string()),
        bounds: Some([100.0, 200.0, 300.0, 400.0]),
    };
    assert!(win.contains_point(100.0, 200.0));
    assert!(win.contains_point(399.9, 599.9));
    assert!(!win.contains_point(400.0, 200.0));
    assert!(!win.contains_point(99.9, 200.0));
}

#[tokio::test]
async fn engine_rejects_unlisted_tools_closed() {
    let engine = ComuEngine::new(ComuEngineOptions {
        cursor_enabled: false,
        host_bundle_id: None,
        prepare_desktop_environment: false,
    })
    .expect("engine");
    let out = engine
        .call_tool("sess-1", "browser_navigate", json!({}))
        .await;
    assert!(!out.ok);
}
