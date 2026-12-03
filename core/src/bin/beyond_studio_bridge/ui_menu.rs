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
pub const ALLOWED: &[(&str, &str, usize, usize)] = &[
    ("File/Save Workspace", "#0/#2", 13, 25),
    // Edit menu (37 items): #0 Copy cue, #1 Copy cue content only, #2 Paste cue, #3 Paste into all selected cues.
    ("Edit/Copy cue", "#1/#0", 13, 37),
    ("Edit/Paste cue", "#1/#2", 13, 37),
];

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
        GetMenuState, MF_DISABLED, MF_GRAYED, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_INITMENUPOPUP,
        GetClassNameW, GetWindowThreadProcessId, WM_CLOSE,
    };

    struct Dlg { pid: u32, title: String, found: Vec<HWND> }
    unsafe extern "system" fn find_dialogs(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let d = &mut *(lparam as *mut Dlg);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == d.pid && IsWindowVisible(hwnd) != 0 {
            let mut c = [0u16; 64];
            let cn = GetClassNameW(hwnd, c.as_mut_ptr(), 64);
            let mut t = [0u16; 256];
            let tn = GetWindowTextW(hwnd, t.as_mut_ptr(), 256);
            if cn > 0 && tn > 0 && String::from_utf16_lossy(&c[..cn as usize]) == "#32770"
                && String::from_utf16_lossy(&t[..tn as usize]) == d.title {
                d.found.push(hwnd);
            }
        }
        1
    }

    /// Close (Cancel) BEYOND message boxes with this exact title. Returns how many were closed.
    pub fn close_dialogs(title: &str) -> Result<usize, String> {
        let main = main_window()?;
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(main, &mut pid) };
        let mut d = Dlg { pid, title: title.to_owned(), found: Vec::new() };
        unsafe { EnumWindows(Some(find_dialogs), &mut d as *mut _ as LPARAM) };
        for h in &d.found { unsafe { PostMessageW(*h, WM_CLOSE, 0, 0) }; }
        Ok(d.found.len())
    }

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
        // BEYOND refreshes enabled/disabled state of menu items only when a menu is about to be
        // shown (OnPopup). Send the same notification Windows sends, so states match the
        // currently focused Cue instead of whatever they were the last time a menu was opened.
        let mut res: usize = 0;
        unsafe {
            SendMessageTimeoutW(hwnd, WM_INITMENUPOPUP, sub as usize, first as isize, SMTO_ABORTIFHUNG, 3000, &mut res);
        }
        let items = list()?;
        let get = |p: &str| items.iter().find(|i| i.path == p).cloned();
        let target = get(pos_path).ok_or_else(|| format!("menu position {pos_path} not found"))?;
        if !target.enabled { return Err(format!("\"{name}\" is disabled right now (nothing to {})", if name.contains("Paste") { "paste" } else { "do" })); }
        let (menu_no, item_no) = {
            let mut it = pos_path.split('/').map(|x| x.trim_start_matches('#').parse::<i32>().unwrap_or(-1));
            (it.next().unwrap_or(-1), it.next().unwrap_or(-1))
        };
        // Neighbour ids are consecutive in BEYOND's menu; confirm we are standing on the right group.
        let nid = |off: i32| get(&format!("#{menu_no}/#{}", item_no + off)).map(|i| i.id as i64 - target.id as i64);
        let ok_layout = match name {
            "File/Save Workspace" => nid(1) == Some(1) && get("#0/#4").is_none(),
            "Edit/Copy cue" => nid(1) == Some(1) && nid(2) == Some(2) && nid(3) == Some(3),
            "Edit/Paste cue" => nid(-2) == Some(-2) && nid(-1) == Some(-1) && nid(1) == Some(1),
            _ => false,
        };
        if !ok_layout { return Err(format!("menu neighbours do not match \"{name}\"; refusing")); }
        let ok = unsafe { PostMessageW(hwnd, WM_COMMAND, target.id as usize, 0) };
        if ok == 0 { return Err("PostMessage to BEYOND failed (is the bridge elevated like BEYOND?)".into()); }
        Ok(target.id)
    }
}

#[cfg(windows)]
pub use imp::{close_dialogs, debug, list, run};

#[cfg(not(windows))]
pub fn close_dialogs(_t: &str) -> Result<usize, String> { Err("Windows only".into()) }
#[cfg(not(windows))]
pub fn debug() -> String { "windows only".into() }
#[cfg(not(windows))]
pub fn list() -> Result<Vec<MenuItemInfo>, String> { Err("BEYOND menu control is Windows-only".into()) }
#[cfg(not(windows))]
pub fn run(_path: &str) -> Result<u32, String> { Err("BEYOND menu control is Windows-only".into()) }
