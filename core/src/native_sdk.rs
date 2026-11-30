#![cfg_attr(not(windows), allow(dead_code))]

//! Native Rust implementation of Pangolin's public BEYOND SDK window-message protocol.
//!
//! Pangolin's public SdkAPI.pas shows that BEYONDIO.dll is a thin wrapper around
//! FindWindow + SendMessage/WM_COPYDATA. Reimplementing that transport directly
//! removes the 32-bit DLL dependency while keeping BEYOND as the final engine.

use crate::sdk::{zone_buffer, ScanRate, SdkError, SdkImagePoint, MAX_FRAME_POINTS};

const CORE_CLASS: &[u8] = b"BeyondSDKCoreWndCls\0";
const IMAGE_CLASS: &[u8] = b"BeyondSDKWndCls\0";
const SIGNATURE: &[u8; 8] = b"PANGOLIN";

const CORE_MESSAGE_SIZE: usize = 4193;
const CORE_VARIANT_OFFSET: usize = 24;
const FRAME_HEADER_SIZE: usize = 24;
const FRAME_ZONES_SIZE: usize = 256;

const CDT_SINGLE_FRAME: usize = 1;
const CDT_CREATE_ZONE_IMG: usize = 2;
const CDT_CREATE_SCAN_IMG: usize = 3;
const CDT_DELETE_ZONE_IMG: usize = 4;
const CDT_DELETE_SCAN_IMG: usize = 5;
const CDT_DMX: usize = 6;
const CDT_CHANNEL: usize = 8;

const WM_GETVERSION_OFFSET: u32 = 1;
const WM_GETSCANCOUNT_OFFSET: u32 = 2;
const WM_GETPZCOUNT_OFFSET: u32 = 3;
const WM_GETTIMECODE_OFFSET: u32 = 4;
const WM_SETTIMECODE_OFFSET: u32 = 5;
const WM_MIDI_IN_OFFSET: u32 = 6;
const WM_MIDI_OUT_OFFSET: u32 = 7;
const WM_ENABLE_LASER_OFFSET: u32 = 8;
const WM_DISABLE_LASER_OFFSET: u32 = 9;
const WM_BLACKOUT_OFFSET: u32 = 10;
const WM_TL_STOP_OFFSET: u32 = 11;
const WM_TL_PLAY_OFFSET: u32 = 12;
const WM_TL_SET_POS_OFFSET: u32 = 13;
const WM_TL_GET_POS_OFFSET: u32 = 14;
const WM_TL_GET_DURATION_OFFSET: u32 = 15;
const WM_TL_SET_ONLINE_OFFSET: u32 = 16;
const WM_TL_GET_ONLINE_OFFSET: u32 = 17;
const WM_TL_GET_PLAYING_OFFSET: u32 = 18;

fn write_i32(buf: &mut [u8], offset: usize, value: i32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_f32(buf: &mut [u8], offset: usize, value: f32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn core_message(param1: i32, name: Option<&str>) -> Result<Vec<u8>, SdkError> {
    let mut msg = vec![0u8; CORE_MESSAGE_SIZE];
    msg[..8].copy_from_slice(SIGNATURE);
    write_i32(&mut msg, 12, param1);

    if let Some(name) = name {
        if !name.is_ascii() || name.as_bytes().contains(&0) {
            return Err(SdkError::InvalidArgument(
                "SDK image name must be NUL-free ASCII".into(),
            ));
        }
        let bytes = name.as_bytes();
        if bytes.len() + 1 > CORE_MESSAGE_SIZE - CORE_VARIANT_OFFSET {
            return Err(SdkError::InvalidArgument(
                "SDK image name is too long".into(),
            ));
        }
        msg[CORE_VARIANT_OFFSET..CORE_VARIANT_OFFSET + bytes.len()].copy_from_slice(bytes);
        msg[CORE_VARIANT_OFFSET + bytes.len()] = 0;
    }

    Ok(msg)
}

fn dmx_message(universe_index: u32, data: &[u8; 512]) -> Result<Vec<u8>, SdkError> {
    if universe_index > 1 {
        return Err(SdkError::InvalidArgument(
            "BEYOND SDK DMX universe index must be 0 or 1".into(),
        ));
    }
    let mut msg = core_message(universe_index as i32, None)?;
    msg[CORE_VARIANT_OFFSET..CORE_VARIANT_OFFSET + 512].copy_from_slice(data);
    Ok(msg)
}

fn channels_message(channels: &[f32]) -> Result<Vec<u8>, SdkError> {
    if channels.is_empty() || channels.len() > 255 {
        return Err(SdkError::InvalidArgument(
            "BEYOND SDK channel count must be 1..=255".into(),
        ));
    }
    if channels
        .iter()
        .any(|value| !value.is_finite() || (*value != -1.0 && !(0.0..=1.0).contains(value)))
    {
        return Err(SdkError::InvalidArgument(
            "BEYOND SDK channel values must be -1 (ignore) or 0..=1".into(),
        ));
    }
    let mut msg = core_message(0, None)?;
    for (i, value) in channels.iter().copied().enumerate() {
        write_f32(&mut msg, CORE_VARIANT_OFFSET + i * 4, value);
    }
    Ok(msg)
}

fn frame_payload(
    points: &[SdkImagePoint],
    zones_zero_based: &[u8],
    rate: ScanRate,
) -> Result<Vec<u8>, SdkError> {
    if points.len() > MAX_FRAME_POINTS {
        return Err(SdkError::InvalidArgument(format!(
            "frame has {} points; BEYOND SDK maximum is {MAX_FRAME_POINTS}",
            points.len()
        )));
    }

    let zones = zone_buffer(zones_zero_based)?;
    let mut payload = vec![0u8; FRAME_HEADER_SIZE + FRAME_ZONES_SIZE + points.len() * 20];
    payload[..8].copy_from_slice(SIGNATURE);
    write_i32(
        &mut payload,
        8,
        i32::try_from(points.len())
            .map_err(|_| SdkError::InvalidArgument("point count exceeds i32".into()))?,
    );

    match rate {
        ScanRate::PointsPerSecond(pps) => {
            let pps = i32::try_from(pps)
                .map_err(|_| SdkError::InvalidArgument("sample rate exceeds i32".into()))?;
            write_i32(&mut payload, 12, pps);
            write_i32(&mut payload, 16, 0);
        }
        ScanRate::Percent(percent) => {
            if percent != 0 && !(10..=400).contains(&percent) {
                return Err(SdkError::InvalidArgument(
                    "BEYOND SDK scan-rate percent must be 0 or 10..400".into(),
                ));
            }
            write_i32(&mut payload, 12, 0);
            write_i32(&mut payload, 16, percent);
        }
    }
    // Tag at offset 20 stays zero.
    payload[FRAME_HEADER_SIZE..FRAME_HEADER_SIZE + FRAME_ZONES_SIZE].copy_from_slice(&zones);

    if !points.is_empty() {
        let point_bytes =
            unsafe { std::slice::from_raw_parts(points.as_ptr().cast::<u8>(), points.len() * 20) };
        payload[FRAME_HEADER_SIZE + FRAME_ZONES_SIZE..].copy_from_slice(point_bytes);
    }

    Ok(payload)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::{ffi::CString, ptr};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND};
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows_sys::Win32::System::Threading::CreateMutexA;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowA, SendMessageA, WM_COPYDATA, WM_USER,
    };

    #[derive(Debug, Default)]
    pub struct NativeBeyondSdk;

    impl NativeBeyondSdk {
        pub fn new() -> Self {
            Self
        }

        pub fn protocol_version(&self) -> i32 {
            // Pangolin's public ldbGetDllVersion implementation returns 100.
            100
        }

        pub fn beyond_started(&self) -> Result<bool, SdkError> {
            // Match Pangolin's public ldbBeyondExeStarted exactly:
            // CreateMutex("PangolinBEYOND"), then ERROR_ALREADY_EXISTS means BEYOND
            // already owns the named mutex.
            const MUTEX_NAME: &[u8] = b"PangolinBEYOND\0";
            let handle = unsafe { CreateMutexA(std::ptr::null(), 1, MUTEX_NAME.as_ptr()) };
            let last_error = unsafe { GetLastError() };
            let started = handle.is_null() || last_error == ERROR_ALREADY_EXISTS;
            if !handle.is_null() {
                unsafe {
                    CloseHandle(handle);
                }
            }
            Ok(started)
        }

        pub fn beyond_ready(&self) -> Result<bool, SdkError> {
            Ok(self.core_window().is_ok())
        }

        pub fn beyond_version(&self) -> Result<i32, SdkError> {
            self.core_query(WM_GETVERSION_OFFSET, 0)
        }

        pub fn projector_count(&self) -> Result<i32, SdkError> {
            self.core_query(WM_GETSCANCOUNT_OFFSET, 0)
        }

        pub fn zone_count(&self) -> Result<i32, SdkError> {
            self.core_query(WM_GETPZCOUNT_OFFSET, 0)
        }

        pub fn enable_output(&self) -> Result<(), SdkError> {
            self.core_action(WM_ENABLE_LASER_OFFSET, 0, "WM_ENABLE_LASER")
        }

        pub fn disable_output(&self) -> Result<(), SdkError> {
            self.core_action(WM_DISABLE_LASER_OFFSET, 0, "WM_DISABLE_LASER")
        }

        pub fn blackout(&self) -> Result<(), SdkError> {
            self.core_action(WM_BLACKOUT_OFFSET, 0, "WM_BLACKOUT")
        }

        pub fn create_zone_image(&self, zone_zero_based: u32, name: &str) -> Result<(), SdkError> {
            let zone = i32::try_from(zone_zero_based)
                .map_err(|_| SdkError::InvalidArgument("zone index exceeds i32".into()))?;
            let msg = core_message(zone, Some(name))?;
            self.send_core_copydata(CDT_CREATE_ZONE_IMG, &msg, "CDT_CREATE_ZONE_IMG")
        }

        pub fn create_projector_image(
            &self,
            projector_zero_based: u32,
            name: &str,
        ) -> Result<(), SdkError> {
            let index = i32::try_from(projector_zero_based)
                .map_err(|_| SdkError::InvalidArgument("projector index exceeds i32".into()))?;
            let msg = core_message(index, Some(name))?;
            self.send_core_copydata(CDT_CREATE_SCAN_IMG, &msg, "CDT_CREATE_SCAN_IMG")
        }

        pub fn delete_zone_image(&self, name: &str) -> Result<(), SdkError> {
            let msg = core_message(0, Some(name))?;
            self.send_core_copydata(CDT_DELETE_ZONE_IMG, &msg, "CDT_DELETE_ZONE_IMG")
        }

        pub fn delete_projector_image(&self, name: &str) -> Result<(), SdkError> {
            let msg = core_message(0, Some(name))?;
            self.send_core_copydata(CDT_DELETE_SCAN_IMG, &msg, "CDT_DELETE_SCAN_IMG")
        }

        pub fn send_frame(
            &self,
            image_name: &str,
            points: &[SdkImagePoint],
            zones_zero_based: &[u8],
            rate: ScanRate,
        ) -> Result<(), SdkError> {
            let image = CString::new(image_name)
                .map_err(|_| SdkError::InvalidArgument("SDK image name contains NUL".into()))?;
            let window = unsafe { FindWindowA(IMAGE_CLASS.as_ptr(), image.as_ptr().cast()) };
            if window.is_null() {
                return Err(SdkError::BeyondNotReady);
            }

            let payload = frame_payload(points, zones_zero_based, rate)?;
            self.send_copydata(window, CDT_SINGLE_FRAME, &payload, "CDT_SINGLE_FRAME")
        }

        pub fn get_timecode_ms(&self) -> Result<i32, SdkError> {
            self.core_query(WM_GETTIMECODE_OFFSET, 0)
        }

        pub fn set_timecode_ms(&self, milliseconds: i32) -> Result<(), SdkError> {
            if milliseconds < 0 {
                return Err(SdkError::InvalidArgument(
                    "BEYOND timecode must be non-negative milliseconds".into(),
                ));
            }
            let value = self.send_core_params(WM_SETTIMECODE_OFFSET, milliseconds as usize, 1)?;
            if value != milliseconds as isize {
                Err(SdkError::CallFailed("WM_SETTIMECODE"))
            } else {
                Ok(())
            }
        }

        pub fn set_midi_in(
            &self,
            command: u8,
            data1: u8,
            data2: u8,
            device_index: u8,
        ) -> Result<(), SdkError> {
            if device_index > 3 {
                return Err(SdkError::InvalidArgument(
                    "BEYOND MIDI device pair index must be 0..=3".into(),
                ));
            }
            let packed = ((device_index as usize) << 24)
                | ((command as usize) << 16)
                | ((data1 as usize) << 8)
                | data2 as usize;
            self.core_window_action(WM_MIDI_IN_OFFSET, packed, "WM_MIDI_IN")
        }

        pub fn set_midi_out(
            &self,
            command: u8,
            data1: u8,
            data2: u8,
            device_index: u8,
        ) -> Result<(), SdkError> {
            if device_index > 3 {
                return Err(SdkError::InvalidArgument(
                    "BEYOND MIDI device pair index must be 0..=3".into(),
                ));
            }
            let packed = ((device_index as usize) << 24)
                | ((command as usize) << 16)
                | ((data1 as usize) << 8)
                | data2 as usize;
            self.core_window_action(WM_MIDI_OUT_OFFSET, packed, "WM_MIDI_OUT")
        }

        pub fn set_dmx(&self, universe_index: u32, data: &[u8; 512]) -> Result<(), SdkError> {
            let msg = dmx_message(universe_index, data)?;
            self.send_core_copydata(CDT_DMX, &msg, "CDT_DMX")
        }

        pub fn set_channels(&self, channels: &[f32]) -> Result<(), SdkError> {
            let msg = channels_message(channels)?;
            self.send_core_copydata(CDT_CHANNEL, &msg, "CDT_CHANNEL")
        }

        pub fn timeline_play(&self) -> Result<(), SdkError> {
            self.core_window_action(WM_TL_PLAY_OFFSET, 0, "WM_TL_PLAY")
        }

        pub fn timeline_stop(&self) -> Result<(), SdkError> {
            self.core_window_action(WM_TL_STOP_OFFSET, 0, "WM_TL_STOP")
        }

        pub fn timeline_position_ms(&self) -> Result<i32, SdkError> {
            self.core_query(WM_TL_GET_POS_OFFSET, 0)
        }

        pub fn timeline_duration_ms(&self) -> Result<i32, SdkError> {
            self.core_query(WM_TL_GET_DURATION_OFFSET, 0)
        }

        pub fn set_timeline_position_ms(&self, milliseconds: i32) -> Result<(), SdkError> {
            if milliseconds < 0 {
                return Err(SdkError::InvalidArgument(
                    "timeline position must be non-negative milliseconds".into(),
                ));
            }
            self.core_window_action(WM_TL_SET_POS_OFFSET, milliseconds as usize, "WM_TL_SET_POS")
        }

        pub fn timeline_online(&self) -> Result<bool, SdkError> {
            Ok(self.core_query(WM_TL_GET_ONLINE_OFFSET, 0)? != 0)
        }

        pub fn set_timeline_online(&self, enabled: bool) -> Result<(), SdkError> {
            self.core_window_action(
                WM_TL_SET_ONLINE_OFFSET,
                usize::from(enabled),
                "WM_TL_SET_ONLINE",
            )
        }

        pub fn timeline_playing(&self) -> Result<bool, SdkError> {
            Ok(self.core_query(WM_TL_GET_PLAYING_OFFSET, 0)? != 0)
        }

        fn core_window(&self) -> Result<HWND, SdkError> {
            let window = unsafe { FindWindowA(CORE_CLASS.as_ptr(), ptr::null()) };
            if window.is_null() {
                Err(SdkError::BeyondNotReady)
            } else {
                Ok(window)
            }
        }

        fn send_core(&self, offset: u32, wparam: usize) -> Result<isize, SdkError> {
            self.send_core_params(offset, wparam, 0)
        }

        fn send_core_params(
            &self,
            offset: u32,
            wparam: usize,
            lparam: isize,
        ) -> Result<isize, SdkError> {
            let window = self.core_window()?;
            Ok(unsafe { SendMessageA(window, WM_USER + offset, wparam, lparam) })
        }

        fn core_query(&self, offset: u32, wparam: usize) -> Result<i32, SdkError> {
            let result = self.send_core(offset, wparam)?;
            if result < 0 {
                Err(SdkError::CallFailed("BEYOND core query"))
            } else {
                Ok(result as i32)
            }
        }

        fn core_action(
            &self,
            offset: u32,
            wparam: usize,
            label: &'static str,
        ) -> Result<(), SdkError> {
            let result = self.send_core(offset, wparam)?;
            // Pangolin's public wrappers return the raw SendMessage result.
            // The transport-level failure sentinel is -1; zero can be a valid
            // command result, so do not turn it into a fake failure here.
            if result < 0 {
                Err(SdkError::CallFailed(label))
            } else {
                Ok(())
            }
        }

        fn core_window_action(
            &self,
            offset: u32,
            wparam: usize,
            label: &'static str,
        ) -> Result<(), SdkError> {
            let result = self.send_core(offset, wparam)?;
            if result < 0 {
                Err(SdkError::CallFailed(label))
            } else {
                Ok(())
            }
        }

        fn send_core_copydata(
            &self,
            kind: usize,
            payload: &[u8],
            label: &'static str,
        ) -> Result<(), SdkError> {
            let window = self.core_window()?;
            self.send_copydata(window, kind, payload, label)
        }

        fn send_copydata(
            &self,
            window: HWND,
            kind: usize,
            payload: &[u8],
            label: &'static str,
        ) -> Result<(), SdkError> {
            let mut cds = COPYDATASTRUCT {
                dwData: kind,
                cbData: u32::try_from(payload.len()).map_err(|_| {
                    SdkError::InvalidArgument("WM_COPYDATA payload exceeds u32".into())
                })?,
                lpData: payload.as_ptr().cast_mut().cast(),
            };
            let result = unsafe {
                SendMessageA(
                    window,
                    WM_COPYDATA,
                    0,
                    (&mut cds as *mut COPYDATASTRUCT) as isize,
                )
            };
            if result <= 0 {
                Err(SdkError::CallFailed(label))
            } else {
                Ok(())
            }
        }
    }
}

#[cfg(windows)]
pub use imp::NativeBeyondSdk;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_core_message_is_exactly_4193_bytes_and_packed() {
        let msg = core_message(7, Some("ZEN")).unwrap();
        assert_eq!(msg.len(), 4193);
        assert_eq!(&msg[..8], b"PANGOLIN");
        assert_eq!(&msg[12..16], &7i32.to_le_bytes());
        assert_eq!(&msg[24..28], b"ZEN\0");
    }

    #[test]
    fn frame_payload_matches_official_header_zones_points_layout() {
        let point = SdkImagePoint::normalized(0.25, -0.5, 0.0, 1, 2, 3);
        let payload = frame_payload(&[point], &[0, 4], ScanRate::PointsPerSecond(30_000)).unwrap();

        assert_eq!(payload.len(), 24 + 256 + 20);
        assert_eq!(&payload[..8], b"PANGOLIN");
        assert_eq!(&payload[8..12], &1i32.to_le_bytes());
        assert_eq!(&payload[12..16], &30_000i32.to_le_bytes());
        assert_eq!(&payload[16..20], &0i32.to_le_bytes());
        assert_eq!(&payload[24..28], &[1, 5, 0, 0]);
    }

    #[test]
    fn scan_rate_percent_matches_official_10_to_400_range() {
        assert!(frame_payload(&[], &[], ScanRate::Percent(10)).is_ok());
        assert!(frame_payload(&[], &[], ScanRate::Percent(400)).is_ok());
        assert!(frame_payload(&[], &[], ScanRate::Percent(0)).is_ok());
        assert!(frame_payload(&[], &[], ScanRate::Percent(9)).is_err());
        assert!(frame_payload(&[], &[], ScanRate::Percent(401)).is_err());
    }

    #[test]
    fn dmx_and_channel_payloads_match_core_message_offsets() {
        let mut dmx = [0u8; 512];
        dmx[0] = 255;
        dmx[511] = 127;
        let msg = dmx_message(1, &dmx).unwrap();
        assert_eq!(&msg[12..16], &1i32.to_le_bytes());
        assert_eq!(msg[24], 255);
        assert_eq!(msg[24 + 511], 127);

        let channels = channels_message(&[0.25, 0.5, -1.0]).unwrap();
        assert_eq!(&channels[24..28], &0.25f32.to_le_bytes());
        assert_eq!(&channels[28..32], &0.5f32.to_le_bytes());
        assert_eq!(&channels[32..36], &(-1.0f32).to_le_bytes());
        assert!(channels_message(&[]).is_err());
        assert!(channels_message(&[1.01]).is_err());
        assert!(channels_message(&[-0.5]).is_err());
        assert!(channels_message(&[f32::NAN]).is_err());
    }
}
