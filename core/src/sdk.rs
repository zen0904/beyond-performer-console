//! Thin Rust binding for Pangolin's official BEYONDIO.dll SDK.
//!
//! This does not replace BEYOND. It streams our generated laser frames into BEYOND SDK Images,
//! letting BEYOND continue to apply Projection Zone geometry, BAM, Also-To and projector output.
//! The DLL is loaded from the user's existing BEYOND installation and is never bundled here.

#[cfg(windows)]
use std::ffi::{c_char, c_void, CString};
use std::fmt;
use std::path::Path;

pub const MAX_FRAME_POINTS: usize = 8192;
pub const SDK_ZONE_BUFFER_LEN: usize = 256;

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SdkImagePoint {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub color: u32,
    pub repeat_count: u8,
    pub focus: u8,
    pub status: u8,
    pub zero: u8,
}

impl SdkImagePoint {
    pub fn new(x: f32, y: f32, z: f32, r: u8, g: u8, b: u8) -> Self {
        Self {
            x,
            y,
            z,
            color: pack_windows_rgb(r, g, b),
            repeat_count: 0,
            focus: 0,
            status: 0,
            zero: 0,
        }
    }

    pub fn normalized(x: f32, y: f32, z: f32, r: u8, g: u8, b: u8) -> Self {
        const SCALE: f32 = 32767.0;
        Self::new(
            x.clamp(-1.0, 1.0) * SCALE,
            y.clamp(-1.0, 1.0) * SCALE,
            z.clamp(-1.0, 1.0) * SCALE,
            r,
            g,
            b,
        )
    }

    pub fn blanked(x: f32, y: f32, z: f32) -> Self {
        Self::new(x, y, z, 0, 0, 0)
    }
}

pub const fn pack_windows_rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanRate {
    Percent(i32),
    PointsPerSecond(u32),
}

impl ScanRate {
    pub fn sdk_value(self) -> Result<i32, SdkError> {
        match self {
            ScanRate::Percent(v) => Ok(v),
            ScanRate::PointsPerSecond(v) => {
                let value = i32::try_from(v).map_err(|_| {
                    SdkError::InvalidArgument("points-per-second exceeds i32".into())
                })?;
                Ok(-value)
            }
        }
    }
}

#[derive(Debug)]
pub enum SdkError {
    UnsupportedPlatform,
    Load(String),
    MissingSymbol(&'static str),
    InitializationFailed,
    BeyondNotReady,
    InvalidArgument(String),
    CallFailed(&'static str),
}

impl fmt::Display for SdkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SdkError::UnsupportedPlatform => write!(f, "BEYONDIO.dll is Windows-only"),
            SdkError::Load(e) => write!(f, "failed to load BEYONDIO.dll: {e}"),
            SdkError::MissingSymbol(name) => write!(f, "BEYONDIO.dll is missing {name}"),
            SdkError::InitializationFailed => write!(f, "ldbCreate failed"),
            SdkError::BeyondNotReady => write!(f, "BEYOND is not ready for SDK frames"),
            SdkError::InvalidArgument(e) => write!(f, "invalid BEYOND SDK argument: {e}"),
            SdkError::CallFailed(name) => write!(f, "{name} returned failure"),
        }
    }
}

impl std::error::Error for SdkError {}

#[cfg(windows)]
fn c_image_name(name: &str) -> Result<CString, SdkError> {
    if name.is_empty() {
        return Err(SdkError::InvalidArgument("image name is empty".into()));
    }
    if !name.is_ascii() {
        return Err(SdkError::InvalidArgument(
            "BEYOND SDK image names are ANSI; use an ASCII name".into(),
        ));
    }
    CString::new(name).map_err(|_| SdkError::InvalidArgument("image name contains NUL".into()))
}

pub fn zone_buffer(zones_zero_based: &[u8]) -> Result<[u8; SDK_ZONE_BUFFER_LEN], SdkError> {
    if zones_zero_based.len() >= SDK_ZONE_BUFFER_LEN {
        return Err(SdkError::InvalidArgument(
            "too many zones for SDK zone buffer".into(),
        ));
    }
    let mut out = [0u8; SDK_ZONE_BUFFER_LEN];
    for (dst, zone) in out.iter_mut().zip(zones_zero_based.iter().copied()) {
        *dst = zone
            .checked_add(1)
            .ok_or_else(|| SdkError::InvalidArgument("zone index cannot be 255".into()))?;
    }
    Ok(out)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use libloading::Library;

    type NoArgFn = unsafe extern "C" fn() -> i32;
    type CreateImageFn = unsafe extern "C" fn(i32, *const c_char) -> i32;
    type DeleteImageFn = unsafe extern "C" fn(*const c_char) -> i32;
    type SendFrameFn =
        unsafe extern "C" fn(*const c_char, i32, *const c_void, *const c_void, i32) -> i32;
    type SetIntFn = unsafe extern "C" fn(i32) -> i32;
    type MidiFn = unsafe extern "C" fn(u8, u8, u8, u8) -> i32;
    type SetBufferFn = unsafe extern "C" fn(i32, *const c_void) -> i32;
    type SetChannelsFn = unsafe extern "C" fn(*const c_void, i32) -> i32;

    pub struct BeyondSdk {
        library: Library,
        initialized: bool,
    }

    impl BeyondSdk {
        pub fn load(path: impl AsRef<Path>) -> Result<Self, SdkError> {
            let library = unsafe { Library::new(path.as_ref()) }
                .map_err(|e| SdkError::Load(e.to_string()))?;
            let mut sdk = Self {
                library,
                initialized: false,
            };
            let create: NoArgFn = sdk.symbol(b"ldbCreate\0", "ldbCreate")?;
            if unsafe { create() } == 0 {
                return Err(SdkError::InitializationFailed);
            }
            sdk.initialized = true;
            Ok(sdk)
        }

        pub fn dll_version(&self) -> Result<i32, SdkError> {
            self.call_nonnegative(b"ldbGetDllVersion\0", "ldbGetDllVersion")
        }

        pub fn beyond_started(&self) -> Result<bool, SdkError> {
            Ok(self.call_no_arg(b"ldbBeyondExeStarted\0", "ldbBeyondExeStarted")? != 0)
        }

        pub fn beyond_ready(&self) -> Result<bool, SdkError> {
            Ok(self.call_no_arg(b"ldbBeyondExeReady\0", "ldbBeyondExeReady")? != 0)
        }

        pub fn beyond_version(&self) -> Result<i32, SdkError> {
            self.call_nonnegative(b"ldbGetBeyondVersion\0", "ldbGetBeyondVersion")
        }

        pub fn projector_count(&self) -> Result<i32, SdkError> {
            self.call_nonnegative(b"ldbGetProjectorCount\0", "ldbGetProjectorCount")
        }

        pub fn zone_count(&self) -> Result<i32, SdkError> {
            self.call_nonnegative(b"ldbGetZoneCount\0", "ldbGetZoneCount")
        }

        pub fn enable_output(&self) -> Result<(), SdkError> {
            self.require_success(b"ldbEnableLaserOutput\0", "ldbEnableLaserOutput")
        }

        pub fn disable_output(&self) -> Result<(), SdkError> {
            self.require_success(b"ldbDisableLaserOutput\0", "ldbDisableLaserOutput")
        }

        pub fn blackout(&self) -> Result<(), SdkError> {
            self.require_success(b"ldbBlackout\0", "ldbBlackout")
        }

        pub fn create_zone_image(&self, zone_zero_based: u32, name: &str) -> Result<(), SdkError> {
            self.require_ready()?;
            let zone = i32::try_from(zone_zero_based)
                .map_err(|_| SdkError::InvalidArgument("zone index exceeds i32".into()))?;
            let name = c_image_name(name)?;
            let f: CreateImageFn = self.symbol(b"ldbCreateZoneImage\0", "ldbCreateZoneImage")?;
            if unsafe { f(zone, name.as_ptr()) } <= 0 {
                return Err(SdkError::CallFailed("ldbCreateZoneImage"));
            }
            Ok(())
        }

        pub fn create_projector_image(
            &self,
            projector_zero_based: u32,
            name: &str,
        ) -> Result<(), SdkError> {
            self.require_ready()?;
            let index = i32::try_from(projector_zero_based)
                .map_err(|_| SdkError::InvalidArgument("projector index exceeds i32".into()))?;
            let name = c_image_name(name)?;
            let f: CreateImageFn =
                self.symbol(b"ldbCreateProjectorImage\0", "ldbCreateProjectorImage")?;
            if unsafe { f(index, name.as_ptr()) } <= 0 {
                return Err(SdkError::CallFailed("ldbCreateProjectorImage"));
            }
            Ok(())
        }

        pub fn delete_zone_image(&self, name: &str) -> Result<(), SdkError> {
            self.delete_image(b"ldbDeleteZoneImage\0", "ldbDeleteZoneImage", name)
        }

        pub fn delete_projector_image(&self, name: &str) -> Result<(), SdkError> {
            self.delete_image(
                b"ldbDeleteProjectorImage\0",
                "ldbDeleteProjectorImage",
                name,
            )
        }

        pub fn send_frame(
            &self,
            image_name: &str,
            points: &[SdkImagePoint],
            zones_zero_based: &[u8],
            rate: ScanRate,
        ) -> Result<(), SdkError> {
            self.require_ready()?;
            if points.len() > MAX_FRAME_POINTS {
                return Err(SdkError::InvalidArgument(format!(
                    "frame has {} points; BEYOND SDK maximum is {MAX_FRAME_POINTS}",
                    points.len()
                )));
            }

            let image_name = c_image_name(image_name)?;
            let count = i32::try_from(points.len())
                .map_err(|_| SdkError::InvalidArgument("frame point count exceeds i32".into()))?;
            let zones = zone_buffer(zones_zero_based)?;
            let rate = rate.sdk_value()?;
            let f: SendFrameFn = self.symbol(b"ldbSendFrameToImage\0", "ldbSendFrameToImage")?;

            let result = unsafe {
                f(
                    image_name.as_ptr(),
                    count,
                    points.as_ptr().cast::<c_void>(),
                    zones.as_ptr().cast::<c_void>(),
                    rate,
                )
            };
            if result <= 0 {
                return Err(SdkError::CallFailed("ldbSendFrameToImage"));
            }
            Ok(())
        }

        pub fn get_timecode_ms(&self) -> Result<i32, SdkError> {
            self.call_nonnegative(b"ldbGetTimeCode\0", "ldbGetTimeCode")
        }

        pub fn set_timecode_ms(&self, milliseconds: i32) -> Result<(), SdkError> {
            if milliseconds < 0 {
                return Err(SdkError::InvalidArgument(
                    "BEYOND timecode must be non-negative milliseconds".into(),
                ));
            }
            let f: SetIntFn = self.symbol(b"ldbSetTimeCode\0", "ldbSetTimeCode")?;
            if unsafe { f(milliseconds) } != milliseconds {
                return Err(SdkError::CallFailed("ldbSetTimeCode"));
            }
            Ok(())
        }

        pub fn set_midi_in(
            &self,
            command: u8,
            data1: u8,
            data2: u8,
            device_index: u8,
        ) -> Result<i32, SdkError> {
            if device_index > 3 {
                return Err(SdkError::InvalidArgument(
                    "BEYOND MIDI device pair index must be 0..=3".into(),
                ));
            }
            let f: MidiFn = self.symbol(b"ldbSetMidiIn\0", "ldbSetMidiIn")?;
            let result = unsafe { f(command, data1, data2, device_index) };
            if result < 0 {
                return Err(SdkError::CallFailed("ldbSetMidiIn"));
            }
            Ok(result)
        }

        pub fn set_midi_out(
            &self,
            command: u8,
            data1: u8,
            data2: u8,
            device_index: u8,
        ) -> Result<i32, SdkError> {
            if device_index > 3 {
                return Err(SdkError::InvalidArgument(
                    "BEYOND MIDI device pair index must be 0..=3".into(),
                ));
            }
            let f: MidiFn = self.symbol(b"ldbSetMidiOut\0", "ldbSetMidiOut")?;
            let result = unsafe { f(command, data1, data2, device_index) };
            if result < 0 {
                return Err(SdkError::CallFailed("ldbSetMidiOut"));
            }
            Ok(result)
        }

        pub fn set_dmx(&self, universe_index: u32, data: &[u8; 512]) -> Result<(), SdkError> {
            if universe_index > 1 {
                return Err(SdkError::InvalidArgument(
                    "BEYOND SDK DMX universe index must be 0 or 1".into(),
                ));
            }
            let f: SetBufferFn = self.symbol(b"ldbSetDmx\0", "ldbSetDmx")?;
            let result = unsafe { f(universe_index as i32, data.as_ptr().cast::<c_void>()) };
            if result <= 0 {
                return Err(SdkError::CallFailed("ldbSetDmx"));
            }
            Ok(())
        }

        pub fn set_channels(&self, channels: &[f32]) -> Result<(), SdkError> {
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
            let f: SetChannelsFn = self.symbol(b"ldbSetChannels\0", "ldbSetChannels")?;
            let result = unsafe { f(channels.as_ptr().cast::<c_void>(), channels.len() as i32) };
            if result <= 0 {
                return Err(SdkError::CallFailed("ldbSetChannels"));
            }
            Ok(())
        }

        pub fn timeline_play(&self) -> Result<(), SdkError> {
            self.require_window_call(b"ldbTimelinePlay\0", "ldbTimelinePlay")
        }

        pub fn timeline_stop(&self) -> Result<(), SdkError> {
            self.require_window_call(b"ldbTimelineStop\0", "ldbTimelineStop")
        }

        pub fn timeline_playing(&self) -> Result<bool, SdkError> {
            self.call_bool(b"ldbTimelineGetPlaying\0", "ldbTimelineGetPlaying")
        }

        pub fn timeline_position_ms(&self) -> Result<i32, SdkError> {
            self.call_nonnegative(b"ldbTimelineGetPos\0", "ldbTimelineGetPos")
        }

        pub fn timeline_duration_ms(&self) -> Result<i32, SdkError> {
            self.call_nonnegative(b"ldbTimelineGetDuration\0", "ldbTimelineGetDuration")
        }

        pub fn set_timeline_position_ms(&self, ms: i32) -> Result<(), SdkError> {
            let f: SetIntFn = self.symbol(b"ldbTimelineSetPos\0", "ldbTimelineSetPos")?;
            if unsafe { f(ms) } < 0 {
                return Err(SdkError::CallFailed("ldbTimelineSetPos"));
            }
            Ok(())
        }

        pub fn timeline_online(&self) -> Result<bool, SdkError> {
            self.call_bool(b"ldbTimelineGetOnline\0", "ldbTimelineGetOnline")
        }

        pub fn set_timeline_online(&self, enabled: bool) -> Result<(), SdkError> {
            let f: SetIntFn = self.symbol(b"ldbTimelineSetOnline\0", "ldbTimelineSetOnline")?;
            if unsafe { f(i32::from(enabled)) } < 0 {
                return Err(SdkError::CallFailed("ldbTimelineSetOnline"));
            }
            Ok(())
        }

        fn require_ready(&self) -> Result<(), SdkError> {
            if self.beyond_ready()? {
                Ok(())
            } else {
                Err(SdkError::BeyondNotReady)
            }
        }

        fn delete_image(
            &self,
            symbol: &'static [u8],
            label: &'static str,
            name: &str,
        ) -> Result<(), SdkError> {
            let name = c_image_name(name)?;
            let f: DeleteImageFn = self.symbol(symbol, label)?;
            if unsafe { f(name.as_ptr()) } <= 0 {
                return Err(SdkError::CallFailed(label));
            }
            Ok(())
        }

        fn require_success(
            &self,
            symbol: &'static [u8],
            label: &'static str,
        ) -> Result<(), SdkError> {
            if self.call_no_arg(symbol, label)? <= 0 {
                Err(SdkError::CallFailed(label))
            } else {
                Ok(())
            }
        }

        fn require_window_call(
            &self,
            symbol: &'static [u8],
            label: &'static str,
        ) -> Result<(), SdkError> {
            if self.call_no_arg(symbol, label)? < 0 {
                Err(SdkError::CallFailed(label))
            } else {
                Ok(())
            }
        }

        fn call_no_arg(&self, symbol: &'static [u8], label: &'static str) -> Result<i32, SdkError> {
            let f: NoArgFn = self.symbol(symbol, label)?;
            Ok(unsafe { f() })
        }

        fn call_nonnegative(
            &self,
            symbol: &'static [u8],
            label: &'static str,
        ) -> Result<i32, SdkError> {
            let value = self.call_no_arg(symbol, label)?;
            if value < 0 {
                Err(SdkError::CallFailed(label))
            } else {
                Ok(value)
            }
        }

        fn call_bool(&self, symbol: &'static [u8], label: &'static str) -> Result<bool, SdkError> {
            Ok(self.call_nonnegative(symbol, label)? != 0)
        }

        fn symbol<T: Copy>(&self, name: &'static [u8], label: &'static str) -> Result<T, SdkError> {
            unsafe {
                self.library
                    .get::<T>(name)
                    .map(|symbol| *symbol)
                    .map_err(|_| SdkError::MissingSymbol(label))
            }
        }
    }

    impl Drop for BeyondSdk {
        fn drop(&mut self) {
            if !self.initialized {
                return;
            }
            let destroy = unsafe { self.library.get::<NoArgFn>(b"ldbDestroy\0") };
            if let Ok(destroy) = destroy {
                unsafe {
                    destroy();
                }
            }
        }
    }
}

#[cfg(windows)]
pub use imp::BeyondSdk;

#[cfg(not(windows))]
pub struct BeyondSdk;

#[cfg(not(windows))]
impl BeyondSdk {
    pub fn load(_path: impl AsRef<Path>) -> Result<Self, SdkError> {
        Err(SdkError::UnsupportedPlatform)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdk_point_layout_matches_public_beyond_sdk_packed_record() {
        assert_eq!(std::mem::size_of::<SdkImagePoint>(), 20);
        assert_eq!(std::mem::align_of::<SdkImagePoint>(), 1);
    }

    #[test]
    fn windows_rgb_is_red_low_byte() {
        assert_eq!(pack_windows_rgb(0x11, 0x22, 0x33), 0x0033_2211);
    }

    #[test]
    fn normalized_point_maps_to_32k_space() {
        let point = SdkImagePoint::normalized(1.0, -1.0, 0.5, 255, 0, 0);
        let x = point.x;
        let y = point.y;
        let z = point.z;
        let color = point.color;
        assert_eq!(x, 32767.0);
        assert_eq!(y, -32767.0);
        assert_eq!(z, 16383.5);
        assert_eq!(color, 0x0000_00ff);
    }

    #[test]
    fn zones_become_one_based_and_zero_terminated() {
        let zones = zone_buffer(&[0, 1, 4]).unwrap();
        assert_eq!(&zones[..5], &[1, 2, 5, 0, 0]);
    }

    #[test]
    fn absolute_sample_rate_is_negative() {
        assert_eq!(
            ScanRate::PointsPerSecond(30_000).sdk_value().unwrap(),
            -30_000
        );
        assert_eq!(ScanRate::Percent(100).sdk_value().unwrap(), 100);
    }
}
