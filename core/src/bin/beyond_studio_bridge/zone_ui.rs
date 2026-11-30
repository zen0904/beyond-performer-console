use serde_json::Value;
use std::{path::PathBuf, process::Command, thread, time::Duration};

fn agent(args: &[&str]) -> Result<Value, String> {
    let appdata = std::env::var_os("APPDATA").ok_or("APPDATA is not set")?;
    let exe = PathBuf::from(appdata)
        .join("npm")
        .join("node_modules")
        .join("agent-desktop")
        .join("bin")
        .join("agent-desktop-win32-x64.exe");
    let output = Command::new(&exe)
        .args(args)
        .output()
        .map_err(|e| format!("agent-desktop: {e}"))?;
    let result: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("agent-desktop JSON: {e}"))?;
    if !output.status.success() || result["ok"] != true {
        return Err(format!("agent-desktop: {}", result["error"]));
    }
    Ok(result["data"].clone())
}

fn named_ref(node: &Value, name: &str) -> Option<String> {
    if node["name"].as_str() == Some(name) {
        return node["ref_id"].as_str().map(str::to_owned);
    }
    node["children"].as_array()?.iter().find_map(|c| named_ref(c, name))
}

fn zone_list(node: &Value) -> Option<(String, Vec<bool>)> {
    if node["role"] == "listbox" {
        if let (Some(reference), Some(children)) =
            (node["ref_id"].as_str(), node["children"].as_array())
        {
            let options = children.iter()
                .filter(|c| c["role"] == "option" && c["name"].is_null())
                .collect::<Vec<_>>();
            if !options.is_empty() {
                let selected = options.iter().map(|option|
                    option["states"].as_array().is_some_and(|states|
                        states.iter().any(|state| state == "selected")))
                    .collect::<Vec<_>>();
                return Some((reference.to_owned(), selected));
            }
        }
    }
    node["children"].as_array()?.iter().find_map(zone_list)
}

fn projector_option(node: &Value, projector: u32) -> Option<(String, bool)> {
    let prefix = format!("Projector {projector}:");
    if node["role"] == "option" && node["name"].as_str()?.starts_with(&prefix) {
        let reference = node["ref_id"].as_str()?.to_owned();
        let selected = node["states"].as_array().is_some_and(|states|
            states.iter().any(|state| state == "selected"));
        return Some((reference, selected));
    }
    node["children"].as_array()?.iter().find_map(|c| projector_option(c, projector))
}

fn find_dialog() -> Result<Option<String>, String> {
    let data = agent(&["list-windows"])?;
    Ok(data.as_array().and_then(|windows| windows.iter()
        .find(|w| w["title"] == "Projection zones" && w["app_name"] == "BEYOND.exe")
        .and_then(|w| w["id"].as_str()).map(str::to_owned)))
}

fn snapshot(window: &str) -> Result<Value, String> {
    Ok(agent(&["snapshot", "--window-id", window, "--skeleton", "--compact", "-i"])?
        ["tree"].clone())
}

fn full_snapshot(window: &str) -> Result<Value, String> {
    Ok(agent(&["snapshot", "--window-id", window, "--compact", "-i"])?["tree"].clone())
}

fn click(reference: &str) -> Result<(), String> {
    agent(&["click", reference]).map(|_| ())
}

fn cancel_dialog(window: &str) {
    if let Ok(tree) = snapshot(window) {
        if let Some(reference) = named_ref(&tree, "Cancel") {
            let _ = click(&reference);
        }
    }
}

/// BEYOND 5.5 has no working published ProjectorIndex setter. Its own
/// Projection zones dialog does, and agent-desktop exposes its controls by
/// accessibility refs, without mouse coordinates or a separate service.
pub fn set_primary_projector<F>(zone: u32, projector: u32, open_dialog: F) -> Result<(), String>
where
    F: FnOnce() -> Result<(), String>,
{
    if zone == 0 || projector == 0 {
        return Err("BEYOND Zone and Projector IDs are one-based".into());
    }
    let mut window = find_dialog()?;
    if window.is_none() {
        open_dialog()?;
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(200));
            window = find_dialog()?;
            if window.is_some() { break; }
        }
    }
    let window = window.ok_or("BEYOND Projection zones dialog did not open")?;
    let result = (|| {
        let mut tree = snapshot(&window)?;
        let (listbox, zone_states) = zone_list(&tree).ok_or("Native Zone list not exposed")?;
        let index = (zone - 1) as usize;
        let selected = *zone_states.get(index).ok_or("Native Zone not found")?;
        if !selected {
            // BEYOND's owner-drawn Zone options have no accessible names and
            // agent-desktop correctly rejects clicking indistinguishable refs.
            // Focus the unique Zone list and navigate by keyboard index instead.
            agent(&["--headed", "focus", &listbox])?;
            agent(&["press", "home"])?;
            for _ in 0..index { agent(&["press", "down"])?; }
            let checked = snapshot(&window)?;
            if !zone_list(&checked).is_some_and(|(_, states)| states.get(index) == Some(&true)) {
                return Err("BEYOND did not select requested Zone".into());
            }
        }
        tree = snapshot(&window)?;
        if named_ref(&tree, "Output this zone to: ").is_none() {
            let general = named_ref(&tree, "General").ok_or("Native General tab not found")?;
            click(&general)?;
            tree = snapshot(&window)?;
        }
        let group = named_ref(&tree, "Output this zone to: ")
            .ok_or("Native Projector selection group not found")?;
        let ok = named_ref(&tree, "OK").ok_or("Native OK button not found")?;
        let entries = agent(&["snapshot", "--root", &group, "--compact", "-i"])?;
        let (reference, already_selected) =
            projector_option(&entries["tree"], projector).ok_or("Native Projector not found")?;
        if !already_selected {
            click(&reference)?;
            let changed = agent(&["snapshot", "--root", &group, "--compact", "-i"])?;
            if !projector_option(&changed["tree"], projector).is_some_and(|(_, selected)| selected) {
                return Err("BEYOND did not select requested Projector".into());
            }
        }
        click(&ok)?;
        Ok(())
    })();
    if result.is_err() { cancel_dialog(&window); }
    result
}

fn select_zone(window: &str, zone: u32) -> Result<Value, String> {
    if zone == 0 { return Err("Native zone ID must be one-based".into()); }
    let mut tree = snapshot(window)?;
    let (listbox, states) = zone_list(&tree).ok_or("Native Zone list not exposed")?;
    let index = (zone - 1) as usize;
    if !*states.get(index).ok_or("Native Zone not found")? {
        agent(&["--headed", "focus", &listbox])?;
        agent(&["press", "home"])?;
        for _ in 0..index { agent(&["press", "down"])?; }
        tree = snapshot(window)?;
        if !zone_list(&tree).is_some_and(|(_, selected)| selected.get(index) == Some(&true)) {
            return Err("BEYOND did not select requested Zone".into());
        }
    }
    Ok(tree)
}

fn zone_destination_lists(tree: &Value) -> Result<(Vec<String>, Vec<String>), String> {
    let lists = tree["children"].as_array()
        .ok_or("Native destination dialog has no child controls")?
        .iter().filter(|c| c["role"] == "listbox").collect::<Vec<_>>();
    if lists.len() != 2 {
        return Err("Expected available/selected destination lists".into());
    }
    let names = |list: &Value| list["children"].as_array().map(|a| {
        a.iter().filter_map(|x| x["name"].as_str().map(str::to_owned)).collect()
    }).unwrap_or_default();
    Ok((names(lists[0]), names(lists[1])))
}

fn named_option(tree: &Value, name: &str) -> Option<String> {
    if tree["role"] == "option" && tree["name"].as_str() == Some(name) {
        return tree["ref_id"].as_str().map(str::to_owned);
    }
    tree["children"].as_array()?.iter().find_map(|c| named_option(c, name))
}

fn find_destination_dialog() -> Result<Option<String>, String> {
    let data = agent(&["list-windows"])?;
    Ok(data.as_array().and_then(|windows| windows.iter()
        .find(|w| w["title"] == "Add zone - Select destination"
            && w["app_name"] == "BEYOND.exe")
        .and_then(|w| w["id"].as_str()).map(str::to_owned)))
}

/// Read BEYOND's persistent "Also to..." Zone->Zone distribution, or toggle
/// one named destination. Uses the application's existing modal editors and
/// only semantic accessibility refs; no coordinate assumptions.
fn distribution_once<F>(
    zone: u32,
    toggle: Option<(&str, bool)>,
    open_dialog: &mut F,
) -> Result<Vec<String>, String>
where
    F: FnMut() -> Result<(), String>,
{
    let mut window = find_dialog()?;
    if window.is_none() {
        open_dialog()?;
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(200));
            window = find_dialog()?;
            if window.is_some() { break; }
        }
    }
    let window = window.ok_or("BEYOND Projection zones dialog did not open")?;
    let result = (|| {
        let mut tree = select_zone(&window, zone)?;
        let tab = named_ref(&tree, "Also to...").ok_or("BEYOND Also to tab unavailable")?;
        click(&tab)?;
        tree = full_snapshot(&window)?;
        let edit = named_ref(&tree, "Edit...")
            .ok_or("BEYOND distribution editor unavailable")?;
        click(&edit)?;

        let mut child = find_destination_dialog()?;
        for _ in 0..12 {
            if child.is_some() { break; }
            thread::sleep(Duration::from_millis(200));
            child = find_destination_dialog()?;
        }
        let child = child.ok_or("BEYOND distribution destination dialog did not open")?;
        let work = (|| {
            let mut tree = full_snapshot(&child)?;
            let (available, selected) = zone_destination_lists(&tree)?;
            let mut changed = false;
            if let Some((target, enabled)) = toggle {
                let present = selected.iter().any(|name| name == target);
                if present != enabled {
                    let source = if enabled { &available } else { &selected };
                    if !source.iter().any(|name| name == target) {
                        return Err(format!("BEYOND destination '{target}' was not found"));
                    }
                    let option = named_option(&tree, target)
                        .ok_or("Native distribution option not accessible")?;
                    click(&option)?;
                    tree = full_snapshot(&child)?;
                    let (_, after) = zone_destination_lists(&tree)?;
                    if after.iter().any(|name| name == target) != enabled {
                        return Err("BEYOND did not change destination selection".into());
                    }
                    changed = true;
                }
            }
            let (_, names) = zone_destination_lists(&tree)?;
            if changed {
                let ok = named_ref(&tree, "OK").ok_or("Native distribution OK unavailable")?;
                click(&ok)?;
            } else {
                cancel_dialog(&child);
            }
            Ok((names, changed))
        })();
        if work.is_err() { cancel_dialog(&child); }
        let (names, changed) = work?;
        tree = snapshot(&window)?;
        if changed {
            click(&named_ref(&tree, "OK").ok_or("Native Projection Zones OK unavailable")?)?;
        } else {
            cancel_dialog(&window);
        }
        Ok(names)
    })();
    if result.is_err() {
        if let Ok(Some(child)) = find_destination_dialog() { cancel_dialog(&child); }
        cancel_dialog(&window);
    }
    result
}

pub fn read_distribution<F>(zone: u32, mut open_dialog: F) -> Result<Vec<String>, String>
where
    F: FnMut() -> Result<(), String>,
{
    distribution_once(zone, None, &mut open_dialog)
}

pub fn set_distribution<F>(
    zone: u32, destination: &str, enabled: bool, mut open_dialog: F,
) -> Result<Vec<String>, String>
where
    F: FnMut() -> Result<(), String>,
{
    distribution_once(zone, Some((destination, enabled)), &mut open_dialog)?;
    let saved = distribution_once(zone, None, &mut open_dialog)?;
    if saved.iter().any(|name| name == destination) != enabled {
        return Err("BEYOND did not persist Also to distribution".into());
    }
    Ok(saved)
}
