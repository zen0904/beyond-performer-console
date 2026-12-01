use serde_json::Value;
use std::{fs, path::{Path, PathBuf}, process::Command, thread, time::{Duration, Instant}};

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
        return Err(format!("agent-desktop {}: {}", args.join(" "), result["error"]));
    }
    Ok(result["data"].clone())
}

fn named_ref(node: &Value, name: &str) -> Option<String> {
    if node["name"].as_str() == Some(name) {
        return node["ref_id"].as_str().map(str::to_owned);
    }
    node["children"].as_array()?.iter().find_map(|c| named_ref(c, name))
}

// BEYOND has multiple UI objects called "Geometric correction":
// the info group is not actionable, only the actual tab supports Select.
fn named_tab_ref(node: &Value, name: &str) -> Option<String> {
    if node["role"] == "tab" && node["name"].as_str() == Some(name) {
        return node["ref_id"].as_str().map(str::to_owned);
    }
    node["children"].as_array()?.iter()
        .find_map(|child| named_tab_ref(child, name))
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

/// BEYOND sometimes acknowledges ProjectionZonesDialog over OSC but doesn't
/// actually open its settings dialog. Use the already-installed Agent Desktop
/// to invoke the original Settings -> Projection Zones menu item directly.
fn open_projection_zones_ui() -> Result<(), String> {
    let windows = agent(&["list-windows"])?;
    let main = windows.as_array()
        .and_then(|items| items.iter().find(|w| {
            w["app_name"].as_str() == Some("BEYOND.exe")
                && w["title"].as_str().is_some_and(|t|
                    t.starts_with("Lasershow Designer BEYOND"))
                && w["id"].is_string()
        }))
        .ok_or("BEYOND main window unavailable")?;
    let id = main["id"].as_str().ok_or("Missing BEYOND window ID")?;
    let x = main["bounds"]["x"].as_f64().ok_or("Missing BEYOND window X")?;
    let y = main["bounds"]["y"].as_f64().ok_or("Missing BEYOND window Y")?;
    let settings = format!("{},{}", (x + 586.0).round() as i32,
        (y + 66.0).round() as i32);
    let item_xy = format!("{},{}", (x + 634.0).round() as i32,
        (y + 172.0).round() as i32);
    fn find_menu(node: &Value) -> Option<String> {
        if node["role"] == "menuitem"
            && node["native_id"]["value"].as_str() == Some("341") {
            return node["ref_id"].as_str().map(str::to_owned);
        }
        node["children"].as_array()?.iter().find_map(find_menu)
    }
    for _ in 0..2 {
        if find_dialog()?.is_some() { return Ok(()); }
        agent(&["focus-window", "--window-id", id, "--headed"])?;
        let _ = agent(&["--headed", "mouse-click", "--xy", &settings]);
        thread::sleep(Duration::from_millis(300));
        if let Ok(tree) = snapshot(id) {
            if let Some(reference) = find_menu(&tree) {
                let _ = agent(&["click", &reference]);
            }
        }
        thread::sleep(Duration::from_millis(300));
        if find_dialog()?.is_some() { return Ok(()); }
        let _ = agent(&["--headed", "mouse-click", "--xy", &settings]);
        thread::sleep(Duration::from_millis(320));
        let _ = agent(&["--headed", "mouse-click", "--xy", &item_xy]);
        thread::sleep(Duration::from_millis(380));
        if find_dialog()?.is_some() { return Ok(()); }
    }
    Err("BEYOND Projection Zones dialog did not open".into())
}

/// Change Free-form Mesh resolution using BEYOND's *own* reallocator.
    /// Directly changing FNodeCountX/Y corrupts Delphi-owned FGeo: only the
    /// original 1x1 / 3x3 / 5x5 / 9x9 UI presets resize the entire array.
    /// Their actual FGeo dimensions are 2x2 / 3x3 / 5x5 / 9x9.
pub fn set_native_mesh_grid_size<F>(
    zone: u32, size: u32, open_dialog: F
) -> Result<(), String>
where F: FnOnce() -> Result<(), String>,
{
    if ![2, 3, 5, 9].contains(&size) {
        return Err("BEYOND original Mesh supports 2x2, 3x3, 5x5 and 9x9".into());
    }
    let mut window = find_dialog()?;
    if window.is_none() {
        // The existing native Backend command is the primary entry point.
        // Don't require foreground mouse focus when BEYOND itself can show
        // the original Projection Zones dialog.
        let _ = open_dialog();
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(200));
            window = find_dialog()?;
            if window.is_some() { break; }
        }
    }
    if window.is_none() {
        open_projection_zones_ui()?;
        window = find_dialog()?;
    }
    let window = window.ok_or("BEYOND Projection zones window unavailable")?;
    let tree = select_zone(&window, zone)?;
    let correction = named_tab_ref(&tree, "Geometric correction")
        .ok_or("BEYOND Geometric correction tab unavailable")?;
    // The Delphi native tab uses SelectionItemPattern, not InvokePattern.
    agent(&["select", &correction, "Geometric correction"])?;
    let data = agent(&["list-windows"])?;
    let dlg = data.as_array()
        .and_then(|v| v.iter().find(|x| x["id"].as_str() == Some(&window)))
        .ok_or("BEYOND Projection zones window bounds unavailable")?;
    let x = dlg["bounds"]["x"].as_f64().ok_or("Native Zone X unavailable")?;
    let y = dlg["bounds"]["y"].as_f64().ok_or("Native Zone Y unavailable")?;
    let click_at = |dx: i32, dy: i32| -> Result<(), String> {
        let xy = format!("{},{}", x.round() as i32 + dx, y.round() as i32 + dy);
        agent(&["--headed", "mouse-click", "--xy", &xy])?;
        Ok(())
    };
    // These are the existing Build 2030 Free-form Mesh controls relative
    // to the Projection Zones window, not a newly created remote GUI.
    click_at(1488, 302)?;
    thread::sleep(Duration::from_millis(160));
    let preset_x = match size { 2 => 882, 3 => 946, 5 => 1010, 9 => 1074, _ => unreachable!() };
    click_at(preset_x, 364)?;
    // Shrinking the original grid presents a BEYOND Confirm sheet:
    // "Would you like to decrease resolution of Mesh?"
    for _ in 0..9 {
        thread::sleep(Duration::from_millis(140));
        let windows = agent(&["list-windows"])?;
        let confirmation = windows.as_array().and_then(|items| items.iter()
            .find(|w| w["app_name"] == "BEYOND.exe"
                && w["title"] == "Confirm"
                && w["id"].is_string()));
        if let Some(confirm) = confirmation {
            let child = confirm["id"].as_str().ok_or("Confirmation ID missing")?;
            let tree = full_snapshot(child)?;
            let ok = named_ref(&tree, "OK")
                .ok_or("BEYOND Mesh resolution confirmation missing OK")?;
            click(&ok)?;
            break;
        }
    }
    Ok(())
}

fn find_dialog() -> Result<Option<String>, String> {
    let data = agent(&["list-windows"])?;
    Ok(data.as_array().and_then(|windows| windows.iter()
        .find(|w| w["title"].as_str().is_some_and(|name| name.starts_with("Projection zones"))
            && w["app_name"] == "BEYOND.exe")
        .and_then(|w| w["id"].as_str()).map(str::to_owned)))
}

// Save the original BEYOND Projection Zones file, which owns Mesh geometry.
// The separate Workspace Save command does not persist these .bzones settings.
pub fn save_native_zone_file<F>(file: &Path, open_dialog: F) -> Result<(), String>
where F: FnOnce() -> Result<(), String>,
{
    let before = fs::metadata(file)
        .map_err(|e| format!("Cannot access BEYOND Zone file: {e}"))?;
    let mut window = find_dialog()?;
    if window.is_none() {
        let _ = open_dialog();
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(200));
            window = find_dialog()?;
            if window.is_some() { break; }
        }
    }
    if window.is_none() {
        open_projection_zones_ui()?;
        window = find_dialog()?;
    }
    let window = window.ok_or("BEYOND Projection zones window unavailable")?;
    let windows = agent(&["list-windows"])?;
    let zone_window = windows.as_array().and_then(|v| v.iter()
        .find(|w| w["id"] == window))
        .ok_or("Projection zones window bounds unavailable")?;
    let x = zone_window["bounds"]["x"].as_f64()
        .ok_or("Projection zones X unavailable")?;
    let y = zone_window["bounds"]["y"].as_f64()
        .ok_or("Projection zones Y unavailable")?;
    agent(&["focus-window", "--window-id", &window, "--headed"])?;
    let xy = format!("{},{}", x.round() as i32 + 48, y.round() as i32 + 80);
    agent(&["--headed", "mouse-click", "--xy", &xy])?;
    let tree = full_snapshot(&window)?;
    fn native_menu_ref(node: &Value, id: &str) -> Option<String> {
        if node["role"] == "menuitem" && node["native_id"]["value"] == id {
            return node["ref_id"].as_str().map(str::to_owned);
        }
        node["children"].as_array()?.iter().find_map(|n| native_menu_ref(n, id))
    }
    let save = native_menu_ref(&tree, "3471")
        .ok_or("BEYOND Projection zones File > Save unavailable")?;
    click(&save)?;
    let mut dialog = None;
    for _ in 0..15 {
        let all = agent(&["list-windows"])?;
        dialog = all.as_array().and_then(|v| v.iter().find(|w| {
            w["app_name"] == "BEYOND.exe" &&
                matches!(w["title"].as_str(), Some("另存新檔" | "Save As"))
        })).and_then(|w| w["id"].as_str()).map(str::to_owned);
        if dialog.is_some() { break; }
        thread::sleep(Duration::from_millis(130));
    }
    let dialog = dialog.ok_or("BEYOND native Zone Save dialog unavailable")?;
    let tree = full_snapshot(&dialog)?;
    fn text_field(node: &Value, name: &str) -> Option<String> {
        if node["role"] == "textfield" && node["name"].as_str() == Some(name) {
            return node["ref_id"].as_str().map(str::to_owned);
        }
        node["children"].as_array()?.iter().find_map(|n| text_field(n, name))
    }
    let file_field = text_field(&tree, "檔案名稱:")
        .or_else(|| text_field(&tree, "File name:"))
        .ok_or("Zone file name input unavailable")?;
    let full_path = file.to_string_lossy().into_owned();
    agent(&["set-value", &file_field, &full_path])?;
    let button = named_ref(&tree, "存檔(S)")
        .or_else(|| named_ref(&tree, "Save"))
        .ok_or("Zone file Save button unavailable")?;
    click(&button)?;
    // A same-name overwrite may trigger the Windows confirmation dialog.
    for _ in 0..10 {
        let all = agent(&["list-windows"])?;
        if let Some(confirm) = all.as_array().and_then(|v| v.iter().find(|w| {
            matches!(w["title"].as_str(), Some("確認另存新檔" | "Confirm Save As"))
        })) {
            if let Some(id) = confirm["id"].as_str() {
                let tree = full_snapshot(id)?;
                if let Some(yes) = named_ref(&tree, "是(Y)")
                    .or_else(|| named_ref(&tree, "Yes")) {
                    click(&yes)?;
                }
            }
            break;
        }
        if !all.as_array().is_some_and(|v| v.iter().any(|w| w["id"] == dialog)) {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        if let Ok(meta) = fs::metadata(file) {
            if meta.len() > 0 && (meta.len() != before.len() ||
                meta.modified().ok() > before.modified().ok()) {
                let zones = find_dialog()?;
                if let Some(zones) = zones {
                    let tree = snapshot(&zones)?;
                    let ok = named_ref(&tree, "OK")
                        .ok_or("BEYOND Projection zones OK not found")?;
                    click(&ok)?;
                }
                return Ok(());
            }
        }
        thread::sleep(Duration::from_millis(240));
    }
    Err("BEYOND Projection zones file was not saved to disk".into())
}

fn snapshot(window: &str) -> Result<Value, String> {
    Ok(agent(&["snapshot", "--window-id", window, "--skeleton", "--compact", "-i"])?
        ["tree"].clone())
}

fn full_snapshot(window: &str) -> Result<Value, String> {
    Ok(agent(&["snapshot", "--window-id", window, "--compact", "-i"])?["tree"].clone())
}

fn click(reference: &str) -> Result<(), String> {
    // Prefer the native UIA semantic action, which works even when the Bridge
    // is not the focused GUI process. Fall back to headed only when necessary.
    if agent(&["click", reference]).is_ok() {
        return Ok(());
    }
    agent(&["--headed", "click", reference]).map(|_| ())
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
    if window.is_none() {
        open_projection_zones_ui()?;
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
    if window.is_none() {
        open_projection_zones_ui()?;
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

fn select_native_bam_tab(window: &str, tree: &Value) -> Result<(), String> {
    let tab = named_ref(tree, "Beam Attenuation Map")
        .ok_or("Native BEYOND BAM tab unavailable")?;
    if click(&tab).is_ok() { return Ok(()); }
    // Delphi's tab click can be non-actionable from the hidden Bridge.
    // Use the real, visible tab location relative to its native dialog.
    let windows = agent(&["list-windows"])?;
    let dialog = windows.as_array().and_then(|items| items.iter().find(|w|
        w["id"].as_str() == Some(window)
    )).ok_or("Native BAM dialog location unavailable")?;
    let x = dialog["bounds"]["x"].as_f64().ok_or("Native BAM dialog X missing")?;
    let y = dialog["bounds"]["y"].as_f64().ok_or("Native BAM dialog Y missing")?;
    let coordinate = format!("{},{}", (x + 1606.0).round() as i32,
        (y + 246.0).round() as i32);
    agent(&["--headed", "mouse-click", "--xy", &coordinate])?;
    let state = full_snapshot(window)?;
    fn selected(node: &Value) -> bool {
        if node["name"].as_str() == Some("Beam Attenuation Map")
            && node["role"].as_str() == Some("tab") {
            return node["states"].as_array().is_some_and(|states|
                states.iter().any(|v| v.as_str() == Some("selected")));
        }
        node["children"].as_array().is_some_and(|children|
            children.iter().any(selected))
    }
    if !selected(&state) {
        return Err("Native BAM tab was not selected".into());
    }
    Ok(())
}

/// Read BEYOND's original Beam Attenuation Map settings for one Zone.
/// The editor's BAM cells are owner-drawn and not exposed in the UIA tree;
/// these flags are the actual native UI state, not Studio's SDK BAM.
pub fn read_native_bam<F>(zone: u32, open_dialog: F)
    -> Result<(Option<bool>, Option<bool>, Option<bool>, bool), String>
where
    F: FnOnce() -> Result<(), String>,
{
    let mut window = find_dialog()?;
    let opened_here = window.is_none();
    if opened_here {
        open_dialog()?;
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(200));
            window = find_dialog()?;
            if window.is_some() { break; }
        }
    }
    if window.is_none() {
        open_projection_zones_ui()?;
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(200));
            window = find_dialog()?;
            if window.is_some() { break; }
        }
    }
    let window = window.ok_or("BEYOND Projection zones dialog unavailable")?;
    let result = (|| {
        let tree = select_zone(&window, zone)?;
        select_native_bam_tab(&window, &tree)?;
        let tree = full_snapshot(&window)?;
        let selected = |name: &str, role: &str| -> Result<Option<bool>, String> {
            fn find(node: &Value, name: &str, role: &str) -> Option<Option<bool>> {
                if node["name"].as_str() == Some(name) && node["role"].as_str() == Some(role) {
                    let states = node["states"].as_array();
                    let has = |candidate: &str| states.is_some_and(|items|
                        items.iter().any(|item| item.as_str() == Some(candidate)));
                    if role == "radiobutton" { return Some(Some(has("selected"))); }
                    // BEYOND owner-draws these checkboxes: an absent
                    // accessibility "checked" state is NOT proof of "off".
                    return Some(if has("checked") || has("on") {
                        Some(true)
                    } else if has("unchecked") || has("off") {
                        Some(false)
                    } else {
                        None
                    });
                }
                node["children"].as_array()?.iter()
                    .find_map(|child| find(child, name, role))
            }
            find(&tree, name, role).ok_or_else(||
                format!("Native BAM control unavailable: {name}"))
        };
        Ok((
            selected("Enable Beam Attenuation Map for this zone", "checkbox")?,
            selected("Apply BAM to Cursor", "checkbox")?,
            selected("Enable cursor", "checkbox")?,
            selected("BAM after Geometric correction", "radiobutton")?.unwrap_or(false),
        ))
    })();
    if opened_here { cancel_dialog(&window); }
    result
}

// Read BEYOND's actual Zone Geometric Correction mode and selected UGC type.
// This is not the same as Live Control or a derived Studio preview.
pub fn read_native_geometry<F>(
    zone: u32, open_dialog: F
) -> Result<(bool, String), String>
where F: FnOnce() -> Result<(), String>,
{
    let mut window = find_dialog()?;
    let opened_here = window.is_none();
    if opened_here {
        open_dialog()?;
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(200));
            window = find_dialog()?;
            if window.is_some() { break; }
        }
    }
    if window.is_none() {
        open_projection_zones_ui()?;
        for _ in 0..12 {
            thread::sleep(Duration::from_millis(200));
            window = find_dialog()?;
            if window.is_some() { break; }
        }
    }
    let window = window.ok_or("Native Projection Zones window unavailable")?;
    let result = (|| {
        let tree = select_zone(&window, zone)?;
        let tab = named_tab_ref(&tree, "Geometric correction")
            .ok_or("Native Geometric correction tab unavailable")?;
        // On BEYOND's owner-drawn TsTabSheet, UIA Invoke can fail from the
        // Bridge's hidden process. Use the tab's observed live bounds instead
        // of a fixed display coordinate, then inspect its actual radio group.
        let bounds = agent(&["get", &tab, "--property", "bounds"])?;
        let rect = &bounds["value"];
        let x = rect["x"].as_f64().ok_or("Native correction tab X unavailable")?;
        let y = rect["y"].as_f64().ok_or("Native correction tab Y unavailable")?;
        let width = rect["width"].as_f64().ok_or("Native correction tab width unavailable")?;
        let height = rect["height"].as_f64().ok_or("Native correction tab height unavailable")?;
        let center = format!("{},{}", (x + width / 2.0).round() as i32,
            (y + height / 2.0).round() as i32);
        if agent(&["--headed", "mouse-click", "--xy", &center]).is_err() {
            click(&tab)?;
        }
        let tree = full_snapshot(&window)?;
        fn radio(node: &Value, name: &str) -> Option<bool> {
            if node["role"] == "radiobutton" && node["name"].as_str() == Some(name) {
                return Some(node["states"].as_array().is_some_and(|states|
                    states.iter().any(|state| state == "selected")));
            }
            node["children"].as_array()?.iter().find_map(|child| radio(child, name))
        }
        let ugc = radio(&tree, "UGC first")
            .ok_or("Native UGC first state unavailable")?;
        let mesh = radio(&tree, "Free-form Mesh first")
            .ok_or("Native Mesh first state unavailable")?;
        if ugc == mesh {
            return Err("Native UGC/Mesh calculation order is ambiguous".to_owned());
        }
        let correction = [
            "Size", "Position", "Rotation", "Linearity", "Symmetry",
            "Keystone", "Pincushion", "Bow", "Shear",
        ].iter().find(|name| radio(&tree, name) == Some(true))
            .ok_or("Native correction selection unavailable")?;
        Ok((ugc, (*correction).to_owned()))
    })();
    if opened_here { cancel_dialog(&window); }
    result
}
