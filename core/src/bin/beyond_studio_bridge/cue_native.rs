use serde::Serialize;
use serde_json::Value;
use std::{

    fs,
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant, SystemTime},
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCueImage {
    pub slot: u32,
    pub png_base64: String,
}

pub fn folder() -> Result<PathBuf, String> {
    if let Some(custom) = std::env::var_os("BEYOND_CUE_THUMB_DIR") {
        return Ok(PathBuf::from(custom));
    }
    let home = std::env::var_os("USERPROFILE").ok_or("USERPROFILE unavailable")?;
    Ok(PathBuf::from(home)
        .join("Desktop")
        .join("ZEN_Cue_Thumb_Export"))
}

fn encode_base64(bytes: &[u8]) -> String {
    const CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for b in bytes.chunks(3) {
        let n = ((b[0] as u32) << 16)
            | ((b.get(1).copied().unwrap_or(0) as u32) << 8)
            | b.get(2).copied().unwrap_or(0) as u32;
        out.push(CHARS[((n >> 18) & 63) as usize] as char);
        out.push(CHARS[((n >> 12) & 63) as usize] as char);
        out.push(if b.len() > 1 {
            CHARS[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if b.len() > 2 {
            CHARS[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn filename_ids(name: &str) -> Option<(u32, u32)> {
    let name = name.strip_prefix("Cue_")?.strip_suffix(".png")?;
    let (p, s) = name.split_once('_')?;
    Some((p.parse::<u32>().ok()?, s.parse::<u32>().ok()?))
}

pub fn read_page(page: u32) -> Result<(u32, Vec<NativeCueImage>), String> {
    if page == 0 {
        return Err("Cue page must be 1-based".into());
    }
    let root = folder()?;
    let entries =
        fs::read_dir(&root).map_err(|e| format!("BEYOND Cue export {}: {e}", root.display()))?;
    let mut max_page = 0u32;
    let mut items = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some((p, slot)) = filename_ids(&name.to_string_lossy()) else {
            continue;
        };
        max_page = max_page.max(p);
        if p != page || slot == 0 || slot > 256 {
            continue;
        }
        let bytes = fs::read(entry.path()).map_err(|e| e.to_string())?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            continue;
        }
        items.push(NativeCueImage {
            slot,
            png_base64: encode_base64(&bytes),
        });
    }
    items.sort_by_key(|i| i.slot);
    if max_page == 0 {
        return Err("No native BEYOND PNG cue thumbnails found".into());
    }
    Ok((max_page, items))
}

fn agent(args: &[&str]) -> Result<Value, String> {
    let path = PathBuf::from(std::env::var_os("APPDATA").ok_or("APPDATA unavailable")?)
        .join("npm/node_modules/agent-desktop/bin/agent-desktop-win32-x64.exe");
    let output = Command::new(path)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    let body: Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("Agent Desktop JSON: {e}"))?;
    if !output.status.success() || body["ok"] != true {
        return Err(format!("Agent Desktop: {}", body["error"]));
    }
    Ok(body["data"].clone())
}

fn find_window(contains: &str) -> Result<Option<String>, String> {
    let windows = agent(&["list-windows"])?;
    Ok(windows.as_array().and_then(|w| {
        w.iter()
            .find(|x| {
                x["app_name"] == "BEYOND.exe"
                    && x["title"].as_str().is_some_and(|s| s.contains(contains))
            })
            .and_then(|x| x["id"].as_str())
            .map(str::to_owned)
    }))
}

fn wait_window(contains: &str) -> Result<String, String> {
    for _ in 0..15 {
        if let Some(w) = find_window(contains)? {
            return Ok(w);
        }
        thread::sleep(Duration::from_millis(200));
    }
    Err(format!("BEYOND window not found: {contains}"))
}

fn snapshot(window: &str) -> Result<Value, String> {
    Ok(agent(&["snapshot", "--window-id", window, "--compact", "-i"])?["tree"].clone())
}

fn walk_ref(node: &Value, name: &str) -> Option<String> {
    if node["name"] == name
        && node["ref_id"].is_string()
        && !node["states"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == "offscreen"))
    {
        return node["ref_id"].as_str().map(str::to_owned);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|n| walk_ref(n, name))
}

fn walk_id(node: &Value, id: &str) -> Option<String> {
    if node["native_id"]["value"].as_str() == Some(id) && node["role"] == "menuitem" {
        return node["ref_id"].as_str().map(str::to_owned);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|n| walk_id(n, id))
}

fn picker_items(node: &Value, out: &mut Vec<(String, String, bool)>) {
    if node["role"] == "treeitem" {
        if let (Some(name), Some(reference)) =
            (node["name"].as_str(), node["ref_id"].as_str())
        {
            let selected = node["states"].as_array().is_some_and(|states|
                states.iter().any(|state| state == "selected"));
            out.push((name.to_owned(), reference.to_owned(), selected));
        }
    }
    if let Some(children) = node["children"].as_array() {
        for child in children { picker_items(child, out); }
    }
}

fn picker_tree(window: &str) -> Result<Value, String> {
    Ok(agent(&["snapshot", "--window-id", window,
        "--skeleton", "--compact", "-i"])?["tree"].clone())
}

fn click(ref_id: &str) -> Result<(), String> {
    agent(&["click", ref_id])?;
    Ok(())
}

fn click_ui_bounds(ref_id: &str) -> Result<(), String> {
    let bounds = agent(&["get", ref_id, "--property", "bounds"])?;
    let b = &bounds["value"];
    let x = b["x"].as_f64().ok_or("UIA x unavailable")?
        + b["width"].as_f64().ok_or("UIA width unavailable")? / 2.;
    let y = b["y"].as_f64().ok_or("UIA y unavailable")?
        + b["height"].as_f64().ok_or("UIA height unavailable")? / 2.;
    let coords = format!("{},{}", x.round() as i32, y.round() as i32);
    agent(&["mouse-click", "--headed", "--xy", &coords])?;
    Ok(())
}

fn select_radio(window: &str, name: &str) -> Result<(), String> {
    let tree = snapshot(window)?;
    let radio =
        walk_ref(&tree, name).ok_or_else(|| format!("BEYOND export option {name} missing"))?;
    let already_selected = tree["children"].as_array().is_some_and(|_| {
        fn selected(n: &Value, ref_id: &str) -> bool {
            if n["ref_id"] == ref_id {
                return n["states"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|s| s == "selected"));
            }
            n["children"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| selected(v, ref_id)))
        }
        selected(&tree, &radio)
    });
    if !already_selected {
        click_ui_bounds(&radio)?;
        let new = snapshot(window)?;
        fn is_selected(n: &Value, name: &str) -> bool {
            if n["name"] == name {
                return n["states"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x == "selected"));
            }
            n["children"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| is_selected(x, name)))
        }
        if !is_selected(&new, name) {
            return Err(format!("BEYOND did not select {name}"));
        }
    }
    Ok(())
}

/// Ask BEYOND itself to render its native Cue thumbnails to PNG.
/// This is its built-in File > Export cue thumbnails, not CITP or a screenshot.
pub fn export_workspace() -> Result<(), String> {
    let root = folder()?;
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let main = wait_window("Lasershow Designer BEYOND")?;
    let dialog = if let Some(w) = find_window("Export Cue thumbnails")? {
        w
    } else {
        agent(&["press", "--headed", "--window-id", &main, "alt+f"])?;
        let tree = snapshot(&main)?;
        let option =
            walk_id(&tree, "132").ok_or("BEYOND File/Export Cue thumbnails command not found")?;
        click(&option)?;
        wait_window("Export Cue thumbnails")?
    };
    let result = (|| {
        select_radio(&dialog, "Workspace")?;
        select_radio(&dialog, "PNG")?;
        let tree = snapshot(&dialog)?;
        click(&walk_ref(&tree, "Save...").ok_or("BEYOND Save... missing")?)?;
        let picker = wait_window("選擇資料夾")?;
        let picker_result: Result<(), String> = (|| {
            // Folder Browse may duplicate accessibility identities. Its
            // selected tree item already has keyboard focus; navigate by
            // native keyboard order without hard-coded screen coordinates.
            let tree = picker_tree(&picker)?;
            let name = root.file_name().and_then(|x| x.to_str())
                .ok_or("BEYOND Cue destination folder name unavailable")?;
            let mut items = Vec::new();
            picker_items(&tree, &mut items);
            let goal = items.iter().position(|(n, _, _)| n == name)
                .ok_or_else(|| format!("Folder chooser cannot locate {name}"))?;
            let current = items.iter().position(|(_, _, selected)| *selected)
                .ok_or("Folder chooser has no selected tree item")?;
            if current != goal {
                let direction = if goal > current { "down" } else { "up" };
                for _ in 0..goal.abs_diff(current) {
                    agent(&["press", "--window-id", &picker, direction])?;
                }
            }
            let selected_tree = picker_tree(&picker)?;
            let mut selected = Vec::new();
            picker_items(&selected_tree, &mut selected);
            if !selected.iter().any(|(n, _, on)| n == name && *on) {
                return Err("BEYOND did not select native thumbnail destination folder".into());
            }
            click(&walk_ref(&selected_tree, "確定").ok_or("Folder chooser confirm missing")?)?;
            Ok(())
        })();
        if picker_result.is_err() {
            if let Ok(tree) = snapshot(&picker) {
                if let Some(c) = walk_ref(&tree, "取消") {
                    let _ = click(&c);
                }
            }
        }
        picker_result?;
        // BEYOND finishes writing thousands of PNGs after its folder chooser closes.
        // Wait for the exported file count to settle rather than serving partial pages.
        let started = Instant::now();
        let mut last_count = 0usize;
        let mut steady = 0usize;
        let mut saw_fresh = false;
        while started.elapsed() < Duration::from_secs(35) {
            thread::sleep(Duration::from_millis(600));
            let mut count = 0usize;
            for e in fs::read_dir(&root).map_err(|e| e.to_string())? {
                let e = e.map_err(|e| e.to_string())?;
                if filename_ids(&e.file_name().to_string_lossy()).is_some() {
                    count += 1;
                    if e.metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .is_some_and(|m| m >= SystemTime::now() - Duration::from_secs(75))
                    {
                        saw_fresh = true;
                    }
                }
            }
            if count > 0 && count == last_count {
                steady += 1;
            } else {
                steady = 0;
            }
            last_count = count;
            if saw_fresh && steady >= 4 {
                break;
            }
        }
        if !saw_fresh {
            return Err("BEYOND did not export updated PNG thumbnails".into());
        }
        Ok(())
    })();
    if let Ok(tree) = snapshot(&dialog) {
        if let Some(close) = walk_ref(&tree, "Close") {
            let _ = click(&close);
        }
    }
    result
}
