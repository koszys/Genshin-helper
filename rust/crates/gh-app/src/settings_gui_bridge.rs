//! Pure-Rust IPC command bridge for the integrated Desktop Settings & Updates GUI.
//!
//! All requests from the WebView2 UI (`{ id, cmd, payload }`) are routed through
//! [`handle_bridge_request`], keeping configuration validation, hotkey conflict checks,
//! audio previews, GitHub Releases updates, and Dev-mode git `main` branch sync testable
//! without creating a Win32/WebView2 window.

use crate::callbacks::AppConflictAdvisor;
use crate::config_watcher::apply_reloaded_config;
use crate::state::AppState;
use gh_core::config::{AppConfig, VALID_LANGUAGES};
use gh_core::gamepad::GamepadConfig;
use gh_core::i18n::get_language;
use gh_core::paths::RuntimeMode;
use gh_core::traits::ConflictAdvisor;
use gh_core::{CoreError, CoreResult};
use gh_net::sync_server::HOTKEY_ACTIONS;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;

const ALLOWED_GIT_REMOTES: [&str; 2] = ["upstream", "origin"];
const MAX_BUILD_LOG_CHARS: usize = 8192;

/// Dispatches a JSON request from the Settings GUI and returns a JSON response envelope.
pub fn handle_bridge_request(state: &Arc<AppState>, raw_json: &str) -> Value {
    let parsed: Value = match serde_json::from_str(raw_json) {
        Ok(v) => v,
        Err(err) => {
            return err_envelope(Value::Null, format!("Invalid JSON request: {err}"));
        }
    };

    let req_id = parsed.get("id").cloned().unwrap_or(Value::Null);
    let cmd = parsed
        .get("cmd")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let payload = parsed.get("payload").cloned().unwrap_or_else(|| json!({}));

    let result = match cmd {
        "get_snapshot" => Ok(build_snapshot(state)),
        "save_config" => apply_config_patch(state, &payload),
        "reset_section" => {
            let section = payload
                .get("section")
                .and_then(Value::as_str)
                .unwrap_or("");
            reset_config_section(state, section)
        }
        "activate_gamepad_safe_preset" => {
            let old_cfg = state.config.read().unwrap_or_else(|e| e.into_inner()).clone();
            let mut next = old_cfg.clone();
            next.gamepad.activate_safe_defaults();
            commit_and_apply_config(state, &old_cfg, next)
        }
        "check_hotkey_conflicts" => check_hotkey_conflicts_preview(state, &payload),
        "hotkey_recording" => {
            let active = payload
                .get("active")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            crate::settings_gui::set_hotkey_recording(active);
            Ok(json!({ "ok": true, "active": active }))
        }
        "gamepad_record" => {
            let mode = payload
                .get("mode")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_else(|| "poll".to_owned());
            state.handle_gamepad_record(&mode, &payload)
        }
        "check_gamepad_conflicts" => state.check_gamepad_conflicts(&payload),
        "quick_action" => handle_quick_action(state, &payload),
        "test_audio" => test_audio_preview(state, &payload),
        "app_update" => state.handle_app_update_command(&payload),
        "repo_sync" => handle_repo_sync(state, &payload),
        "open_folder" => {
            let target = payload
                .get("target")
                .and_then(Value::as_str)
                .unwrap_or("");
            open_allowlisted_folder(state, target)
        }
        "toggle_engine" => {
            let next = payload
                .get("active")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| !state.engine_active.load(Ordering::Acquire));
            state.set_engine_active(next);
            state.server.broadcast(
                json!({
                    "type": "ENGINE_STATE_UPDATED",
                    "engine_active": next,
                }),
                false,
                false,
            );
            Ok(json!({
                "engine_active": next,
                "snapshot": build_snapshot(state),
            }))
        }
        other => Err(CoreError::InvalidArgument(format!(
            "Unknown bridge command: {other}"
        ))),
    };

    match result {
        Ok(data) => json!({
            "id": req_id,
            "ok": true,
            "data": data,
        }),
        Err(err) => err_envelope(req_id, err.to_string()),
    }
}

fn err_envelope(id: Value, error: String) -> Value {
    json!({
        "id": id,
        "ok": false,
        "error": error,
    })
}

/// Builds a complete read-only snapshot of configuration, runtime status, conflicts, and updates.
pub fn build_snapshot(state: &Arc<AppState>) -> Value {
    let cfg = state.config.read().unwrap_or_else(|e| e.into_inner()).clone();
    let gs = state
        .game_state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let engine_active = state.engine_active.load(Ordering::Acquire);
    let uipi_mismatch = gs.uipi_status.as_ref().is_some_and(|u| u.mismatch);
    let uipi_status = gs
        .uipi_status
        .as_ref()
        .and_then(|u| serde_json::to_value(u).ok())
        .unwrap_or(Value::Null);

    let mut hotkey_displays = Map::new();
    for act in HOTKEY_ACTIONS {
        hotkey_displays.insert(
            (*act).to_owned(),
            Value::String(state.hotkey_mgr.get_display_name(act)),
        );
    }

    let conflict_advisor = AppConflictAdvisor::new(Arc::clone(state));
    let hotkey_conflicts = conflict_advisor
        .check_conflicts(&json!({}))
        .unwrap_or_else(|_| json!({ "actions": {} }));
    let gamepad_conflicts = state
        .check_gamepad_conflicts(&json!({}))
        .unwrap_or_else(|_| json!({ "actions": {} }));
    let (hud_mark, hud_guide, hud_layout, hud_guide_next) = state.resolve_nav_hud_labels();
    let active_target_name = state
        .nav_controller
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .current_target()
        .map(|p| p.name.clone());
    let dist_exe_ready = detect_git_repo_root(state).is_some_and(|r| {
        r.join("dist")
            .join("GenshinHelper")
            .join("GenshinHelper.exe")
            .is_file()
    });
    let installed_exe_present =
        Path::new(r"C:\Program Files\Genshin Helper\GenshinHelper.exe").is_file();

    let config_val = serde_json::to_value(&cfg).unwrap_or_else(|_| json!({}));
    let runtime_mode = match state.paths.mode {
        RuntimeMode::Dev => "dev",
        RuntimeMode::Installed => "installed",
    };

    let mut out = json!({
        "app_version": crate::BUILD_APP_VERSION,
        "git_commit": crate::BUILD_GIT_COMMIT,
        "runtime_mode": runtime_mode,
        "dev_root_present": state.paths.dev_root().is_some(),
        "config_path": state.config_path.to_string_lossy(),
        "diagnostics_dir": state.paths.diagnostics_dir.to_string_lossy(),
        "routes_dir": state.paths.routes_dir().to_string_lossy(),
        "engine_active": engine_active,
        "resolved_language": get_language(),
        "supported_languages": VALID_LANGUAGES,
        "uipi_mismatch": uipi_mismatch,
        "uipi_status": uipi_status,
        "lan_companion_running": state.lan_companion.is_running(),
        "map_status": {
            "active_provider": state.server.active_provider(),
            "has_active_client": state.server.has_active_client(10.0),
            "tab_visible": state.server.any_map_tab_visible(),
            "active_target_name": active_target_name,
        },
        "active_input_source": state.resolved_input_mode_label(),
        "resolved_hud_labels": {
            "nav_mark": hud_mark,
            "nav_guide": hud_guide,
            "nav_layout": hud_layout,
            "nav_guide_next": hud_guide_next,
        },
        "dist_exe_ready": dist_exe_ready,
        "installed_exe_present": installed_exe_present,
        "hotkey_actions": HOTKEY_ACTIONS,
        "hotkey_displays": hotkey_displays,
        "hotkey_conflicts": hotkey_conflicts,
        "gamepad_conflicts": gamepad_conflicts,
        "gamepad_status": state.gamepad_status_json(),
        "app_update": state.updater.snapshot_json(&cfg.app_update_mode),
        "repo_sync": read_repo_status(state),
    });

    if let Value::Object(ref mut m) = out {
        m.insert("config".to_owned(), config_val);
    }
    out
}

fn deep_merge_json_maps(base: &mut Map<String, Value>, patch: &Map<String, Value>) {
    for (k, v) in patch {
        match (base.get_mut(k), v) {
            (Some(Value::Object(base_sub)), Value::Object(patch_sub)) => {
                deep_merge_json_maps(base_sub, patch_sub);
            }
            _ => {
                base.insert(k.clone(), v.clone());
            }
        }
    }
}

/// Validates, persists, and hot-reloads a partial or full `AppConfig` JSON patch.
pub fn apply_config_patch(state: &Arc<AppState>, patch: &Value) -> CoreResult<Value> {
    let Some(patch_obj) = patch.as_object() else {
        return Err(CoreError::InvalidArgument(
            "Config patch payload must be a JSON object".to_owned(),
        ));
    };

    let old_cfg = state.config.read().unwrap_or_else(|e| e.into_inner()).clone();
    let mut merged_map = match serde_json::to_value(&old_cfg) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    };
    deep_merge_json_maps(&mut merged_map, patch_obj);

    let new_cfg = AppConfig::from_json_map(&merged_map);
    commit_and_apply_config(state, &old_cfg, new_cfg)
}

/// Resets either a single settings section or the entire `AppConfig` to defaults.
pub fn reset_config_section(state: &Arc<AppState>, section: &str) -> CoreResult<Value> {
    let old_cfg = state.config.read().unwrap_or_else(|e| e.into_inner()).clone();
    let def = AppConfig::default();
    let mut next = old_cfg.clone();

    match section.trim().to_ascii_lowercase().as_str() {
        "all" => {
            next = def;
        }
        "general" => {
            next.language = def.language;
            next.auto_sync_m = def.auto_sync_m;
            next.minimap_tracking = def.minimap_tracking;
            next.mmap_overlay_mode = def.mmap_overlay_mode;
            next.chest_search_radius = def.chest_search_radius;
            next.route_auto_pass_farm = def.route_auto_pass_farm;
            next.route_auto_detour_nearby = def.route_auto_detour_nearby;
            next.ws_port = def.ws_port;
            next.lan_companion_enabled = def.lan_companion_enabled;
            next.lan_companion_port = def.lan_companion_port;
        }
        "hotkeys" => {
            next.hotkey_debug = def.hotkey_debug;
            next.hotkey_switch = def.hotkey_switch;
            next.hotkey_nav_mark = def.hotkey_nav_mark;
            next.hotkey_nav_undo = def.hotkey_nav_undo;
            next.hotkey_nav_guide = def.hotkey_nav_guide;
            next.hotkey_nav_guide_next = def.hotkey_nav_guide_next;
            next.hotkey_nav_next = def.hotkey_nav_next;
            next.hotkey_nav_layout = def.hotkey_nav_layout;
            next.hotkey_nav_toggle = def.hotkey_nav_toggle;
            next.hotkey_nav_unlock = def.hotkey_nav_unlock;
            next.hotkey_radar_toggle = def.hotkey_radar_toggle;
            next.hotkey_route_prev = def.hotkey_route_prev;
            next.hotkey_route_next = def.hotkey_route_next;
            next.hotkey_route_stop = def.hotkey_route_stop;
            next.hotkey_nav_detour = def.hotkey_nav_detour;
            next.hotkey_open_gui = def.hotkey_open_gui;
            next.hotkey_cheat_sheet = def.hotkey_cheat_sheet;
            next.hotkey_suppress_conflicts = def.hotkey_suppress_conflicts;
            next.hotkey_profile_version = def.hotkey_profile_version;
        }
        "hud_radar" => {
            next.nav_hud_enabled = def.nav_hud_enabled;
            next.nav_hud_capture_visible = def.nav_hud_capture_visible;
            next.guide_show_summary = def.guide_show_summary;
            next.nav_hud_position = def.nav_hud_position;
            next.nav_hud_custom_pos = def.nav_hud_custom_pos;
            next.nav_hud_guide_zoom_mode = def.nav_hud_guide_zoom_mode;
            next.nav_hud_binding_mode = def.nav_hud_binding_mode;
            next.mmap_overlay_mode = def.mmap_overlay_mode;
            next.radar_enabled = def.radar_enabled;
            next.radar_rect = def.radar_rect;
            next.radar_zoom = def.radar_zoom;
            next.radar_opacity = def.radar_opacity;
        }
        "audio" => {
            next.audio_enabled = def.audio_enabled;
            next.audio_volume = def.audio_volume;
            next.audio_cues = def.audio_cues;
        }
        "gamepad" => {
            next.gamepad = GamepadConfig::default();
        }
        "updates" => {
            next.app_update_mode = def.app_update_mode;
            next.auto_check_app_updates = def.auto_check_app_updates;
            next.hoyolab_sync = def.hoyolab_sync;
        }
        other => {
            return Err(CoreError::InvalidArgument(format!(
                "Unknown config reset section: {other}"
            )));
        }
    }

    commit_and_apply_config(state, &old_cfg, next)
}

fn commit_and_apply_config(
    state: &Arc<AppState>,
    old_cfg: &AppConfig,
    new_cfg: AppConfig,
) -> CoreResult<Value> {
    let ports_changed = new_cfg.ws_port != old_cfg.ws_port
        || new_cfg.lan_companion_port != old_cfg.lan_companion_port;
    let update_mode_changed = new_cfg.app_update_mode != old_cfg.app_update_mode
        || new_cfg.auto_check_app_updates != old_cfg.auto_check_app_updates;
    let lan_changed = new_cfg.lan_companion_enabled != old_cfg.lan_companion_enabled
        || new_cfg.lan_companion_port != old_cfg.lan_companion_port;
    let next_lan_enabled = new_cfg.lan_companion_enabled;
    let next_lan_port = new_cfg.lan_companion_port;

    state.save_config(&new_cfg)?;
    let _ = apply_reloaded_config(state, new_cfg);

    if update_mode_changed {
        state.broadcast_app_update_state();
    }

    if lan_changed {
        if next_lan_enabled {
            state.lan_companion.set_port(next_lan_port);
            if !state.lan_companion.is_running() {
                let _ = state.lan_companion.start_in_background();
            }
            state.push_lan_snapshot(true);
        } else if state.lan_companion.is_running() {
            state.lan_companion.stop_background();
        }
        state.server.broadcast(
            json!({
                "type": "LAN_COMPANION_UPDATED",
                "running": state.lan_companion.is_running(),
            }),
            false,
            false,
        );
    }

    Ok(json!({
        "ports_changed": ports_changed,
        "snapshot": build_snapshot(state),
    }))
}

fn check_hotkey_conflicts_preview(state: &Arc<AppState>, payload: &Value) -> CoreResult<Value> {
    let advisor = AppConflictAdvisor::new(Arc::clone(state));
    advisor.check_conflicts(payload)
}

fn test_audio_preview(state: &Arc<AppState>, payload: &Value) -> CoreResult<Value> {
    let kind = payload
        .get("kind")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| matches!(*s, "success" | "info" | "warning" | "error"))
        .unwrap_or("success");

    let prev_enabled = state.audio.enabled();
    let prev_vol = state.audio.volume();
    if let Some(vol) = payload.get("volume").and_then(Value::as_i64) {
        state.audio.set_volume(vol.clamp(0, 100) as i32);
    }
    state.audio.set_enabled(true);
    let played = state.audio.play(kind, true);
    state.audio.set_volume(prev_vol);
    state.audio.set_enabled(prev_enabled);

    Ok(json!({ "played": played }))
}

fn detect_git_repo_root(state: &AppState) -> Option<PathBuf> {
    let root = state.paths.dev_root()?;
    if root.join(".git").exists() {
        Some(root.to_path_buf())
    } else {
        None
    }
}

fn validate_git_remote(raw: Option<&str>) -> CoreResult<&'static str> {
    let trimmed = raw.unwrap_or("upstream").trim().to_ascii_lowercase();
    for allowed in ALLOWED_GIT_REMOTES {
        if trimmed == allowed {
            return Ok(allowed);
        }
    }
    Err(CoreError::InvalidArgument(format!(
        "Unsupported git remote '{trimmed}' (expected 'upstream' or 'origin')"
    )))
}

fn run_git(repo_root: &Path, args: &[&str]) -> CoreResult<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo_root)
        .output()
        .map_err(|e| CoreError::Sync(format!("Failed to execute git: {e}")))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(CoreError::Sync(format!(
            "git {} failed: {}",
            args.first().copied().unwrap_or(""),
            detail
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn redact_remote_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((scheme, rest)) = trimmed.split_once("://")
        && let Some((_, host_path)) = rest.split_once('@')
    {
        return format!("{scheme}://{host_path}");
    }
    trimmed.to_owned()
}

fn read_repo_status(state: &AppState) -> Value {
    let Some(repo_root) = detect_git_repo_root(state) else {
        return json!({
            "available": false,
            "is_git_repo": false,
        });
    };

    let branch = run_git(&repo_root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    let head_short = run_git(&repo_root, &["rev-parse", "--short", "HEAD"])
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    let porcelain = run_git(&repo_root, &["status", "--porcelain=v1"]).unwrap_or_default();
    let dirty_files: Vec<String> = porcelain
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .take(30)
        .map(ToOwned::to_owned)
        .collect();

    let mut remotes = Map::new();
    for name in ALLOWED_GIT_REMOTES {
        if let Ok(url) = run_git(&repo_root, &["remote", "get-url", name]) {
            remotes.insert(name.to_owned(), Value::String(redact_remote_url(&url)));
        }
    }

    json!({
        "available": true,
        "is_git_repo": true,
        "repo_root": repo_root.to_string_lossy(),
        "branch": branch,
        "head_short": head_short,
        "dirty": !dirty_files.is_empty(),
        "dirty_count": dirty_files.len(),
        "dirty_files": dirty_files,
        "remotes": remotes,
    })
}

fn parse_commit_log(raw: &str) -> Vec<Value> {
    raw.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('\x1f').collect();
            if parts.len() < 5 {
                return None;
            }
            Some(json!({
                "hash": parts[0],
                "short_hash": parts[1],
                "author": parts[2],
                "relative_date": parts[3],
                "subject": parts[4],
            }))
        })
        .collect()
}

fn handle_repo_sync(state: &AppState, payload: &Value) -> CoreResult<Value> {
    let Some(repo_root) = detect_git_repo_root(state) else {
        return Err(CoreError::InvalidArgument(
            "Repository sync is only available when running from a git checkout (Dev mode)"
                .to_owned(),
        ));
    };

    let action = payload
        .get("action")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "status".to_owned());

    match action.as_str() {
        "status" => Ok(read_repo_status(state)),
        "fetch" => {
            let remote = pick_effective_remote(&repo_root, payload.get("remote").and_then(Value::as_str))?;
            let _ = run_git(&repo_root, &["fetch", "--prune", remote, "main"])?;
            let target_ref = format!("{remote}/main");
            let counts_raw =
                run_git(&repo_root, &["rev-list", "--left-right", "--count", &format!("HEAD...{target_ref}")])?;
            let mut split = counts_raw.split_whitespace();
            let ahead: u64 = split.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let behind: u64 = split.next().and_then(|s| s.parse().ok()).unwrap_or(0);

            let log_raw = run_git(
                &repo_root,
                &[
                    "log",
                    &format!("HEAD..{target_ref}"),
                    "--format=%H%x1f%h%x1f%an%x1f%ar%x1f%s",
                    "-n",
                    "25",
                ],
            )?;
            let commits = parse_commit_log(&log_raw);
            let mut status = read_repo_status(state);
            if let Value::Object(ref mut m) = status {
                m.insert("remote".to_owned(), Value::String(remote.to_owned()));
                m.insert("target_ref".to_owned(), Value::String(target_ref));
                m.insert("ahead".to_owned(), Value::from(ahead));
                m.insert("behind".to_owned(), Value::from(behind));
                m.insert("incoming_commits".to_owned(), Value::Array(commits));
            }
            Ok(status)
        }
        "pull" => {
            let remote = pick_effective_remote(&repo_root, payload.get("remote").and_then(Value::as_str))?;
            let status_before = read_repo_status(state);
            if status_before.get("dirty").and_then(Value::as_bool) == Some(true) {
                return Err(CoreError::InvalidArgument(
                    "Working tree has uncommitted changes; commit or stash them before pulling main."
                        .to_owned(),
                ));
            }
            let current_branch = status_before
                .get("branch")
                .and_then(Value::as_str)
                .unwrap_or("");
            if current_branch != "main" {
                return Err(CoreError::InvalidArgument(format!(
                    "Currently on branch '{current_branch}', switch to 'main' before pulling."
                )));
            }
            let output = run_git(&repo_root, &["pull", "--ff-only", remote, "main"])?;
            let mut status = read_repo_status(state);
            if let Value::Object(ref mut m) = status {
                m.insert("pull_output".to_owned(), Value::String(output.trim().to_owned()));
                m.insert("remote".to_owned(), Value::String(remote.to_owned()));
            }
            Ok(status)
        }
        "build_exe" => run_repo_exe_build(&repo_root),
        "deploy_installed" => deploy_dist_to_program_files(&repo_root),
        other => Err(CoreError::InvalidArgument(format!(
            "Unknown repo_sync action: {other}"
        ))),
    }
}

fn pick_effective_remote(repo_root: &Path, requested: Option<&str>) -> CoreResult<&'static str> {
    if let Some(raw) = requested
        && !raw.trim().is_empty()
    {
        return validate_git_remote(Some(raw));
    }
    for candidate in ALLOWED_GIT_REMOTES {
        if run_git(repo_root, &["remote", "get-url", candidate]).is_ok() {
            return Ok(candidate);
        }
    }
    Err(CoreError::InvalidArgument(
        "No 'upstream' or 'origin' git remote found".to_owned(),
    ))
}

fn run_repo_exe_build(repo_root: &Path) -> CoreResult<Value> {
    let script = repo_root.join("installer").join("build_release.ps1");
    if !script.is_file() {
        return Err(CoreError::InvalidArgument(format!(
            "Build script missing: {}",
            script.display()
        )));
    }
    let shell_bin = if Command::new("pwsh").arg("-Version").output().is_ok() {
        "pwsh"
    } else {
        "powershell.exe"
    };
    let script_str = script.to_string_lossy().to_string();
    let out = Command::new(shell_bin)
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script_str,
            "-ExeOnly",
        ])
        .current_dir(repo_root)
        .output()
        .map_err(|e| CoreError::Sync(format!("Failed to launch {shell_bin}: {e}")))?;

    let mut combined = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.trim().is_empty() {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(&stderr);
    }
    if combined.len() > MAX_BUILD_LOG_CHARS {
        let start = combined.len().saturating_sub(MAX_BUILD_LOG_CHARS);
        let safe_start = combined.ceil_char_boundary(start);
        combined = format!("...[truncated]...\n{}", &combined[safe_start..]);
    }
    if !out.status.success() {
        return Err(CoreError::Sync(format!(
            "Release build exited with status {:?}\n{}",
            out.status.code(),
            combined.trim()
        )));
    }
    Ok(json!({
        "built": true,
        "log": combined.trim(),
    }))
}

fn deploy_dist_to_program_files(repo_root: &Path) -> CoreResult<Value> {
    let dist_dir = repo_root.join("dist").join("GenshinHelper");
    let src_app = dist_dir.join("GenshinHelper.exe");
    let src_host = dist_dir.join("GenshinHelperHost.exe");
    if !src_app.is_file() || !src_host.is_file() {
        return Err(CoreError::InvalidArgument(
            "Build Release EXE first (dist/GenshinHelper/GenshinHelper.exe not found).".to_owned(),
        ));
    }
    let install_dir = Path::new(r"C:\Program Files\Genshin Helper");
    if !install_dir.join("GenshinHelper.exe").is_file() {
        return Err(CoreError::InvalidArgument(
            "Installed GenshinHelper.exe not found in C:\\Program Files\\Genshin Helper."
                .to_owned(),
        ));
    }
    let shell_bin = if Command::new("pwsh").arg("-Version").output().is_ok() {
        "pwsh"
    } else {
        "powershell.exe"
    };
    let ps_quote = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let elevated_cmd = format!(
        "Get-Process -Name 'GenshinHelper*' -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -and $_.Path -like 'C:\\Program Files\\Genshin Helper\\*' }} | Stop-Process -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 400; Copy-Item -LiteralPath '{}' -Destination 'C:\\Program Files\\Genshin Helper\\GenshinHelper.exe' -Force; Copy-Item -LiteralPath '{}' -Destination 'C:\\Program Files\\Genshin Helper\\GenshinHelperHost.exe' -Force",
        ps_quote(&src_app),
        ps_quote(&src_host),
    );
    let escaped_inner = elevated_cmd.replace('\'', "''");
    let wrapper = format!(
        "$p = Start-Process '{shell_bin}' -Verb RunAs -Wait -PassThru -ArgumentList @('-NoProfile','-Command','{escaped_inner}'); exit $p.ExitCode"
    );
    let status = Command::new(shell_bin)
        .args(["-NoProfile", "-Command", &wrapper])
        .status()
        .map_err(|e| CoreError::Sync(format!("Failed to launch UAC deploy helper: {e}")))?;
    if !status.success() {
        return Err(CoreError::Sync(format!(
            "UAC copy cancelled or exited with code {:?}",
            status.code()
        )));
    }
    Ok(json!({
        "deployed": true,
        "target_dir": install_dir.to_string_lossy(),
    }))
}

fn handle_quick_action(state: &Arc<AppState>, payload: &Value) -> CoreResult<Value> {
    let action = payload
        .get("action")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    match action.as_str() {
        "focus_map" => {
            let prov = state.server.active_provider();
            state.server.broadcast(
                json!({
                    "type": "FOCUS_MAP_TAB",
                    "target_provider": prov,
                }),
                false,
                false,
            );
            Ok(json!({ "ok": true, "snapshot": build_snapshot(state) }))
        }
        "toggle_radar" => {
            state.handle_radar_toggle_hotkey();
            Ok(json!({ "ok": true, "snapshot": build_snapshot(state) }))
        }
        "toggle_edit_layout" => {
            state.handle_nav_layout_hotkey();
            Ok(json!({ "ok": true, "snapshot": build_snapshot(state) }))
        }
        other => Err(CoreError::InvalidArgument(format!(
            "Unknown quick_action: {other}"
        ))),
    }
}

fn open_allowlisted_folder(state: &AppState, target: &str) -> CoreResult<Value> {
    let dir = match target.trim().to_ascii_lowercase().as_str() {
        "config" => state
            .config_path
            .parent()
            .unwrap_or_else(|| state.paths.config_dir())
            .to_path_buf(),
        "diagnostics" => state.paths.diagnostics_dir.clone(),
        "routes" => state.paths.routes_dir(),
        "data" => state.paths.data_dir.clone(),
        other => {
            return Err(CoreError::InvalidArgument(format!(
                "Invalid folder target: {other}"
            )));
        }
    };

    let _ = std::fs::create_dir_all(&dir);
    open_folder_in_explorer(&dir);
    Ok(json!({
        "opened": true,
        "path": dir.to_string_lossy(),
    }))
}

#[cfg(windows)]
fn open_folder_in_explorer(dir: &Path) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};

    if cfg!(test) {
        return;
    }
    let wide: Vec<u16> = dir
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated for the duration of `ShellExecuteW`.
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(not(windows))]
fn open_folder_in_explorer(_dir: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::make_test_state;
    use std::sync::atomic::AtomicUsize;

    static BRIDGE_SEQ: AtomicUsize = AtomicUsize::new(0);

    fn temp_root(label: &str) -> PathBuf {
        let seq = BRIDGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "gh_app_settings_bridge_{label}_{}_{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn get_snapshot_returns_config_version_and_sections() {
        let root = temp_root("snapshot");
        let state = make_test_state(&root);

        let resp = handle_bridge_request(&state, r#"{"id":1,"cmd":"get_snapshot"}"#);
        assert_eq!(resp["id"], 1);
        assert_eq!(resp["ok"], true);
        let data = &resp["data"];
        assert_eq!(data["app_version"], crate::BUILD_APP_VERSION);
        assert!(data["config"]["hotkey_nav_mark"].is_string());
        assert!(data["config"]["hoyolab_sync"]["default_map_ids"].is_array());
        assert!(data["hotkey_actions"].as_array().unwrap().len() >= 15);
        assert!(data["app_update"]["phase"].is_string());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn save_config_deep_merges_nested_sections_and_persists() {
        let root = temp_root("save_patch");
        let state = make_test_state(&root);

        let resp = handle_bridge_request(
            &state,
            r#"{
                "id": 2,
                "cmd": "save_config",
                "payload": {
                    "chest_search_radius": 45.0,
                    "audio_volume": 72,
                    "audio_cues": { "alerts": false },
                    "gamepad": { "trigger_threshold": 0.65 }
                }
            }"#,
        );
        assert_eq!(resp["ok"], true, "unexpected err: {resp}");
        let cfg = state.config.read().unwrap().clone();
        assert!((cfg.chest_search_radius - 45.0).abs() < 1e-6);
        assert_eq!(cfg.audio_volume, 72);
        assert!(!cfg.audio_cues.alerts);
        assert!(cfg.audio_cues.map_sync, "sibling cue must stay preserved");
        assert!((cfg.gamepad.trigger_threshold - 0.65).abs() < 1e-3);

        let disk_cfg = AppConfig::load_from_file(&state.config_path).unwrap();
        assert_eq!(disk_cfg.audio_volume, 72);
        assert!(!disk_cfg.audio_cues.alerts);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reset_section_restores_hotkeys_without_clobbering_audio() {
        let root = temp_root("reset_sec");
        let state = make_test_state(&root);

        let _ = handle_bridge_request(
            &state,
            r#"{
                "id": 3,
                "cmd": "save_config",
                "payload": {
                    "audio_volume": 15,
                    "hotkey_nav_mark": "alt+j"
                }
            }"#,
        );
        let resp = handle_bridge_request(
            &state,
            r#"{"id": 4, "cmd": "reset_section", "payload": {"section": "hotkeys"}}"#,
        );
        assert_eq!(resp["ok"], true);
        let cfg = state.config.read().unwrap().clone();
        assert_eq!(cfg.hotkey_nav_mark, AppConfig::default().hotkey_nav_mark);
        assert_eq!(cfg.audio_volume, 15);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn conflict_preview_and_allowlists_enforce_safety_bounds() {
        let root = temp_root("safety");
        let state = make_test_state(&root);

        let conflict_resp = handle_bridge_request(
            &state,
            r#"{
                "id": 5,
                "cmd": "check_hotkey_conflicts",
                "payload": { "bindings": { "debug": "alt+f4", "nav_mark": "alt+f4" } }
            }"#,
        );
        assert_eq!(conflict_resp["ok"], true);
        let actions = &conflict_resp["data"]["actions"];
        assert_eq!(actions["debug"]["ok"], false);

        let bad_folder = handle_bridge_request(
            &state,
            r#"{"id": 6, "cmd": "open_folder", "payload": {"target": "../system32"}}"#,
        );
        assert_eq!(bad_folder["ok"], false);

        let bad_remote = validate_git_remote(Some("https://evil.invalid/repo"));
        assert!(bad_remote.is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn repo_sync_fetch_and_dirty_pull_guard_work_on_real_temp_git_repo() {
        let root = temp_root("git_repo");
        let upstream_dir = root.join("upstream.git");
        let work_dir = root.join("work");
        std::fs::create_dir_all(&work_dir).unwrap();
        std::fs::create_dir_all(work_dir.join("extension")).unwrap();
        std::fs::create_dir_all(work_dir.join("rust")).unwrap();
        std::fs::write(work_dir.join(".gitignore"), "config.json\nscratch/\n").unwrap();
        std::fs::write(work_dir.join("extension").join("manifest.json"), "{}").unwrap();
        std::fs::write(work_dir.join("rust").join("Cargo.toml"), "[workspace]").unwrap();

        let git_ok = |dir: &Path, args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(dir)
                .output()
                .expect("git");
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };

        git_ok(&root, &["init", "--bare", upstream_dir.to_str().unwrap()]);
        git_ok(&upstream_dir, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        git_ok(&work_dir, &["init", "-b", "main"]);
        git_ok(&work_dir, &["config", "user.email", "test@example.com"]);
        git_ok(&work_dir, &["config", "user.name", "Test User"]);
        git_ok(&work_dir, &["add", "."]);
        git_ok(&work_dir, &["commit", "-m", "initial"]);
        git_ok(
            &work_dir,
            &["remote", "add", "upstream", upstream_dir.to_str().unwrap()],
        );
        git_ok(&work_dir, &["push", "-u", "upstream", "main"]);

        // Make a new commit in a second clone and push to upstream/main
        let peer_dir = root.join("peer");
        git_ok(
            &root,
            &[
                "clone",
                upstream_dir.to_str().unwrap(),
                peer_dir.to_str().unwrap(),
            ],
        );
        git_ok(&peer_dir, &["config", "user.email", "peer@example.com"]);
        git_ok(&peer_dir, &["config", "user.name", "Peer"]);
        std::fs::write(peer_dir.join("README.md"), "update").unwrap();
        git_ok(&peer_dir, &["add", "README.md"]);
        git_ok(&peer_dir, &["commit", "-m", "feat: upstream change"]);
        git_ok(&peer_dir, &["push", "origin", "HEAD:main"]);

        // Point AppPaths at work_dir via resolve_with
        let mut state = Arc::try_unwrap(make_test_state(&work_dir)).unwrap_or_else(|_| panic!());
        state.paths = gh_core::paths::AppPaths::resolve_with(&gh_core::paths::PathEnv {
            dev_root_env: Some(work_dir.clone()),
            appdata: Some(root.join("appdata")),
            localappdata: Some(root.join("localappdata")),
            ..Default::default()
        });
        let state = Arc::new(state);

        let fetch_resp = handle_bridge_request(
            &state,
            r#"{"id": 7, "cmd": "repo_sync", "payload": {"action": "fetch", "remote": "upstream"}}"#,
        );
        assert_eq!(fetch_resp["ok"], true, "fetch_resp: {fetch_resp}");
        assert_eq!(fetch_resp["data"]["behind"], 1);
        assert_eq!(
            fetch_resp["data"]["incoming_commits"][0]["subject"],
            "feat: upstream change"
        );

        // Dirty tree blocks pull
        std::fs::write(work_dir.join("dirty.txt"), "wip").unwrap();
        let blocked = handle_bridge_request(
            &state,
            r#"{"id": 8, "cmd": "repo_sync", "payload": {"action": "pull", "remote": "upstream"}}"#,
        );
        assert_eq!(blocked["ok"], false);
        let _ = std::fs::remove_file(work_dir.join("dirty.txt"));

        // Clean tree fast-forwards cleanly
        let pulled = handle_bridge_request(
            &state,
            r#"{"id": 9, "cmd": "repo_sync", "payload": {"action": "pull", "remote": "upstream"}}"#,
        );
        assert_eq!(pulled["ok"], true, "pulled: {pulled}");
        assert!(work_dir.join("README.md").is_file());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reset_sections_and_all_restore_exact_defaults_and_safe_gamepad_preset_works() {
        let root = temp_root("reset_sections");
        let state = make_test_state(&root);
        let def = AppConfig::default();

        // Customize fields across sections
        let dirty = handle_bridge_request(
            &state,
            r#"{
                "id": 10,
                "cmd": "save_config",
                "payload": {
                    "language": "ja",
                    "chest_search_radius": 75.0,
                    "radar_enabled": true,
                    "audio_volume": 88,
                    "app_update_mode": "off",
                    "hotkey_nav_mark": "ctrl+k",
                    "gamepad": { "enabled": true, "user_configured": true, "stick_deadzone": 0.45 }
                }
            }"#,
        );
        assert_eq!(dirty["ok"], true);

        // Reset general preserves audio/hotkeys
        let r_gen = handle_bridge_request(
            &state,
            r#"{"id": 11, "cmd": "reset_section", "payload": {"section": "general"}}"#,
        );
        assert_eq!(r_gen["ok"], true);
        let cfg_gen = state.config.read().unwrap().clone();
        assert_eq!(cfg_gen.language, def.language);
        assert!((cfg_gen.chest_search_radius - def.chest_search_radius).abs() < 1e-6);
        assert_eq!(cfg_gen.audio_volume, 88);

        // Activate safe preset
        let gp_preset = handle_bridge_request(
            &state,
            r#"{"id": 12, "cmd": "activate_gamepad_safe_preset", "payload": {}}"#,
        );
        assert_eq!(gp_preset["ok"], true);
        assert!(state.config.read().unwrap().gamepad.enabled);
        assert!(!state.config.read().unwrap().gamepad.bindings.is_empty());

        // Reset all restores AppConfig::default() completely
        let r_all = handle_bridge_request(
            &state,
            r#"{"id": 13, "cmd": "reset_section", "payload": {"section": "all"}}"#,
        );
        assert_eq!(r_all["ok"], true);
        assert_eq!(*state.config.read().unwrap(), def);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn snapshot_exposes_map_status_gamepad_conflicts_and_quick_actions_work() {
        let root = temp_root("qol_bridge");
        let state = make_test_state(&root);

        let snap = handle_bridge_request(&state, r#"{"id": 14, "cmd": "get_snapshot", "payload": {}}"#);
        assert_eq!(snap["ok"], true);
        assert_eq!(snap["data"]["map_status"]["active_provider"], "hoyolab");
        assert!(snap["data"]["resolved_hud_labels"]["nav_mark"].is_string());
        assert!(snap["data"]["gamepad_conflicts"]["actions"].is_object());
        assert!(snap["data"]["active_input_source"].is_string());

        let rec = handle_bridge_request(
            &state,
            r#"{"id": 15, "cmd": "gamepad_record", "payload": {"mode": "start", "action": "nav_mark"}}"#,
        );
        assert_eq!(rec["ok"], true);
        assert_eq!(rec["data"]["record"]["state"], "listening");
        let rec_cancel = handle_bridge_request(
            &state,
            r#"{"id": 16, "cmd": "gamepad_record", "payload": {"mode": "cancel"}}"#,
        );
        assert_eq!(rec_cancel["ok"], true);
        assert_eq!(rec_cancel["data"]["record"]["state"], "cancelled");

        let qa = handle_bridge_request(
            &state,
            r#"{"id": 17, "cmd": "quick_action", "payload": {"action": "focus_map"}}"#,
        );
        assert_eq!(qa["ok"], true);

        let bad_qa = handle_bridge_request(
            &state,
            r#"{"id": 18, "cmd": "quick_action", "payload": {"action": "bogus"}}"#,
        );
        assert_eq!(bad_qa["ok"], false);

        let _ = std::fs::remove_dir_all(&root);
    }
}
