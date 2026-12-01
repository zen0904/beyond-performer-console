use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativePointEdit {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
    pub r: Option<u8>,
    pub g: Option<u8>,
    pub b: Option<u8>,
    pub blanked: Option<bool>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativePointXY {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativePoint {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub blanked: bool,
}

fn decode_pangolin_0x65(data: &[u8], count: u32) -> Result<Vec<NativePoint>, String> {
    if data.len() < 13 || data[..3] != [0x71, 0x19, 0x3f] {
        return Err("0x65 Frame header not recognized".into());
    }
    let mut pos = 3usize;
    let take_i16 = |pos: &mut usize| -> Result<i16, String> {
        if *pos + 2 > data.len() {
            return Err("Native point coordinate truncated".into());
        }
        let value = i16::from_le_bytes([data[*pos], data[*pos + 1]]);
        *pos += 2;
        Ok(value)
    };
    let mut x = take_i16(&mut pos)?;
    let mut y = take_i16(&mut pos)?;
    let mut z = take_i16(&mut pos)?;
    let mut color = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) & 0x00ff_ffff;
    pos += 4;
    let mut points = Vec::with_capacity(count as usize);
    for _ in 0..count {
        if pos >= data.len() {
            return Err("Native Frame point stream truncated".into());
        }
        let mask = data[pos];
        pos += 1;
        if mask & 0xf0 != 0 {
            return Err(format!("Unsupported 0x65 point mask 0x{mask:02x}"));
        }
        if mask & 1 != 0 { x = take_i16(&mut pos)?; }
        if mask & 2 != 0 { y = take_i16(&mut pos)?; }
        if mask & 4 != 0 { z = take_i16(&mut pos)?; }
        if mask & 8 != 0 {
            if pos + 3 > data.len() {
                return Err("Native Frame RGB data truncated".into());
            }
            color = u32::from(data[pos])
                | (u32::from(data[pos + 1]) << 8)
                | (u32::from(data[pos + 2]) << 16);
            pos += 3;
        }
        points.push(NativePoint {
            x: f64::from(x) / 4.096,
            y: f64::from(y) / 4.096,
            z: f64::from(z) / 4.096,
            r: (color & 0xff) as u8,
            g: ((color >> 8) & 0xff) as u8,
            b: ((color >> 16) & 0xff) as u8,
            blanked: color == 0,
        });
    }
    Ok(points)
}

fn encode_pangolin_0x65(
    points: &[NativePoint],
    original: &[u8],
) -> Result<Vec<u8>, String> {
    if points.is_empty() || original.len() < 14 {
        return Err("Empty native Pangolin Frame".into());
    }
    let integer = |value: f64| -> Result<i16, String> {
        let native = (value * 4.096).round();
        if !native.is_finite() || native < f64::from(i16::MIN) || native > f64::from(i16::MAX) {
            return Err("Frame coordinate is outside native signed 16-bit XY/Z".into());
        }
        Ok(native as i16)
    };
    let coordinates = |point: &NativePoint| -> Result<(i16, i16, i16, u32), String> {
        Ok((
            integer(point.x)?,
            integer(point.y)?,
            integer(point.z)?,
            if point.blanked {
                0
            } else {
                u32::from(point.r)
                    | (u32::from(point.g) << 8)
                    | (u32::from(point.b) << 16)
            },
        ))
    };
    let first = coordinates(&points[0])?;
    let mut output = Vec::with_capacity(original.len());
    output.extend_from_slice(&original[..3]);
    output.extend_from_slice(&first.0.to_le_bytes());
    output.extend_from_slice(&first.1.to_le_bytes());
    output.extend_from_slice(&first.2.to_le_bytes());
    output.extend_from_slice(&(first.3 | (u32::from(original[12]) << 24)).to_le_bytes());
    let mut previous = first;
    for point in points {
        let current = coordinates(point)?;
        let mask = u8::from(current.0 != previous.0)
            | (u8::from(current.1 != previous.1) << 1)
            | (u8::from(current.2 != previous.2) << 2)
            | (u8::from(current.3 != previous.3) << 3);
        output.push(mask);
        if mask & 1 != 0 {
            output.extend_from_slice(&current.0.to_le_bytes());
        }
        if mask & 2 != 0 {
            output.extend_from_slice(&current.1.to_le_bytes());
        }
        if mask & 4 != 0 {
            output.extend_from_slice(&current.2.to_le_bytes());
        }
        if mask & 8 != 0 {
            output.extend_from_slice(&[
                current.3 as u8,
                (current.3 >> 8) as u8,
                (current.3 >> 16) as u8,
            ]);
        }
        previous = current;
    }
    output.extend_from_slice(&original[original.len() - 1..]);
    Ok(output)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeRawFrame {
    pub index: u32,
    pub point_count: u32,
    pub byte_length: u32,
    pub format: u32,
    pub first_point: Option<NativePointXY>,
    pub points: Vec<NativePoint>,
    pub raw_base64: String,
}

/// BEYOND 5.5 native Free-form Mesh grid, in original XY units (±32767).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMeshPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeZoneMeshGrid {
    pub cols: u32,
    pub rows: u32,
    pub points: Vec<NativeMeshPoint>,
}

/// Batch edits for one BEYOND original Free-form Mesh line or row.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMeshEdit {
    pub col: u32,
    pub row: u32,
    pub x: f32,
    pub y: f32,
}

/// Live BEYOND 5.5 TlxPlayer (not Timeline) positions read directly from the
/// running native player instances. Page and slot are one-based.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCuePlayhead {
    pub page: u32,
    pub slot: u32,
    pub time_ms: u32,
    pub beat_position: f64,
}

#[cfg(not(windows))]
pub fn read_native_cue_playheads() -> Result<Vec<NativeCuePlayhead>, String> {
    Ok(Vec::new())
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
pub fn read_native_zone_mesh(_zone: u32) -> Result<NativeZoneMeshGrid, String> {
    Err("Original BEYOND Mesh memory requires Windows".into())
}
#[cfg(not(windows))]
pub fn set_native_zone_mesh_node(_zone: u32, _col: u32, _row: u32,
    _x: f32, _y: f32) -> Result<NativeZoneMeshGrid, String> {
    Err("Original BEYOND Mesh editing requires Windows".into())
}


#[cfg(not(windows))]
pub fn set_native_zone_mesh_nodes(
    _zone: u32,
    _edits: Vec<NativeMeshEdit>,
) -> Result<NativeZoneMeshGrid, String> {
    Err("Original BEYOND Mesh editing requires Windows".into())
}

#[cfg(not(windows))]
pub fn read_native_raw_cue(_page: u32, _slot: u32) -> Result<NativeRawCue, String> {
    Err("Native Cue memory reader requires the Windows BEYOND process".into())
}

#[cfg(not(windows))]
pub fn set_native_cue_point(
    _page: u32, _slot: u32, _frame: u32, _point: u32, _edit: NativePointEdit
) -> Result<(), String> {
    Err("Native Cue point editing requires Windows BEYOND".into())
}

#[cfg(not(windows))]
pub fn replace_native_cue_frame(
    _page: u32, _slot: u32, _frame: u32, _points: Vec<NativePoint>,
) -> Result<(), String> {
    Err("Native Cue Frame replacement requires Windows BEYOND".into())
}

#[cfg(not(windows))]
pub fn insert_native_cue_point(_page: u32, _slot: u32, _frame: u32, _point: u32) -> Result<(), String> {
    Err("Native Cue point editing requires Windows BEYOND".into())
}

#[cfg(not(windows))]
pub fn delete_native_cue_point(_page: u32, _slot: u32, _frame: u32, _point: u32) -> Result<(), String> {
    Err("Native Cue point editing requires Windows BEYOND".into())
}

#[cfg(not(windows))]
pub fn save_native_workspace() -> Result<(String, u64), String> {
    Err("BEYOND native Workspace save requires Windows".into())
}

#[cfg(windows)]
mod windows {
    use super::{
        decode_pangolin_0x65, encode_pangolin_0x65, NativePoint, NativePointEdit, NativePointXY,
        NativeRawCue, NativeRawFrame, NativeZoneMeshGrid, NativeMeshPoint,
        NativeMeshEdit, NativeCuePlayhead,
    };
    use std::{
        ffi::{c_void, OsString},
        fs,
        os::windows::ffi::OsStringExt,
        mem,
        path::PathBuf,
        process::Command,
        sync::{Mutex, OnceLock},
        thread,
        time::{Duration, Instant},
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
        fn QueryFullProcessImageNameW(process: *mut c_void, flags: u32, path: *mut u16, size: *mut u32) -> i32;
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
        fn WriteProcessMemory(
            process: *mut c_void,
            address: *mut c_void,
            source: *const c_void,
            size: usize,
            bytes_written: *mut usize,
        ) -> i32;
        fn VirtualAllocEx(
            process: *mut c_void,
            address: *mut c_void,
            size: usize,
            alloc_type: u32,
            protect: u32,
        ) -> *mut c_void;
        fn VirtualFreeEx(
            process: *mut c_void,
            address: *mut c_void,
            size: usize,
            free_type: u32,
        ) -> i32;
        fn CreateRemoteThread(
            process: *mut c_void,
            attributes: *mut c_void,
            stack_size: usize,
            entry: *const c_void,
            parameter: *mut c_void,
            flags: u32,
            thread_id: *mut u32,
        ) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, timeout_ms: u32) -> u32;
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
    fn write(process: &Process, address: usize, bytes: &[u8]) -> Result<(), String> {
        let mut written = 0;
        let result = unsafe {
            WriteProcessMemory(
                process.0,
                address as *mut c_void,
                bytes.as_ptr() as *const c_void,
                bytes.len(),
                &mut written,
            )
        };
        if result == 0 || written != bytes.len() {
            return Err("Windows failed to update the BEYOND Frame memory".into());
        }
        Ok(())
    }
    /// Expand a TBoxEx buffer through BEYOND's own Delphi ReallocMem.
    ///
    /// BEYOND Build 2030 System.ReallocMem lives at 0x409630 and takes
    /// (pointer-to-pointer in RCX, new byte size in RDX). The small remote
    /// thread only invokes that in-process allocator; VirtualAllocEx is used
    /// exclusively for a short-lived call trampoline, never for FData.
    fn native_realloc_frame(process: &Process, frame: usize, new_len: usize)
        -> Result<usize, String>
    {
        if read(process, 0x409630, 9)
            != [0x56, 0x53, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xcb]
        {
            return Err("BEYOND Delphi ReallocMem does not match Build 2030".into());
        }
        // Windows x64 LPTHREAD_START_ROUTINE(param):
        // preserve RBX, supply shadow space, call @ReallocMem(&FData, size),
        // return the Delphi-owned allocation address in the result record.
        let code: &[u8] = &[
            0x53,                               // push rbx
            0x48, 0x83, 0xec, 0x20,             // sub rsp, 32
            0x48, 0x89, 0xcb,                   // mov rbx, rcx
            0x48, 0x8b, 0x0b,                   // mov rcx, [rbx]
            0x48, 0x81, 0xc1, 0xc8, 0, 0, 0,  // add rcx, 0xc8
            0x48, 0x8b, 0x53, 0x08,             // mov rdx, [rbx+8]
            0x48, 0xb8, 0x30, 0x96, 0x40, 0, 0, 0, 0, 0,
            0xff, 0xd0,                         // call 0x409630
            0x48, 0x89, 0x43, 0x10,             // mov [rbx+16], rax
            0x31, 0xc0,                         // xor eax, eax
            0x48, 0x83, 0xc4, 0x20,             // add rsp, 32
            0x5b, 0xc3,                         // pop rbx; ret
        ];
        const PARAM_OFFSET: usize = 0x80;
        let region = unsafe {
            VirtualAllocEx(process.0, std::ptr::null_mut(), 0x100, 0x3000, 0x40)
        };
        if region.is_null() {
            return Err("Cannot allocate native ReallocMem call context".into());
        }
        let result = (|| {
            let address = region as usize;
            write(process, address, code)?;
            let mut params = [0u8; 24];
            params[..8].copy_from_slice(&(frame as u64).to_le_bytes());
            params[8..16].copy_from_slice(&(new_len as u64).to_le_bytes());
            write(process, address + PARAM_OFFSET, &params)?;

            let mut tid = 0u32;
            let thread = unsafe {
                CreateRemoteThread(
                    process.0,
                    std::ptr::null_mut(),
                    0,
                    region as *const c_void,
                    (address + PARAM_OFFSET) as *mut c_void,
                    0,
                    &mut tid,
                )
            };
            if thread.is_null() {
                return Err("Cannot invoke BEYOND native allocator".into());
            }
            let handle = Process(thread);
            let wait = unsafe { WaitForSingleObject(handle.0, 10000) };
            if wait != 0 {
                // The call context must not be freed while its code is
                // possibly still executing in the target process.
                // Closing a thread handle does not stop the thread. Keep
                // its still-running code allocation intact.
                return Err(format!("BEYOND native allocator did not complete (wait={wait})"));
            }
            let bytes = read(process, address + PARAM_OFFSET + 16, 8);
            let ptr = usize::try_from(
                u64::from_le_bytes(bytes.try_into()
                    .map_err(|_| "BEYOND native allocator returned no pointer")?)
            ).map_err(|_| "Invalid BEYOND native allocation pointer")?;
            if ptr == 0 || u64_at(process, frame + 0xc8) != Some(ptr as u64) {
                return Err("BEYOND native allocator did not replace FData".into());
            }
            Ok(ptr)
        })();
        // On a running-thread timeout, the remote code is still live.
        if !matches!(&result, Err(e) if e.contains("did not complete")) {
            unsafe { VirtualFreeEx(process.0, region, 0, 0x8000) };
        }
        result
    }

    // BEYOND 5.5 Build 2030 native Delphi TlxPlayer VMT.
    // Full runtime object comparison against the real Cue 42/4 established:
    // +0xf8   u32 = 1 while a Cue is playing, zero on release
    // +0x11c  high16 = zero-based Page, low16 = zero-based Slot
    // +0x120  f64 native Cue elapsed seconds
    // +0x128  f64 native beat position (2 beats/second at Master.BPM=120)
    // These are live Grid Cue Player clocks, NOT TimelineGetPos.
    const PLAYER_VMT: u64 = 0x0232_0130;
    static CACHED_CUE_PLAYERS: OnceLock<Mutex<Option<(u32, Vec<usize>)>>> = OnceLock::new();

    fn native_cue_player_addresses(process: &Process, pid: u32) -> Result<Vec<usize>, String> {
        let cache = CACHED_CUE_PLAYERS.get_or_init(|| Mutex::new(None));
        let mut cached = cache.lock().map_err(|e| e.to_string())?;
        if let Some((cached_pid, addresses)) = cached.as_ref() {
            // Read only ~1KB on each 8fps batch. Scan the full BEYOND heap
            // once per PID, never on every animation frame.
            if *cached_pid == pid && addresses.len() >= 1
                && addresses.iter().take(5).all(|&address|
                    u64_at(process, address) == Some(PLAYER_VMT))
            {
                return Ok(addresses.clone());
            }
        }
        let needle = PLAYER_VMT.to_le_bytes();
        let mut addresses = Vec::new();
        let mut at = 0x10000usize;
        while at < 0x7fff_0000_0000 {
            let mut region: MemoryInfo = unsafe { mem::zeroed() };
            if unsafe { VirtualQueryEx(process.0, at as *const c_void,
                &mut region, mem::size_of::<MemoryInfo>()) } == 0 { break; }
            let base = region.base as usize;
            let next = base.saturating_add(region.region_size);
            if next <= at { break; }
            at = next;
            if region.state != 0x1000 || region.kind != 0x20000
                || region.protect & 0x101 != 0 || region.protect & 0x08 != 0
            {
                continue;
            }
            let mut offset = 0;
            while offset < region.region_size {
                let size = (1024 * 1024).min(region.region_size - offset);
                let bytes = read(process, base + offset, size);
                for (i, candidate) in bytes.chunks_exact(8).enumerate() {
                    if candidate == needle {
                        addresses.push(base + offset + i * 8);
                    }
                }
                offset += size;
            }
        }
        if addresses.is_empty() {
            return Err("BEYOND native TlxPlayer instances not found".into());
        }
        addresses.sort_unstable();
        addresses.dedup();
        *cached = Some((pid, addresses.clone()));
        Ok(addresses)
    }

    pub fn read_native_cue_playheads() -> Result<Vec<NativeCuePlayhead>, String> {
        let pid = beyond_pid()?;
        let handle = unsafe { OpenProcess(0x0410, 0, pid) };
        if handle.is_null() {
            return Err("Cannot read native BEYOND Cue Player memory".into());
        }
        let process = Process(handle);
        let addresses = native_cue_player_addresses(&process, pid)?;
        let mut result = Vec::new();
        for address in addresses {
            // This buffer covers all identified native Player fields atomically
            // as one ReadProcessMemory request per instance.
            let bytes = read(&process, address, 0x130);
            if bytes.len() != 0x130
                || bytes[..8] != PLAYER_VMT.to_le_bytes()
            { continue; }
            let active = u32::from_le_bytes(bytes[0xf8..0xfc].try_into().unwrap());
            let id = u32::from_le_bytes(bytes[0x11c..0x120].try_into().unwrap());
            if active != 1 || id == u32::MAX { continue; }
            let seconds = f64::from_le_bytes(bytes[0x120..0x128].try_into().unwrap());
            let beat_position = f64::from_le_bytes(bytes[0x128..0x130].try_into().unwrap());
            if !seconds.is_finite() || seconds < 0.0 || seconds > 2_000_000.0
                || !beat_position.is_finite() { continue; }
            let page = (id >> 16) + 1;
            let slot = (id & 0xffff) + 1;
            if page == 0 || page > 100_000 || slot == 0 || slot > 256 { continue; }
            result.push(NativeCuePlayhead {
                page, slot, time_ms: (seconds * 1000.0).round() as u32,
                beat_position,
            });
        }
        Ok(result)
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

    // BEYOND 5.5 Build 2030 Delphi RTTI VMTs, original executable base 0x400000.
    // The active TlxZoneList owns the ordered 1-based native Zone instances.
    const ZONE_LIST_VMT: u64 = 0x023c_fe68;
    const ZONE_VMT: u64 = 0x023c_d090;
    const MESH_VMT: u64 = 0x013e_1710;
    static CACHED_ZONE_LIST: OnceLock<Mutex<Option<(u32, usize)>>> = OnceLock::new();

    fn valid_zone_list(process: &Process, address: usize) -> Option<u32> {
        if u64_at(process, address)? != ZONE_LIST_VMT {
            return None;
        }
        // TlxZoneList.FList (TList) and Count: validated against the real
        // running BEYOND instance with two separate Zones on 2026-12-01.
        let list = u64_at(process, address + 0xc0)? as usize;
        let count = u32_at(process, address + 0xc8)?;
        if count == 0 || count > 256 || list < 0x10000 {
            return None;
        }
        for index in 0..count {
            let zone = u64_at(process, list + index as usize * 8)? as usize;
            if u64_at(process, zone)? != ZONE_VMT {
                return None;
            }
            let mesh = u64_at(process, zone + 0x10c)? as usize;
            if u64_at(process, mesh)? != MESH_VMT {
                return None;
            }
        }
        Some(count)
    }

    fn native_zone_list(process: &Process, pid: u32) -> Result<usize, String> {
        let cache = CACHED_ZONE_LIST.get_or_init(|| Mutex::new(None));
        let mut cached = cache.lock().map_err(|e| e.to_string())?;
        if let Some((saved_pid, address)) = *cached {
            if saved_pid == pid && valid_zone_list(process, address).is_some() {
                return Ok(address);
            }
        }
        let mut address = 0x10000usize;
        let needle = ZONE_LIST_VMT.to_le_bytes();
        let mut best: Option<(u32, usize)> = None;
        while address < 0x7fff_0000_0000 {
            let mut info: MemoryInfo = unsafe { mem::zeroed() };
            if unsafe {
                VirtualQueryEx(process.0, address as *const c_void, &mut info,
                    mem::size_of::<MemoryInfo>())
            } == 0 { break; }
            let base = info.base as usize;
            let next = base.saturating_add(info.region_size);
            if next <= address { break; }
            address = next;
            // Heap instances only. Ignore VMT constants embedded in the
            // executable image itself; all access is strictly read-only.
            if info.state != 0x1000 || info.kind != 0x20000
                || info.protect & 0x101 != 0 || info.protect & 0x08 != 0
            { continue; }
            let mut offset = 0usize;
            while offset < info.region_size {
                let size = (2 * 1024 * 1024).min(info.region_size - offset);
                let block = read(process, base + offset, size);
                for i in (0..block.len().saturating_sub(7)).step_by(8) {
                    if block[i..i + 8] == needle {
                        let candidate = base + offset + i;
                        if let Some(count) = valid_zone_list(process, candidate) {
                            if best.is_none_or(|(n, _)| count > n) {
                                best = Some((count, candidate));
                            }
                        }
                    }
                }
                offset += size;
            }
        }
        let (_, pointer) = best.ok_or("BEYOND native ZoneList not found")?;
        *cached = Some((pid, pointer));
        Ok(pointer)
    }

    pub fn read_native_zone_mesh(zone: u32) -> Result<NativeZoneMeshGrid, String> {
        let pid = beyond_pid()?;
        let h = unsafe { OpenProcess(0x0410, 0, pid) };
        if h.is_null() { return Err("Cannot access BEYOND native Mesh memory".into()); }
        let process = Process(h);
        let root = native_zone_list(&process, pid)?;
        let count = valid_zone_list(&process, root)
            .ok_or("BEYOND active ZoneList changed during read")?;
        if zone == 0 || zone > count {
            return Err("Native Mesh Zone index outside active ZoneList".into());
        }
        let list = u64_at(&process, root + 0xc0)
            .ok_or("Missing original BEYOND ZoneList pointer")? as usize;
        let zone_obj = u64_at(&process, list + (zone - 1) as usize * 8)
            .ok_or("Missing original Zone pointer")? as usize;
        if u64_at(&process, zone_obj) != Some(ZONE_VMT) {
            return Err("Original BEYOND Zone class changed".into());
        }
        let mesh = u64_at(&process, zone_obj + 0x10c)
            .ok_or("Original Mesh object missing")? as usize;
        if u64_at(&process, mesh) != Some(MESH_VMT) {
            return Err("Original Free-form Mesh class changed".into());
        }
        // TlxFreeFormMeshGeo.FNodeCountX/Y and Delphi dynamic array FGeo.
        let cols = u32_at(&process, mesh + 0xd7).ok_or("Mesh column count missing")?;
        let rows = u32_at(&process, mesh + 0xdb).ok_or("Mesh row count missing")?;
        if !(2..=65).contains(&cols) || !(2..=65).contains(&rows) {
            return Err("Original Mesh dimensions invalid".into());
        }
        let n = cols as usize * rows as usize;
        let data = u64_at(&process, mesh + 0x84e8)
            .ok_or("Original Mesh points pointer missing")? as usize;
        let length = u64_at(&process, data.saturating_sub(8))
            .ok_or("Original Delphi Mesh point array length missing")? as usize;
        if data < 0x10000 || length < n {
            return Err("Original Delphi Mesh array is incomplete".into());
        }
        let raw = read(&process, data, n * 8);
        if raw.len() != n * 8 { return Err("Could not read full native Mesh array".into()); }
        let mut points = Vec::with_capacity(n);
        for xy in raw.chunks_exact(8) {
            let x = f32::from_le_bytes(xy[0..4].try_into().unwrap());
            let y = f32::from_le_bytes(xy[4..8].try_into().unwrap());
            if !x.is_finite() || !y.is_finite() {
                return Err("Native Mesh point is non-finite".into());
            }
            points.push(NativeMeshPoint { x, y });
        }
        Ok(NativeZoneMeshGrid { cols, rows, points })
    }

    /// Write one original Free-form Mesh FGeo node, then read the authoritative
    /// native array back. The existing PangoScript SetZoneMeshPointPos command
    /// ACKs without changing FGeo on BEYOND 5.5 Build 2030.
    pub fn set_native_zone_mesh_node(
        zone: u32,
        col: u32,
        row: u32,
        x: f32,
        y: f32,
    ) -> Result<NativeZoneMeshGrid, String> {
        set_native_zone_mesh_nodes(zone, vec![NativeMeshEdit { col, row, x, y }])
    }

    pub fn set_native_zone_mesh_nodes(
        zone: u32,
        edits: Vec<NativeMeshEdit>,
    ) -> Result<NativeZoneMeshGrid, String> {
        if edits.is_empty() {
            return read_native_zone_mesh(zone);
        }
        if edits
            .iter()
            .any(|edit| !edit.x.is_finite() || !edit.y.is_finite())
        {
            return Err("Native Mesh point coordinates must be finite".into());
        }
        let pid = beyond_pid()?;
        let handle = unsafe { OpenProcess(0x0438, 0, pid) };
        if handle.is_null() {
            return Err("Cannot open BEYOND Free-form Mesh for editing".into());
        }
        let process = Process(handle);
        let root = native_zone_list(&process, pid)?;
        let count =
            valid_zone_list(&process, root).ok_or("BEYOND active ZoneList changed during edit")?;
        if zone == 0 || zone > count {
            return Err("Native Mesh Zone index outside active ZoneList".into());
        }
        let list = u64_at(&process, root + 0xc0)
            .ok_or("Original BEYOND ZoneList pointer missing")? as usize;
        let zone_obj = u64_at(&process, list + (zone - 1) as usize * 8)
            .ok_or("Original BEYOND Zone pointer missing")? as usize;
        if u64_at(&process, zone_obj) != Some(ZONE_VMT) {
            return Err("Original BEYOND Zone changed during Mesh edit".into());
        }
        let mesh =
            u64_at(&process, zone_obj + 0x10c).ok_or("Original Mesh object missing")? as usize;
        if u64_at(&process, mesh) != Some(MESH_VMT) {
            return Err("Original Free-form Mesh class changed".into());
        }
        let cols = u32_at(&process, mesh + 0xd7).ok_or("Original Mesh width missing")?;
        let rows = u32_at(&process, mesh + 0xdb).ok_or("Original Mesh height missing")?;
        if !(2..=65).contains(&cols)
            || !(2..=65).contains(&rows)
            || edits
                .iter()
                .any(|edit| edit.col >= cols || edit.row >= rows)
        {
            return Err("Original Mesh point index outside native grid".into());
        }
        let ptr =
            u64_at(&process, mesh + 0x84e8).ok_or("Original Mesh point array missing")? as usize;
        let len = u64_at(&process, ptr.saturating_sub(8))
            .ok_or("Original Delphi Mesh point count missing")? as usize;
        if ptr < 0x10000 || len < cols as usize * rows as usize {
            return Err("Original Mesh point array changed during edit".into());
        }
        // A whole dragged mesh line is a single native write transaction:
        // resolve the FGeo array once, then verify each node in place.
        for edit in edits {
            let index = edit.row as usize * cols as usize + edit.col as usize;
            let address = ptr + index * 8;
            let mut bytes = [0u8; 8];
            bytes[..4].copy_from_slice(&edit.x.to_le_bytes());
            bytes[4..].copy_from_slice(&edit.y.to_le_bytes());
            write(&process, address, &bytes)?;
            if read(&process, address, 8) != bytes {
                return Err("BEYOND original Mesh node did not retain the write".into());
            }
        }
        drop(process);
        read_native_zone_mesh(zone)
    }

    fn agent_command(exe: &PathBuf, args: &[&str]) -> Result<String, String> {
        let output = Command::new(exe).args(args).output()
            .map_err(|e| format!("BEYOND UI Automation command failed: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        if !output.status.success() || !stdout.contains("\"ok\":true") {
            return Err(format!(
                "BEYOND UI Automation error: {} {}",
                stdout.trim(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(stdout)
    }

    fn json_str_after(haystack: &str, start: usize, key: &str) -> Option<String> {
        let marker = format!("\"{key}\":\"");
        let start = haystack.get(start..)?.find(&marker)? + start + marker.len();
        let end = haystack.get(start..)?.find('"')? + start;
        Some(haystack[start..end].to_owned())
    }

    // The native Zone configuration is a separate .bzones file, not part of
    // .BeyondWorkspace. Resolve the installed BEYOND directory from its process.
    pub fn native_zones_file_path() -> Result<PathBuf, String> {
        let pid = beyond_pid()?;
        let handle = unsafe { OpenProcess(0x1000, 0, pid) };
        if handle.is_null() { return Err("Cannot query BEYOND executable path".into()); }
        let process = Process(handle);
        let mut buf = [0u16; 32768];
        let mut len = buf.len() as u32;
        if unsafe { QueryFullProcessImageNameW(process.0, 0, buf.as_mut_ptr(), &mut len) } == 0 {
            return Err("Cannot resolve BEYOND executable path".into());
        }
        let exe = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
        let dir = exe.parent().ok_or("BEYOND executable directory unavailable")?;
        let zones = dir.join("System").join("BeyondZones.bzones");
        if !zones.is_file() {
            return Err(format!("BEYOND native Zone file not found: {}", zones.display()));
        }
        Ok(zones)
    }

    pub fn save_native_workspace() -> Result<(String, u64), String> {
        let pid = beyond_pid()?;
        let h = unsafe { OpenProcess(0x0410, 0, pid) };
        if h.is_null() { return Err("BEYOND process memory unavailable".into()); }
        let process = Process(h);
        let root = workspace(&process, pid)?;
        let path = unicode_field(&process, root + 0x8d6);
        let workspace_dir = PathBuf::from(&path).parent()
            .ok_or("BEYOND Workspace directory unavailable")?.to_path_buf();
        // BEYOND 5.5 can reset the in-memory path to NewWorkspaceFile
        // after saving, even though File -> Save updates the existing file.
        // Observe actual *.BeyondWorkspace disk changes, not this field.
        let mut previous = std::collections::HashMap::new();
        let files = fs::read_dir(&workspace_dir)
            .map_err(|e| format!("Cannot open BEYOND Workspace directory: {e}"))?;
        for entry in files.flatten() {
            let pathname = entry.path();
            if !pathname.extension().is_some_and(|x|
                x.to_string_lossy().eq_ignore_ascii_case("BeyondWorkspace")) {
                continue;
            }
            if let Ok(meta) = fs::metadata(&pathname) {
                if let Ok(modified) = meta.modified() {
                    previous.insert(pathname, (modified, meta.len()));
                }
            }
        }

        let appdata = std::env::var_os("APPDATA")
            .ok_or("Windows APPDATA missing for BEYOND UI Automation")?;
        let agent = PathBuf::from(appdata)
            .join("npm/node_modules/agent-desktop/bin/agent-desktop-win32-x64.exe");
        if !agent.is_file() {
            return Err("Existing Windows Agent Desktop CLI not found".into());
        }

        let windows = agent_command(&agent, &["list-windows"])?;
        let data: serde_json::Value = serde_json::from_str(&windows)
            .map_err(|e| format!("Cannot read Windows window list: {e}"))?;
        let found = data["data"].as_array()
            .and_then(|list| list.iter().find(|w|
                w["pid"].as_u64() == Some(u64::from(pid))
                && w["app_name"].as_str() == Some("BEYOND.exe")
                && w["id"].is_string()
                && w["title"].as_str().unwrap_or("").contains("BEYOND")
            ))
            .ok_or("BEYOND main window is not available")?;
        let id = found["id"].as_str().ok_or("BEYOND window id missing")?;
        let win_x = found["bounds"]["x"].as_f64().ok_or("BEYOND window position unknown")?;
        let win_y = found["bounds"]["y"].as_f64().ok_or("BEYOND window position unknown")?;

        agent_command(&agent, &["focus-window", "--window-id", id, "--headed"])?;
        let menu_xy = format!("{},{}", (win_x + 40.0) as i32, (win_y + 68.0) as i32);
        agent_command(&agent, &["--headed", "mouse-click", "--xy", &menu_xy])?;
        let snapshot = agent_command(&agent, &["snapshot", "--window-id", id, "--compact", "-i"])?;
        // The Delphi popup menu's native automation ID 111 is BEYOND
        // 5.5 Build 2030 File -> Save Workspace. Resolve the reference
        // from each fresh snapshot; do not persist a session-specific ref.
        let field = "\"native_id\":{\"kind\":\"automation_id\",\"value\":\"111\"}";
        let offset = snapshot.find(field)
            .ok_or("BEYOND native Save Workspace menu item not found")?;
        let action_ref = json_str_after(&snapshot, offset + field.len(), "ref_id")
            .ok_or("BEYOND Save Workspace control reference not found")?;
        agent_command(&agent, &["click", &action_ref])?;

        // Save is asynchronous in BEYOND. The UI click is not the result;
        // require an actual disk update and a complete, settled file.
        let start = Instant::now();
        let mut settled: Option<(PathBuf, u64, Instant)> = None;
        while start.elapsed() < Duration::from_secs(90) {
            thread::sleep(Duration::from_millis(600));
            let Ok(files) = fs::read_dir(&workspace_dir) else { continue };
            for entry in files.flatten() {
                let file = entry.path();
                if !file.extension().is_some_and(|x|
                    x.to_string_lossy().eq_ignore_ascii_case("BeyondWorkspace")) {
                    continue;
                }
                let Ok(meta) = fs::metadata(&file) else { continue };
                let Ok(modified) = meta.modified() else { continue };
                let modified_file = match previous.get(&file) {
                    Some((old_mtime, old_len)) =>
                        modified > *old_mtime && meta.len() >= old_len / 2,
                    None => meta.len() > 1024 * 1024,
                };
                if !modified_file { continue; }
                if let Some((saved_path, saved_len, since)) = &settled {
                    if saved_path == &file && *saved_len == meta.len() {
                        if since.elapsed() >= Duration::from_secs(2) {
                            return Ok((file.to_string_lossy().into_owned(), meta.len()));
                        }
                        continue;
                    }
                }
                settled = Some((file, meta.len(), Instant::now()));
            }
        }
        Err("BEYOND did not complete a Workspace file save on disk".into())
    }

    enum PointChange {
        Update(NativePointEdit), InsertAfter, Delete, Replace(Vec<NativePoint>),
    }

    pub fn set_native_cue_point(
        page: u32, slot: u32, frame_index: u32, point_index: u32, edit: NativePointEdit
    ) -> Result<(), String> {
        mutate_native_cue_point(page, slot, frame_index, point_index, PointChange::Update(edit))
    }

    pub fn replace_native_cue_frame(
        page: u32, slot: u32, frame_index: u32, points: Vec<NativePoint>,
    ) -> Result<(), String> {
        if points.is_empty() || points.len() > 8192 {
            return Err("Native Cue Frame must contain 1..8192 scan points".into());
        }
        mutate_native_cue_point(page, slot, frame_index, 1, PointChange::Replace(points))
    }

    pub fn insert_native_cue_point(
        page: u32, slot: u32, frame_index: u32, point_index: u32
    ) -> Result<(), String> {
        mutate_native_cue_point(page, slot, frame_index, point_index, PointChange::InsertAfter)
    }

    pub fn delete_native_cue_point(
        page: u32, slot: u32, frame_index: u32, point_index: u32
    ) -> Result<(), String> {
        mutate_native_cue_point(page, slot, frame_index, point_index, PointChange::Delete)
    }

    fn mutate_native_cue_point(
        page: u32, slot: u32, frame_index: u32, point_index: u32, change: PointChange
    ) -> Result<(), String> {
        let pid = beyond_pid()?;
        let handle = unsafe { OpenProcess(0x043a, 0, pid) };
        if handle.is_null() {
            return Err("Cannot open BEYOND for native memory writing".into());
        }
        let process = Process(handle);
        let root = workspace(&process, pid)?;
        let pages = u32_at(&process, root + 0xc1).ok_or("Workspace count unavailable")?;
        if !(1..=pages).contains(&page) || !(1..=256).contains(&slot) {
            return Err("Native Cue page/slot invalid".into());
        }
        let pg = u64_at(&process, root + 0xc5 + (page - 1) as usize * 8)
            .ok_or("Page pointer unavailable")? as usize;
        if class_name(&process, pg).as_deref() != Some("TlxPage") {
            return Err("Not a BEYOND Page".into());
        }
        let cue = u64_at(&process, pg + 0xdd + (slot - 1) as usize * 8)
            .ok_or("Cue pointer unavailable")? as usize;
        if class_name(&process, cue).as_deref() != Some("TlxCue") {
            return Err("Not a BEYOND Cue".into());
        }
        let image = u64_at(&process, cue + 0x115).ok_or("Cue Image unavailable")? as usize;
        if class_name(&process, image).as_deref() != Some("TBoxList") {
            return Err("Native Frame list unavailable".into());
        }
        let total = u32_at(&process, image + 0xc8).ok_or("Frame count unavailable")?;
        if !(1..=total).contains(&frame_index) {
            return Err("Frame index unavailable".into());
        }
        let list = u64_at(&process, image + 0xc0).ok_or("Frame list unavailable")? as usize;
        let frame = u64_at(&process, list + (frame_index - 1) as usize * 8)
            .ok_or("Frame pointer unavailable")? as usize;
        if class_name(&process, frame).as_deref() != Some("TBoxEx") {
            return Err("Not a BEYOND Frame".into());
        }
        let count = u32_at(&process, frame + 0xd0).ok_or("Point count unavailable")?;
        if !(1..=count).contains(&point_index) {
            return Err("Point index unavailable".into());
        }
        let length = u32_at(&process, frame + 0xd4).ok_or("Frame size unavailable")? as usize;
        if u32_at(&process, frame + 0xd8) != Some(0x65) {
            return Err("Frame encoding is not Pangolin 0x65".into());
        }
        let data = u64_at(&process, frame + 0xc8).ok_or("Frame data unavailable")? as usize;
        let original = read(&process, data, length);
        if original.len() != length {
            return Err("Cannot read the complete original Frame".into());
        }
        let mut points = decode_pangolin_0x65(&original, count)?;
        let index = (point_index - 1) as usize;
        match change {
            PointChange::Update(edit) => {
                let edited = &mut points[index];
                if let Some(x) = edit.x { edited.x = x; }
                if let Some(y) = edit.y { edited.y = y; }
                if let Some(z) = edit.z { edited.z = z; }
                if let Some(r) = edit.r { edited.r = r; }
                if let Some(g) = edit.g { edited.g = g; }
                if let Some(b) = edit.b { edited.b = b; }
                if let Some(blanked) = edit.blanked { edited.blanked = blanked; }
            }
            PointChange::InsertAfter => {
                if count >= 8192 { return Err("Native Frame point capacity reached".into()); }
                let copy = points[index].clone();
                points.insert(index + 1, copy);
            }
            PointChange::Delete => {
                if count <= 1 { return Err("Cannot remove the only Frame point".into()); }
                points.remove(index);
            }
            PointChange::Replace(replacement) => {
                // BEYOND's original TBoxEx / FData is retained. Replace its
                // point stream and update FCount/FSize through the same native
                // memory path already used by Insert/Delete/Point editing.
                points = replacement;
            }
        }
        let next_count: u32 = points.len().try_into()
            .map_err(|_| "Native Frame point count invalid".to_owned())?;
        let encoded = encode_pangolin_0x65(&points, &original)?;
        if encoded == original && next_count == count {
            return Ok(());
        }
        let new_len: u32 = encoded.len().try_into()
            .map_err(|_| "BEYOND Frame length exceeds native FSize".to_owned())?;
        // ReallocMem keeps FData owned by BEYOND's Delphi memory manager.
        let destination = if encoded.len() > original.len() {
            native_realloc_frame(&process, frame, encoded.len())?
        } else {
            data
        };
        let mut next_meta = [0u8; 8];
        next_meta[..4].copy_from_slice(&next_count.to_le_bytes());
        next_meta[4..].copy_from_slice(&new_len.to_le_bytes());
        let mut prior_meta = [0u8; 8];
        prior_meta[..4].copy_from_slice(&count.to_le_bytes());
        prior_meta[4..].copy_from_slice(&(length as u32).to_le_bytes());
        let update = (|| {
            write(&process, destination, &encoded)?;
            if next_meta != prior_meta {
                write(&process, frame + 0xd0, &next_meta)?;
            }
            Ok::<(), String>(())
        })();
        if let Err(error) = update {
            let _ = write(&process, frame + 0xd0, &prior_meta);
            let _ = write(&process, destination, &original);
            return Err(error);
        }
        Ok(())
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
            // Pangolin 0x65 header and the full opcode mask were matched
            // against the native Advanced Frame Editor's decompressed points.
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
            let decoded = if format == 0x65 {
                decode_pangolin_0x65(&bytes, points)?
            } else {
                Vec::new()
            };
            frames.push(NativeRawFrame {
                index: i + 1,
                point_count: points,
                byte_length: length,
                format,
                first_point,
                points: decoded,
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
pub use windows::{
    delete_native_cue_point, insert_native_cue_point, replace_native_cue_frame,
    read_native_raw_cue,
    read_native_zone_mesh, set_native_zone_mesh_node, set_native_zone_mesh_nodes,
    save_native_workspace, native_zones_file_path, set_native_cue_point, read_native_cue_playheads,
};
