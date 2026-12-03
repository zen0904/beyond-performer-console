//! Drives BEYOND's own main menu through Win32 (no pixel clicks): finds the
//! BEYOND main window, reads its HMENU tree and posts the same WM_COMMAND a mouse
//! click on a menu item would. Only a short allow-list of items can be run.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuItemInfo {
    pub path: String,
    pub id: u32,
    pub enabled: bool,
}

/// Items are owner-drawn (no caption), so they are named by position. The position of each
/// allowed item is taken from BEYOND's own form definition (mnNewWorkspace, mnOpenWorkspace,
/// mnSaveWorkspace, mnSaveWorkspaceAs ...) and is only used when the menu layout still matches
/// what was verified on BEYOND 5.5 build 2030.
/// (name, position path, expected number of top menus, expected items in that submenu)
pub const ALLOWED: &[(&str, &str, usize, usize)] = &[("File/Save Workspace", "#0/#2", 13, 25)];

fn clean(caption: &str) -> String {
    caption.split('\t').next().unwrap_or("").replace('&', "").trim().to_owned()
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    type BOOL = i32;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetMenu, GetMenuItemCount, GetMenuItemID, GetMenuStringW, GetSubMenu,
        GetWindowTextW, IsWindowVisible, PostMessageW, MF_BYPOSITION, WM_COMMAND,
        GetMenuState, MF_DISABLED, MF_GRAYED,
    };

    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = &mut *(lparam as *mut Vec<(HWND, String)>);
        if IsWindowVisible(hwnd) != 0 {
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if n > 0 {
                out.push((hwnd, String::from_utf16_lossy(&buf[..n as usize])));
            }
        }
        1
    }

    pub fn main_window() -> Result<HWND, String> {
        let mut wins: Vec<(HWND, String)> = Vec::new();
        unsafe { EnumWindows(Some(collect), &mut wins as *mut _ as LPARAM) };
        wins.into_iter()
            .find(|(h, t)| t.starts_with("Lasershow Designer BEYOND") && unsafe { GetMenu(*h) } != std::ptr::null_mut())
            .map(|(h, _)| h)
            .ok_or_else(|| "BEYOND main window with a menu was not found".to_string())
    }

    use windows_sys::Win32::UI::WindowsAndMessaging::{GetMenuItemInfoW, MENUITEMINFOW, MIIM_DATA, MIIM_ID, MIIM_STRING, MIIM_FTYPE, MFT_SEPARATOR};

    fn walk(menu: windows_sys::Win32::UI::WindowsAndMessaging::HMENU, prefix: &str, out: &mut Vec<MenuItemInfo>, depth: u32) {
        if menu.is_null() || depth > 6 { return; }
        let count = unsafe { GetMenuItemCount(menu) };
        for pos in 0..count.max(0) {
            let mut text = [0u16; 256];
            let mut mii: MENUITEMINFOW = unsafe { std::mem::zeroed() };
            mii.cbSize = std::mem::size_of::<MENUITEMINFOW>() as u32;
            mii.fMask = MIIM_ID | MIIM_FTYPE | MIIM_STRING | MIIM_DATA;
            mii.dwTypeData = text.as_mut_ptr();
            mii.cch = (text.len() - 1) as u32;
            let got = unsafe { GetMenuItemInfoW(menu, pos as u32, 1, &mut mii) };
            if got == 0 { continue; }
            if mii.fType & MFT_SEPARATOR != 0 { continue; }
            let cap = clean(&String::from_utf16_lossy(&text[..mii.cch as usize]));
            // Owner-drawn items carry no text; keep a stable positional name and the item data.
            let name = if cap.is_empty() { format!("#{pos}") } else { cap };
            let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            let sub = unsafe { GetSubMenu(menu, pos) };
            if !sub.is_null() {
                walk(sub, &path, out, depth + 1);
            } else {
                let st = unsafe { GetMenuState(menu, pos as u32, MF_BYPOSITION) };
                out.push(MenuItemInfo { path, id: mii.wID, enabled: st != u32::MAX && st & (MF_DISABLED | MF_GRAYED) == 0 });
            }
        }
    }

    pub fn list() -> Result<Vec<MenuItemInfo>, String> {
        let hwnd = main_window()?;
        let menu = unsafe { GetMenu(hwnd) };
        let mut out = Vec::new();
        walk(menu, "", &mut out, 0);
        Ok(out)
    }

    /// Diagnostic: top-level menu count and the top bar captions straight from the HMENU.
    pub fn debug() -> String {
        let Ok(hwnd) = main_window() else { return "no main window".into() };
        let menu = unsafe { GetMenu(hwnd) };
        let count = unsafe { GetMenuItemCount(menu) };
        let mut caps = Vec::new();
        for pos in 0..count.max(0) {
            let mut buf = [0u16; 128];
            let n = unsafe { GetMenuStringW(menu, pos as u32, buf.as_mut_ptr(), buf.len() as i32, MF_BYPOSITION) };
            let sub = unsafe { GetSubMenu(menu, pos) };
            let subn = if sub.is_null() { -1 } else { unsafe { GetMenuItemCount(sub) } };
            caps.push(format!("[{pos}] \"{}\" len={n} sub_items={subn}", String::from_utf16_lossy(&buf[..n.max(0) as usize])));
        }
        format!("hwnd={:?} top_count={count}\n{}", hwnd, caps.join("\n"))
    }

    pub fn run(name: &str) -> Result<u32, String> {
        let (_, pos_path, top_expected, sub_expected) = ALLOWED.iter().find(|a| a.0.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("menu item \"{name}\" is not on the allow-list"))?;
        let hwnd = main_window()?;
        let menu = unsafe { GetMenu(hwnd) };
        let top = unsafe { GetMenuItemCount(menu) };
        if top as usize != *top_expected {
            return Err(format!("BEYOND menu layout changed ({top} top menus, expected {top_expected}); refusing to press by position"));
        }
        let first = pos_path.split('/').next().unwrap_or("#0").trim_start_matches('#').parse::<i32>().unwrap_or(0);
        let sub = unsafe { GetSubMenu(menu, first) };
        let subn = if sub.is_null() { -1 } else { unsafe { GetMenuItemCount(sub) } };
        if subn as usize != *sub_expected {
            return Err(format!("BEYOND submenu layout changed ({subn} items, expected {sub_expected}); refusing to press by position"));
        }
        let items = list()?;
        let get = |p: &str| items.iter().find(|i| i.path == p).cloned();
        let target = get(pos_path).ok_or_else(|| format!("menu position {pos_path} not found"))?;
        // Neighbours confirm we are on Save Workspace: Save Workspace as... (enabled) follows it.
        let next = get("#0/#3").ok_or("neighbour item missing")?;
        if !target.enabled || !next.enabled || next.id != target.id + 1 {
            return Err("menu neighbours do not match Save Workspace / Save Workspace as...; refusing".into());
        }
        if get("#0/#4").is_some() { return Err("expected a separator after Save Workspace as...; layout differs; refusing".into()); }
        let ok = unsafe { PostMessageW(hwnd, WM_COMMAND, target.id as usize, 0) };
        if ok == 0 { return Err("PostMessage to BEYOND failed (is the bridge elevated like BEYOND?)".into()); }
        Ok(target.id)
    }
}

#[cfg(windows)]
pub use imp::{debug, list, run};

#[cfg(not(windows))]
pub fn debug() -> String { "windows only".into() }
#[cfg(not(windows))]
pub fn list() -> Result<Vec<MenuItemInfo>, String> { Err("BEYOND menu control is Windows-only".into()) }
#[cfg(not(windows))]
pub fn run(_path: &str) -> Result<u32, String> { Err("BEYOND menu control is Windows-only".into()) }
