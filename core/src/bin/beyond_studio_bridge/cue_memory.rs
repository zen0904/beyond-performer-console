use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativePointXY {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeRawFrame {
    pub index: u32,
    pub point_count: u32,
    pub byte_length: u32,
    pub format: u32,
    pub first_point: Option<NativePointXY>,
    pub raw_base64: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeRawCue {
    pub workspace: String,
    pub page_name: String,
    pub cue_name: String,
    pub frames: Vec<NativeRawFrame>,
}

#[cfg(not(windows))]
pub fn read_native_raw_cue(_page: u32, _slot: u32) -> Result<NativeRawCue, String> {
    Err("Native Cue memory reader requires the Windows BEYOND process".into())
}

#[cfg(windows)]
mod windows {
    use super::{NativePointXY, NativeRawCue, NativeRawFrame};
    use std::{
        ffi::c_void,
        mem,
        sync::{Mutex, OnceLock},
    };

    #[repr(C)]
    struct MemoryInfo {
        base: *mut c_void,
        allocation_base: *mut c_void,
        allocation_protect: u32,
        region_size: usize,
        state: u32,
        protect: u32,
        kind: u32,
    }

    #[repr(C)]
    struct ProcessEntry {
        size: u32,
        usage: u32,
        pid: u32,
        default_heap: usize,
        module_id: u32,
        threads: u32,
        parent_pid: u32,
        priority: i32,
        flags: u32,
        exe: [u16; 260],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> *mut c_void;
        fn Process32FirstW(handle: *mut c_void, entry: *mut ProcessEntry) -> i32;
        fn Process32NextW(handle: *mut c_void, entry: *mut ProcessEntry) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn VirtualQueryEx(
            process: *mut c_void,
            address: *const c_void,
            info: *mut MemoryInfo,
            size: usize,
        ) -> usize;
        fn ReadProcessMemory(
            process: *mut c_void,
            address: *const c_void,
            target: *mut c_void,
            size: usize,
            bytes_read: *mut usize,
        ) -> i32;
    }

    struct Process(*mut c_void);
    impl Drop for Process {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    fn beyond_pid() -> Result<u32, String> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(2, 0) };
        if snapshot as isize == -1 || snapshot.is_null() {
            return Err("Windows process enumeration failed".into());
        }
        let guard = Process(snapshot);
        let mut entry: ProcessEntry = unsafe { mem::zeroed() };
        entry.size = mem::size_of::<ProcessEntry>() as u32;
        let mut ok = unsafe { Process32FirstW(guard.0, &mut entry) };
        while ok != 0 {
            let n = entry.exe.iter().position(|&c| c == 0).unwrap_or(260);
            if String::from_utf16_lossy(&entry.exe[..n]).eq_ignore_ascii_case("BEYOND.exe") {
                return Ok(entry.pid);
            }
            ok = unsafe { Process32NextW(guard.0, &mut entry) };
        }
        Err("BEYOND.exe is not running".into())
    }

    fn read(process: &Process, address: usize, length: usize) -> Vec<u8> {
        let mut bytes = vec![0u8; length];
        let mut got = 0usize;
        unsafe {
            ReadProcessMemory(
                process.0,
                address as *const c_void,
                bytes.as_mut_ptr() as *mut c_void,
                length,
                &mut got,
            )
        };
        bytes.truncate(got);
        bytes
    }
    fn u64_at(process: &Process, address: usize) -> Option<u64> {
        let data = read(process, address, 8);
        Some(u64::from_le_bytes(data.try_into().ok()?))
    }
    fn u32_at(process: &Process, address: usize) -> Option<u32> {
        let data = read(process, address, 4);
        Some(u32::from_le_bytes(data.try_into().ok()?))
    }
    fn class_name(process: &Process, object: usize) -> Option<String> {
        let vmt = u64_at(process, object)? as usize;
        let name_ptr = u64_at(process, vmt.checked_sub(0x88)?)? as usize;
        let raw = read(process, name_ptr, 50);
        let len = *raw.first()? as usize;
        if len == 0 || len >= raw.len() || len > 45 {
            return None;
        }
        Some(String::from_utf8(raw[1..=len].to_vec()).ok()?)
    }
    fn unicode_field(process: &Process, at: usize) -> String {
        let Some(ptr) = u64_at(process, at) else { return String::new() };
        if ptr == 0 {
            return String::new();
        }
        let n = u32_at(process, (ptr as usize).saturating_sub(4))
            .unwrap_or(0)
            .min(512) as usize;
        let raw = read(process, ptr as usize, n * 2);
        let words = raw
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect::<Vec<_>>();
        String::from_utf16_lossy(&words)
    }

    // BEYOND 5.5.0 Build 2030 TlxWorkspace VMT (Delphi image base 0x400000).
    const WORKSPACE_VMT: u64 = 0x0231_9848;
    static CACHED: OnceLock<Mutex<Option<(u32, usize)>>> = OnceLock::new();

    fn workspace(process: &Process, pid: u32) -> Result<usize, String> {
        let cache = CACHED.get_or_init(|| Mutex::new(None));
        let mut cached = cache.lock().map_err(|e| e.to_string())?;
        if let Some((saved_pid, address)) = *cached {
            if saved_pid == pid
                && u64_at(process, address) == Some(WORKSPACE_VMT)
                && (1..=256).contains(&u32_at(process, address + 0xc1).unwrap_or(0))
            {
                return Ok(address);
            }
        }
        let mut address = 0x10000usize;
        let needle = WORKSPACE_VMT.to_le_bytes();
        let mut best = None::<(u32, usize)>;
        while address < 0x7fff_0000_0000 {
            let mut info: MemoryInfo = unsafe { mem::zeroed() };
            if unsafe {
                VirtualQueryEx(
                    process.0,
                    address as *const c_void,
                    &mut info,
                    mem::size_of::<MemoryInfo>(),
                )
            } == 0
            {
                break;
            }
            let base = info.base as usize;
            let next = base.saturating_add(info.region_size);
            if next <= address {
                break;
            }
            address = next;
            if info.state != 0x1000 || info.protect & 0x101 != 0 || info.protect & 0x08 != 0 {
                continue;
            }
            let mut offset = 0usize;
            while offset < info.region_size {
                let size = (2 * 1024 * 1024).min(info.region_size - offset);
                let block = read(process, base + offset, size);
                for i in (0..block.len().saturating_sub(7)).step_by(8) {
                    if block[i..i + 8] != needle {
                        continue;
                    }
                    let candidate = base + offset + i;
                    let Some(count) = u32_at(process, candidate + 0xc1) else {
                        continue;
                    };
                    if count == 0 || count > 256 {
                        continue;
                    }
                    let first_page = u64_at(process, candidate + 0xc5).unwrap_or(0) as usize;
                    if class_name(process, first_page).as_deref() != Some("TlxPage") {
                        continue;
                    }
                    if best.is_none_or(|(n, _)| count > n) {
                        best = Some((count, candidate));
                    }
                }
                offset += size;
            }
        }
        let (_, pointer) = best.ok_or("BEYOND 5.5 native Workspace not found")?;
        *cached = Some((pid, pointer));
        Ok(pointer)
    }

    pub fn read_native_raw_cue(page: u32, slot: u32) -> Result<NativeRawCue, String> {
        let pid = beyond_pid()?;
        let handle = unsafe { OpenProcess(0x0410, 0, pid) };
        if handle.is_null() {
            return Err("Cannot read BEYOND native process memory".into());
        }
        let process = Process(handle);
        let root = workspace(&process, pid)?;
        let page_count = u32_at(&process, root + 0xc1).unwrap_or(0);
        if page == 0 || page > page_count || slot == 0 || slot > 256 {
            return Err("Invalid native Cue page/slot".into());
        }
        let page_ptr = u64_at(&process, root + 0xc5 + (page - 1) as usize * 8)
            .ok_or("Missing native Page pointer")? as usize;
        if class_name(&process, page_ptr).as_deref() != Some("TlxPage") {
            return Err("Invalid BEYOND Page class".into());
        }
        let cue_ptr = u64_at(&process, page_ptr + 0xdd + (slot - 1) as usize * 8)
            .ok_or("Missing native Cue pointer")? as usize;
        if class_name(&process, cue_ptr).as_deref() != Some("TlxCue") {
            return Err("Cue not present".into());
        }
        let image = u64_at(&process, cue_ptr + 0x115)
            .ok_or("Missing Cue Image pointer")? as usize;
        if class_name(&process, image).as_deref() != Some("TBoxList") {
            return Err("Cue is not a native Frame Image".into());
        }
        let frame_count = u32_at(&process, image + 0xc8).unwrap_or(0);
        if frame_count > 10000 {
            return Err("Native Frame list corrupted".into());
        }
        let list = u64_at(&process, image + 0xc0).ok_or("Frame list unavailable")? as usize;
        let mut frames = Vec::with_capacity(frame_count as usize);
        for i in 0..frame_count {
            let frame = u64_at(&process, list + i as usize * 8)
                .ok_or("Frame pointer missing")? as usize;
            if class_name(&process, frame).as_deref() != Some("TBoxEx") {
                return Err(format!("Native Frame {} is not TBoxEx", i + 1));
            }
            let points = u32_at(&process, frame + 0xd0).ok_or("FCount missing")?;
            let length = u32_at(&process, frame + 0xd4).ok_or("FSize missing")?;
            let format = u32_at(&process, frame + 0xd8).ok_or("FFormat missing")?;
            let data = u64_at(&process, frame + 0xc8).ok_or("FData missing")? as usize;
            if length > 64 * 1024 * 1024 {
                return Err("Frame data size invalid".into());
            }
            let bytes = read(&process, data, length as usize);
            if bytes.len() != length as usize {
                return Err("Incomplete native Frame read".into());
            }
            // The leading absolute XY pair of Pangolin format 0x65 has been
            // matched against BEYOND's Advanced Frame Editor for four frames.
            // The remaining point deltas and color flags are not decoded yet.
            let first_point = if format == 0x65
                && bytes.len() >= 7
                && bytes[..3] == [0x71, 0x19, 0x3f]
            {
                let x = i16::from_le_bytes([bytes[3], bytes[4]]) as f64 / 4.096;
                let y = i16::from_le_bytes([bytes[5], bytes[6]]) as f64 / 4.096;
                Some(NativePointXY { x, y })
            } else {
                None
            };
            frames.push(NativeRawFrame {
                index: i + 1,
                point_count: points,
                byte_length: length,
                format,
                first_point,
                raw_base64: crate::cue_mobo::encode_base64(&bytes),
            });
        }
        Ok(NativeRawCue {
            workspace: unicode_field(&process, root + 0x8d6),
            page_name: unicode_field(&process, page_ptr + 0xc0),
            cue_name: unicode_field(&process, cue_ptr + 0xc8),
            frames,
        })
    }
}

#[cfg(windows)]
pub use windows::read_native_raw_cue;
