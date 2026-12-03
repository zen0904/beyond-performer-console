#[cfg(windows)]
#[path = "beyond_studio_bridge/midi_feedback.rs"]
mod midi_feedback;

#[cfg(windows)]
#[path = "beyond_studio_bridge/zone_ui.rs"]
mod zone_ui;

#[path = "beyond_studio_bridge/cue_native.rs"]
mod cue_native;

#[path = "beyond_studio_bridge/cue_mobo.rs"]
mod cue_mobo;

#[path = "beyond_studio_bridge/cue_memory.rs"]
mod cue_memory;

#[path = "beyond_studio_bridge/ui_menu.rs"]
mod ui_menu;


#[cfg(windows)]
use beyond_studio_core::{
    bam::apply_bam,
    framegen::build_frame,
    fx::apply_fx,
    native_sdk::NativeBeyondSdk,
    safety::apply_safety_geometry,
    sdk::{BeyondSdk, ScanRate, SdkError, SdkImagePoint},
};
use beyond_studio_core::{
    bam::BamMap,
    fb4::Fb4Client,
    framegen::{FrameSettings, ShapeObj},
    fx::FxNode,
    programmer::{
        LaserChange, ProgrammerCommand, ProgrammerEngine, ProgrammerResult, ProgrammerState,
    },
    projector::{projector_patch_commands, ProjectorPatch},
    safety::SafetyGeometry,
    showfile::{load_show, save_show},
    Backend, BeyondBackend, BeyondConfig, Capability, Command, Feature,
};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::Instant,
};
use std::{
    env, io,
    net::{TcpListener, TcpStream},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};
use tungstenite::{accept, Error as WsError, Message, WebSocket};

const PROTOCOL: &str = "beyond-studio/v1";

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum ClientPacket {
    Hello {
        #[serde(default)]
        client: Option<String>,
    },
    Command {
        #[serde(default)]
        request_id: Option<String>,
        command: Command,
    },
    SetObject {
        #[serde(default)]
        request_id: Option<String>,
        property: String,
        value: f32,
    },
    Subscribe {
        #[serde(default)]
        request_id: Option<String>,
        address: String,
        property: String,
    },
    ResetFeedback {
        #[serde(default)]
        request_id: Option<String>,
    },
    QueryTimecode {
        request_id: String,
    },
    QueryCue {
        request_id: String,
        page: u32,
        slot: u32,
        kind: CueQueryKind,
    },
    QueryNativeCueThumbnails {
        request_id: String,
        page: u32,
    },
    QueryNativeCueFrame {
        request_id: String,
        page: u32,
        slot: u32,
        time_ms: u32,
    },
    QueryNativeCueAnimatedPage {
        request_id: String,
        page: u32,
        slots: Vec<u32>,
        time_ms: u32,
        #[serde(default)]
        preview_slot: Option<u32>,
        #[serde(default)]
        positions: Vec<NativeAnimatedCuePosition>,
        #[serde(default)]
        known_hashes: Vec<NativeAnimatedCueHash>,
    },
    QueryNativeCueRawFrames {
        request_id: String,
        page: u32,
        slot: u32,
    },
    UpdateNativeCueFrame {
        request_id: String,
        page: u32,
        slot: u32,
        frame_index: u32,
        shapes: Vec<ShapeObj>,
        #[serde(default)]
        fx: Vec<FxNode>,
        #[serde(default)]
        bam: Option<BamMap>,
        #[serde(default)]
        safety: Option<SafetyGeometry>,
        #[serde(default)]
        time_seconds: f32,
        #[serde(default = "default_bpm")]
        bpm: f32,
        frame: FrameSettings,
    },
    ReplaceNativeCueFramePoints {
        request_id: String,
        page: u32,
        slot: u32,
        frame_index: u32,
        points: Vec<cue_memory::NativePoint>,
    },
    StoreNativeCueIlda {
        request_id: String,
        page: u32,
        slot: u32,
        name: String,
        frames: u16,
        fps: f32,
        #[serde(default)]
        start_time_seconds: f32,
        shapes: Vec<ShapeObj>,
        #[serde(default)]
        fx: Vec<FxNode>,
        #[serde(default = "default_bpm")]
        bpm: f32,
        frame: FrameSettings,
    },
    EncodeNativeCueIlda {
        request_id: String,
        name: String,
        frames: u16,
        fps: f32,
        #[serde(default)]
        start_time_seconds: f32,
        shapes: Vec<ShapeObj>,
        #[serde(default)]
        fx: Vec<FxNode>,
        #[serde(default = "default_bpm")]
        bpm: f32,
        frame: FrameSettings,
    },
    UpdateNativeCueAnimation {
        request_id: String,
        page: u32,
        slot: u32,
        #[serde(default)]
        start_time_seconds: f32,
        fps: f32,
        shapes: Vec<ShapeObj>,
        #[serde(default)]
        fx: Vec<FxNode>,
        #[serde(default)]
        bam: Option<BamMap>,
        #[serde(default)]
        safety: Option<SafetyGeometry>,
        #[serde(default = "default_bpm")]
        bpm: f32,
        frame: FrameSettings,
    },
    ListBeyondMenu {
        request_id: String,
    },
    SaveWorkspaceViaMenu {
        request_id: String,
    },
    RunBeyondMenu {
        request_id: String,
        item: String,
    },
    SaveNativeWorkspace {
        request_id: String,
    },
    SetNativeCuePoint {
        request_id: String,
        page: u32,
        slot: u32,
        frame: u32,
        point: u32,
        #[serde(flatten)]
        edit: cue_memory::NativePointEdit,
    },
    InsertNativeCuePoint {
        request_id: String,
        page: u32,
        slot: u32,
        frame: u32,
        point: u32,
    },
    DeleteNativeCuePoint {
        request_id: String,
        page: u32,
        slot: u32,
        frame: u32,
        point: u32,
    },
    QueryObject {
        request_id: String,
        property: String,
    },
    QueryNativeZoneCalibration {
        request_id: String,
        zone: u32,
    },
    QueryNativeZoneMesh {
        request_id: String,
        zone: u32,
    },
    SetNativeZoneUgc {
        request_id: String,
        zone: u32,
        field: String,
        value: f64,
    },
    SetNativeZoneMeshCorner {
        request_id: String,
        zone: u32,
        field: String,
        value: f64,
    },
    SetNativeZoneMeshNode {
        request_id: String,
        zone: u32,
        col: u32,
        row: u32,
        x: f32,
        y: f32,
    },
    SetNativeZoneMeshNodes {
        request_id: String,
        zone: u32,
        edits: Vec<cue_memory::NativeMeshEdit>,
    },
    SetNativeZoneMeshGridSize {
        request_id: String,
        zone: u32,
        size: u32,
    },
    SetNativeZoneProjector {
        request_id: String,
        zone: u32,
        projector_index: u32,
    },
    QueryNativeZoneBam {
        request_id: String,
        zone: u32,
    },
    QueryNativeZoneGeometry {
        request_id: String,
        zone: u32,
    },
    QueryNativeZoneDistribution {
        request_id: String,
        zone: u32,
    },
    SetNativeZoneDistribution {
        request_id: String,
        zone: u32,
        destination: String,
        enabled: bool,
    },
    SetCueBrightness {
        request_id: String,
        page: u32,
        slot: u32,
        brightness: f32,
    },
    SetCueCaption {
        request_id: String,
        page: u32,
        slot: u32,
        caption: String,
    },
    SetCueCaptionColor {
        request_id: String,
        page: u32,
        slot: u32,
        color: u32,
    },
    QueryProjector {
        request_id: String,
        id: u32,
    },
    SdkStatus {
        #[serde(default)]
        request_id: Option<String>,
    },
    SetTimecode {
        request_id: String,
        milliseconds: i32,
    },
    SdkMidiIn {
        request_id: String,
        command: u8,
        data1: u8,
        data2: u8,
        #[serde(default)]
        device_index: u8,
    },
    SdkMidiOut {
        request_id: String,
        command: u8,
        data1: u8,
        data2: u8,
        #[serde(default)]
        device_index: u8,
    },
    SdkDmx {
        request_id: String,
        universe_index: u32,
        data: Vec<u8>,
    },
    SdkChannels {
        request_id: String,
        values: Vec<f32>,
    },
    Fb4ColorLevels {
        request_id: String,
        host: String,
        serial: String,
        r: f32,
        g: f32,
        b: f32,
    },
    ProjectorPatch {
        request_id: String,
        id: u32,
        patch: ProjectorPatch,
    },
    StreamFrame {
        request_id: String,
        image_name: String,
        primary_zone: u32,
        zones: Vec<u32>,
        shapes: Vec<ShapeObj>,
        #[serde(default)]
        fx: Vec<FxNode>,
        #[serde(default)]
        bam: Option<BamMap>,
        #[serde(default)]
        safety: Option<SafetyGeometry>,
        #[serde(default)]
        time_seconds: f32,
        #[serde(default = "default_bpm")]
        bpm: f32,
        frame: FrameSettings,
    },
    PreviewFxFrame {
        request_id: String,
        shapes: Vec<ShapeObj>,
        #[serde(default)]
        fx: Vec<FxNode>,
        #[serde(default)]
        bam: Option<BamMap>,
        #[serde(default)]
        safety: Option<SafetyGeometry>,
        #[serde(default)]
        time_seconds: f32,
        #[serde(default = "default_bpm")]
        bpm: f32,
        frame: FrameSettings,
    },
    StartRender {
        request_id: String,
        render_id: String,
        image_name: String,
        primary_zone: u32,
        zones: Vec<u32>,
        shapes: Vec<ShapeObj>,
        #[serde(default)]
        fx: Vec<FxNode>,
        #[serde(default)]
        bam: Option<BamMap>,
        #[serde(default)]
        safety: Option<SafetyGeometry>,
        #[serde(default = "default_bpm")]
        bpm: f32,
        #[serde(default = "default_render_fps")]
        fps: f32,
        frame: FrameSettings,
    },
    StopRender {
        request_id: String,
        render_id: String,
    },
    DeleteSdkImage {
        request_id: String,
        image_name: String,
    },
    ListNativeWorkspaces {
        request_id: String,
    },
    ListShows {
        request_id: String,
    },
    SaveShow {
        request_id: String,
        path: String,
        state: serde_json::Value,
    },
    LoadShow {
        request_id: String,
        path: String,
    },
    LoadProgrammer {
        request_id: String,
        state: ProgrammerState,
    },
    ProgrammerCommand {
        request_id: String,
        command: ProgrammerCommand,
    },
    ProgrammerState {
        request_id: String,
    },
    Capabilities {
        #[serde(default)]
        request_id: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum CueQueryKind {
    Playing,
    Empty,
    CaptionColor,
    Caption,
    Brightness,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FxPreviewPoint {
    x: f32,
    y: f32,
    color: u32,
}

#[derive(Debug, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum ServerPacket {
    Hello {
        protocol: &'static str,
        backend: String,
        beyond_host: String,
        talk: bool,
        sdk: bool,
        capabilities: Vec<CapabilityItem>,
        native_cue_animation_writer: bool,
    },
    Ack {
        protocol: &'static str,
        request_id: Option<String>,
    },
    Error {
        protocol: &'static str,
        request_id: Option<String>,
        error: String,
    },
    Feedback {
        protocol: &'static str,
        items: Vec<beyond_studio_core::beyond::OscFeedback>,
    },
    NativeZoneBam {
        protocol: &'static str,
        request_id: String,
        zone: u32,
        enabled: Option<bool>,
        apply_to_cursor: Option<bool>,
        cursor_enabled: Option<bool>,
        bam_after_geometry: bool,
    },
    NativeZoneGeometry {
        protocol: &'static str,
        request_id: String,
        zone: u32,
        ugc_first: bool,
        correction_type: String,
    },
    NativeZoneCalibration {
        protocol: &'static str,
        request_id: String,
        zone: u32,
        ugc: serde_json::Value,
        mesh: serde_json::Value,
    },
    NativeZoneMesh {
        protocol: &'static str,
        request_id: String,
        zone: u32,
        cols: u32,
        rows: u32,
        points: Vec<cue_memory::NativeMeshPoint>,
    },
    NativeZoneDistribution {
        protocol: &'static str,
        request_id: String,
        zone: u32,
        destinations: Vec<String>,
    },
    NativeCuePlayers {
        protocol: &'static str,
        active_players: Vec<cue_mobo::NativeCuePlayer>,
    },
    NativeCueFrame {
        protocol: &'static str,
        request_id: String,
        page: u32,
        slot: u32,
        time_ms: u32,
        png_base64: String,
    },
    NativeCueAnimatedPage {
        protocol: &'static str,
        request_id: String,
        page: u32,
        time_ms: u32,
        images: Vec<cue_mobo::NativeCueAnimatedImage>,
        playheads: Vec<cue_memory::NativeCuePlayhead>,
    },
    BeyondMenu {
        protocol: &'static str,
        #[serde(rename = "requestId")]
        request_id: String,
        items: Vec<ui_menu::MenuItemInfo>,
    },
    WorkspaceSavedViaMenu {
        protocol: &'static str,
        #[serde(rename = "requestId")]
        request_id: String,
        path: String,
        bytes: u64,
        #[serde(rename = "beforeMs")]
        before_ms: u64,
        #[serde(rename = "afterMs")]
        after_ms: u64,
    },
    NativeWorkspaceSaved {
        protocol: &'static str,
        request_id: String,
        path: String,
        byte_length: u64,
    },
    NativeCueRawFrames {
        protocol: &'static str,
        request_id: String,
        page: u32,
        slot: u32,
        workspace: String,
        page_name: String,
        cue_name: String,
        frames: Vec<cue_memory::NativeRawFrame>,
    },
    NativeCueStored {
        protocol: &'static str,
        request_id: String,
        page: u32,
        slot: u32,
        frames: usize,
        points: usize,
    },
    NativeCueIldaEncoded {
        protocol: &'static str,
        request_id: String,
        data_base64: String,
        byte_length: usize,
        frames: usize,
        points: usize,
    },
    NativeCueAnimationUpdated {
        protocol: &'static str,
        request_id: String,
        page: u32,
        slot: u32,
        frames_written: usize,
        points_written: usize,
    },
    NativeCueThumbnails {
        protocol: &'static str,
        request_id: String,
        page: u32,
        page_count: u32,
        pages: Vec<String>,
        cues: Vec<cue_mobo::NativeCueInfo>,
        thumbnails: Vec<cue_native::NativeCueImage>,
        cue_mode: Option<String>,
        active_workspace_path: Option<String>,
        active_players: Option<Vec<cue_mobo::NativeCuePlayer>>,
    },
    FrameSent {
        protocol: &'static str,
        request_id: String,
        image_name: String,
        points: usize,
        visible_points: usize,
        blank_points: usize,
    },
    SdkStatus {
        protocol: &'static str,
        request_id: Option<String>,
        loaded: bool,
        transport: Option<String>,
        beyond_started: Option<bool>,
        beyond_ready: Option<bool>,
        dll_version: Option<i32>,
        beyond_version: Option<i32>,
        projector_count: Option<i32>,
        zone_count: Option<i32>,
        timecode_ms: Option<i32>,
        timeline_playing: Option<bool>,
        timeline_position_ms: Option<i32>,
        timeline_duration_ms: Option<i32>,
        timeline_online: Option<bool>,
        error: Option<String>,
    },
    FxFramePreview {
        protocol: &'static str,
        request_id: String,
        points: Vec<FxPreviewPoint>,
    },
    RenderState {
        protocol: &'static str,
        request_id: Option<String>,
        render_id: String,
        running: bool,
        frames: u64,
        fps: f32,
        error: Option<String>,
    },
    NativeWorkspaceList {
        protocol: &'static str,
        request_id: String,
        directory: String,
        names: Vec<String>,
    },
    ShowList {
        protocol: &'static str,
        request_id: String,
        directory: String,
        names: Vec<String>,
    },
    ShowSaved {
        protocol: &'static str,
        request_id: String,
        path: String,
        saved_at_unix_ms: u128,
    },
    ShowLoaded {
        protocol: &'static str,
        request_id: String,
        path: String,
        saved_at_unix_ms: u128,
        state: serde_json::Value,
    },
    ProgrammerState {
        protocol: &'static str,
        request_id: String,
        state: ProgrammerState,
        laser_changes: Vec<LaserChange>,
    },
    Capabilities {
        protocol: &'static str,
        request_id: Option<String>,
        capabilities: Vec<CapabilityItem>,
    },
}

#[derive(Clone, Debug, Serialize)]
struct CapabilityItem {
    feature: Feature,
    capability: Capability,
}

type SharedBackend = Arc<Mutex<BeyondBackend>>;
type SharedSdk = Arc<Mutex<Option<SdkRuntime>>>;
type SharedProgrammer = Arc<Mutex<Option<ProgrammerEngine>>>;
type Subscribers = Arc<Mutex<Vec<mpsc::Sender<String>>>>;

#[cfg(windows)]
enum SdkTransport {
    Native(NativeBeyondSdk),
    Dll(BeyondSdk),
}

#[cfg(windows)]
impl SdkTransport {
    fn name(&self) -> &'static str {
        match self {
            Self::Native(_) => "native-win32",
            Self::Dll(_) => "BEYONDIO.dll",
        }
    }

    fn protocol_version(&self) -> Result<i32, SdkError> {
        match self {
            Self::Native(sdk) => Ok(sdk.protocol_version()),
            Self::Dll(sdk) => sdk.dll_version(),
        }
    }

    fn beyond_started(&self) -> Result<bool, SdkError> {
        match self {
            Self::Native(sdk) => sdk.beyond_started(),
            Self::Dll(sdk) => sdk.beyond_started(),
        }
    }

    fn beyond_ready(&self) -> Result<bool, SdkError> {
        match self {
            Self::Native(sdk) => sdk.beyond_ready(),
            Self::Dll(sdk) => sdk.beyond_ready(),
        }
    }

    fn beyond_version(&self) -> Result<i32, SdkError> {
        match self {
            Self::Native(sdk) => sdk.beyond_version(),
            Self::Dll(sdk) => sdk.beyond_version(),
        }
    }

    fn projector_count(&self) -> Result<i32, SdkError> {
        match self {
            Self::Native(sdk) => sdk.projector_count(),
            Self::Dll(sdk) => sdk.projector_count(),
        }
    }

    fn zone_count(&self) -> Result<i32, SdkError> {
        match self {
            Self::Native(sdk) => sdk.zone_count(),
            Self::Dll(sdk) => sdk.zone_count(),
        }
    }

    fn enable_output(&self) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.enable_output(),
            Self::Dll(sdk) => sdk.enable_output(),
        }
    }

    fn disable_output(&self) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.disable_output(),
            Self::Dll(sdk) => sdk.disable_output(),
        }
    }

    fn blackout(&self) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.blackout(),
            Self::Dll(sdk) => sdk.blackout(),
        }
    }

    fn create_zone_image(&self, zone: u32, name: &str) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.create_zone_image(zone, name),
            Self::Dll(sdk) => sdk.create_zone_image(zone, name),
        }
    }

    fn delete_zone_image(&self, name: &str) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.delete_zone_image(name),
            Self::Dll(sdk) => sdk.delete_zone_image(name),
        }
    }

    fn send_frame(
        &self,
        name: &str,
        points: &[SdkImagePoint],
        zones: &[u8],
        rate: ScanRate,
    ) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.send_frame(name, points, zones, rate),
            Self::Dll(sdk) => sdk.send_frame(name, points, zones, rate),
        }
    }

    fn get_timecode_ms(&self) -> Result<i32, SdkError> {
        match self {
            Self::Native(sdk) => sdk.get_timecode_ms(),
            Self::Dll(sdk) => sdk.get_timecode_ms(),
        }
    }

    fn set_timecode_ms(&self, milliseconds: i32) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.set_timecode_ms(milliseconds),
            Self::Dll(sdk) => sdk.set_timecode_ms(milliseconds),
        }
    }

    fn set_midi_in(
        &self,
        command: u8,
        data1: u8,
        data2: u8,
        device_index: u8,
    ) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.set_midi_in(command, data1, data2, device_index),
            Self::Dll(sdk) => sdk
                .set_midi_in(command, data1, data2, device_index)
                .map(|_| ()),
        }
    }

    fn set_midi_out(
        &self,
        command: u8,
        data1: u8,
        data2: u8,
        device_index: u8,
    ) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.set_midi_out(command, data1, data2, device_index),
            Self::Dll(sdk) => sdk
                .set_midi_out(command, data1, data2, device_index)
                .map(|_| ()),
        }
    }

    fn set_dmx(&self, universe: u32, data: &[u8; 512]) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.set_dmx(universe, data),
            Self::Dll(sdk) => sdk.set_dmx(universe, data),
        }
    }

    fn set_channels(&self, values: &[f32]) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.set_channels(values),
            Self::Dll(sdk) => sdk.set_channels(values),
        }
    }

    fn timeline_play(&self) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.timeline_play(),
            Self::Dll(sdk) => sdk.timeline_play(),
        }
    }

    fn timeline_stop(&self) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.timeline_stop(),
            Self::Dll(sdk) => sdk.timeline_stop(),
        }
    }

    fn timeline_position_ms(&self) -> Result<i32, SdkError> {
        match self {
            Self::Native(sdk) => sdk.timeline_position_ms(),
            Self::Dll(sdk) => sdk.timeline_position_ms(),
        }
    }

    fn timeline_duration_ms(&self) -> Result<i32, SdkError> {
        match self {
            Self::Native(sdk) => sdk.timeline_duration_ms(),
            Self::Dll(sdk) => sdk.timeline_duration_ms(),
        }
    }

    fn set_timeline_position_ms(&self, milliseconds: i32) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.set_timeline_position_ms(milliseconds),
            Self::Dll(sdk) => sdk.set_timeline_position_ms(milliseconds),
        }
    }

    fn timeline_online(&self) -> Result<bool, SdkError> {
        match self {
            Self::Native(sdk) => sdk.timeline_online(),
            Self::Dll(sdk) => sdk.timeline_online(),
        }
    }

    fn set_timeline_online(&self, enabled: bool) -> Result<(), SdkError> {
        match self {
            Self::Native(sdk) => sdk.set_timeline_online(enabled),
            Self::Dll(sdk) => sdk.set_timeline_online(enabled),
        }
    }

    fn timeline_playing(&self) -> Result<bool, SdkError> {
        match self {
            Self::Native(sdk) => sdk.timeline_playing(),
            Self::Dll(sdk) => sdk.timeline_playing(),
        }
    }
}

#[cfg(windows)]
struct ActiveRender {
    image_name: String,
    sdk_zones: Vec<u8>,
    base_points: Vec<SdkImagePoint>,
    fx: Vec<FxNode>,
    bam: Option<BamMap>,
    safety: Option<SafetyGeometry>,
    bpm: f32,
    fps: f32,
    scan_rate: ScanRate,
    started_at: Instant,
    next_frame: Instant,
    frame_interval: Duration,
    frames: u64,
}

#[derive(Clone, Debug)]
struct RenderEvent {
    render_id: String,
    running: bool,
    frames: u64,
    fps: f32,
    error: Option<String>,
}

struct SdkRuntime {
    #[cfg(windows)]
    sdk: SdkTransport,
    #[cfg(windows)]
    zone_images: HashSet<String>,
    #[cfg(windows)]
    renders: HashMap<String, ActiveRender>,
}

impl SdkRuntime {
    fn try_load() -> Result<Option<Self>, String> {
        let mode = env::var("BEYOND_SDK").unwrap_or_else(|_| "auto".into());
        if matches!(mode.as_str(), "0" | "off" | "false") {
            return Ok(None);
        }

        #[cfg(windows)]
        {
            let sdk = if matches!(mode.as_str(), "dll" | "legacy-dll") {
                let path = env::var_os("BEYONDIO_PATH")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("BEYONDIO.dll"));
                SdkTransport::Dll(
                    BeyondSdk::load(&path).map_err(|e| format!("{} ({})", e, path.display()))?,
                )
            } else {
                SdkTransport::Native(NativeBeyondSdk::new())
            };

            return Ok(Some(Self {
                sdk,
                zone_images: HashSet::new(),
                renders: HashMap::new(),
            }));
        }

        #[cfg(not(windows))]
        {
            let _ = mode;
            Ok(None)
        }
    }

    fn stream_frame(
        &mut self,
        image_name: &str,
        primary_zone: u32,
        zones: &[u32],
        shapes: &[ShapeObj],
        fx: &[FxNode],
        bam: Option<&BamMap>,
        safety: Option<&SafetyGeometry>,
        time_seconds: f32,
        bpm: f32,
        settings: &FrameSettings,
    ) -> Result<FrameStats, String> {
        #[cfg(windows)]
        {
            let primary = logical_zone_to_sdk(primary_zone)?;
            let sdk_zones = if zones.is_empty() {
                vec![u8::try_from(primary)
                    .map_err(|_| format!("zone {primary_zone} exceeds SDK range"))?]
            } else {
                zones
                    .iter()
                    .copied()
                    .map(logical_zone_to_sdk)
                    .map(|v| {
                        v.and_then(|z| {
                            u8::try_from(z).map_err(|_| format!("zone {} exceeds SDK range", z + 1))
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?
            };

            let built = build_frame(shapes, settings).map_err(|e| e.to_string())?;
            let mut points =
                apply_fx(&built.points, fx, time_seconds, bpm).map_err(|e| e.to_string())?;
            if let Some(bam) = bam {
                apply_bam(&mut points, bam).map_err(|e| e.to_string())?;
            }
            if let Some(safety) = safety {
                apply_safety_geometry(&mut points, safety).map_err(|e| e.to_string())?;
            }

            if !self.zone_images.contains(image_name) {
                self.sdk
                    .create_zone_image(primary, image_name)
                    .map_err(|e| e.to_string())?;
                self.zone_images.insert(image_name.to_owned());
            }

            self.sdk
                .send_frame(image_name, &points, &sdk_zones, built.scan_rate)
                .map_err(|e| e.to_string())?;

            let visible_points = points
                .iter()
                .filter(|p| {
                    let color = p.color;
                    color != 0
                })
                .count();

            return Ok(FrameStats {
                points: points.len(),
                visible_points,
                blank_points: points.len().saturating_sub(visible_points),
            });
        }

        #[cfg(not(windows))]
        {
            let _ = (
                image_name,
                primary_zone,
                zones,
                shapes,
                fx,
                bam,
                safety,
                time_seconds,
                bpm,
                settings,
            );
            Err(
                "BEYOND SDK frame streaming is available only on the Windows bridge beside BEYOND"
                    .into(),
            )
        }
    }

    fn start_render(
        &mut self,
        render_id: &str,
        image_name: &str,
        primary_zone: u32,
        zones: &[u32],
        shapes: &[ShapeObj],
        fx: &[FxNode],
        bam: Option<&BamMap>,
        safety: Option<&SafetyGeometry>,
        bpm: f32,
        fps: f32,
        settings: &FrameSettings,
    ) -> Result<RenderEvent, String> {
        #[cfg(windows)]
        {
            let primary = logical_zone_to_sdk(primary_zone)?;
            let sdk_zones = if zones.is_empty() {
                vec![u8::try_from(primary)
                    .map_err(|_| format!("zone {primary_zone} exceeds SDK range"))?]
            } else {
                zones
                    .iter()
                    .copied()
                    .map(logical_zone_to_sdk)
                    .map(|v| {
                        v.and_then(|z| {
                            u8::try_from(z).map_err(|_| format!("zone {} exceeds SDK range", z + 1))
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?
            };

            let built = build_frame(shapes, settings).map_err(|e| e.to_string())?;
            let mut initial = apply_fx(&built.points, fx, 0.0, bpm).map_err(|e| e.to_string())?;
            if let Some(bam) = bam {
                apply_bam(&mut initial, bam).map_err(|e| e.to_string())?;
            }
            if let Some(safety) = safety {
                apply_safety_geometry(&mut initial, safety).map_err(|e| e.to_string())?;
            }

            if !self.zone_images.contains(image_name) {
                self.sdk
                    .create_zone_image(primary, image_name)
                    .map_err(|e| e.to_string())?;
                self.zone_images.insert(image_name.to_owned());
            }

            self.sdk
                .send_frame(image_name, &initial, &sdk_zones, built.scan_rate)
                .map_err(|e| e.to_string())?;

            // Replacing the same logical renderer restarts its phase from zero.
            let previous = self.renders.remove(render_id);
            if let Some(old) = previous {
                if old.image_name != image_name
                    && !self
                        .renders
                        .values()
                        .any(|r| r.image_name == old.image_name)
                {
                    let _ = self.sdk.delete_zone_image(&old.image_name);
                    self.zone_images.remove(&old.image_name);
                }
            }

            let fps = fps.clamp(1.0, 120.0);
            let animated = fx
                .iter()
                .any(|node| node.enabled && node.speed.abs() > f32::EPSILON);
            if !animated {
                return Ok(RenderEvent {
                    render_id: render_id.to_owned(),
                    running: false,
                    frames: 1,
                    fps,
                    error: None,
                });
            }

            let now = Instant::now();
            let frame_interval = Duration::from_secs_f32(1.0 / fps);
            self.renders.insert(
                render_id.to_owned(),
                ActiveRender {
                    image_name: image_name.to_owned(),
                    sdk_zones,
                    base_points: built.points,
                    fx: fx.to_vec(),
                    bam: bam.cloned(),
                    safety: safety.cloned(),
                    bpm,
                    fps,
                    scan_rate: built.scan_rate,
                    started_at: now,
                    next_frame: now + frame_interval,
                    frame_interval,
                    frames: 1,
                },
            );

            return Ok(RenderEvent {
                render_id: render_id.to_owned(),
                running: true,
                frames: 1,
                fps,
                error: None,
            });
        }

        #[cfg(not(windows))]
        {
            let _ = (
                render_id,
                image_name,
                primary_zone,
                zones,
                shapes,
                fx,
                bam,
                safety,
                bpm,
                fps,
                settings,
            );
            Err("continuous BEYOND SDK rendering is available only on the Windows bridge".into())
        }
    }

    fn stop_render(&mut self, render_id: &str) -> RenderEvent {
        #[cfg(windows)]
        {
            if let Some(render) = self.renders.remove(render_id) {
                return RenderEvent {
                    render_id: render_id.to_owned(),
                    running: false,
                    frames: render.frames,
                    fps: render.fps,
                    error: None,
                };
            }
        }

        RenderEvent {
            render_id: render_id.to_owned(),
            running: false,
            frames: 0,
            fps: 0.0,
            error: None,
        }
    }

    fn render_tick(&mut self) -> Vec<RenderEvent> {
        #[cfg(windows)]
        {
            let now = Instant::now();
            let due = self
                .renders
                .iter()
                .filter_map(|(id, render)| (render.next_frame <= now).then_some(id.clone()))
                .collect::<Vec<_>>();
            let mut events = Vec::new();
            let mut failed = Vec::new();

            for id in due {
                let Some(render) = self.renders.get_mut(&id) else {
                    continue;
                };
                let elapsed = now.duration_since(render.started_at).as_secs_f32();
                let frame = apply_fx(&render.base_points, &render.fx, elapsed, render.bpm)
                    .and_then(|mut points| {
                        if let Some(bam) = render.bam.as_ref() {
                            apply_bam(&mut points, bam).map_err(|e| {
                                beyond_studio_core::fx::FxError::Unsupported(e.to_string())
                            })?;
                        }
                        if let Some(safety) = render.safety.as_ref() {
                            apply_safety_geometry(&mut points, safety).map_err(|e| {
                                beyond_studio_core::fx::FxError::Unsupported(e.to_string())
                            })?;
                        }
                        Ok(points)
                    });

                let result = match frame {
                    Ok(points) => self
                        .sdk
                        .send_frame(
                            &render.image_name,
                            &points,
                            &render.sdk_zones,
                            render.scan_rate,
                        )
                        .map_err(|e| e.to_string()),
                    Err(e) => Err(e.to_string()),
                };

                if let Err(error) = result {
                    failed.push((id.clone(), error));
                    continue;
                }

                render.frames += 1;
                // Never try to "catch up" a backlog by flooding BEYOND. Missed frames
                // are dropped and the next deadline is scheduled from now.
                render.next_frame = now + render.frame_interval;
            }

            for (id, error) in failed {
                if let Some(render) = self.renders.remove(&id) {
                    events.push(RenderEvent {
                        render_id: id,
                        running: false,
                        frames: render.frames,
                        fps: render.fps,
                        error: Some(error),
                    });
                }
            }

            return events;
        }

        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }

    fn set_output_enabled(&mut self, enabled: bool) -> Result<(), String> {
        #[cfg(windows)]
        {
            if enabled {
                self.sdk.enable_output()
            } else {
                self.sdk.disable_output()
            }
            .map_err(|e| e.to_string())
        }

        #[cfg(not(windows))]
        {
            let _ = enabled;
            Err("BEYOND SDK output control is Windows-only".into())
        }
    }

    fn blackout(&mut self) -> Result<(), String> {
        #[cfg(windows)]
        {
            self.sdk.blackout().map_err(|e| e.to_string())
        }

        #[cfg(not(windows))]
        {
            Err("BEYOND SDK blackout is Windows-only".into())
        }
    }

    fn midi_in(
        &mut self,
        command: u8,
        data1: u8,
        data2: u8,
        device_index: u8,
    ) -> Result<(), String> {
        #[cfg(windows)]
        {
            self.sdk
                .set_midi_in(command, data1, data2, device_index)
                .map(|_| ())
                .map_err(|e| e.to_string())
        }

        #[cfg(not(windows))]
        {
            let _ = (command, data1, data2, device_index);
            Err("BEYOND SDK MIDI input injection is Windows-only".into())
        }
    }

    fn midi_out(
        &mut self,
        command: u8,
        data1: u8,
        data2: u8,
        device_index: u8,
    ) -> Result<(), String> {
        #[cfg(windows)]
        {
            self.sdk
                .set_midi_out(command, data1, data2, device_index)
                .map(|_| ())
                .map_err(|e| e.to_string())
        }

        #[cfg(not(windows))]
        {
            let _ = (command, data1, data2, device_index);
            Err("BEYOND SDK MIDI output injection is Windows-only".into())
        }
    }

    fn dmx(&mut self, universe_index: u32, data: &[u8]) -> Result<(), String> {
        #[cfg(windows)]
        {
            let frame: [u8; 512] = data.try_into().map_err(|_| {
                format!(
                    "BEYOND SDK DMX requires exactly 512 bytes, got {}",
                    data.len()
                )
            })?;
            self.sdk
                .set_dmx(universe_index, &frame)
                .map_err(|e| e.to_string())
        }

        #[cfg(not(windows))]
        {
            let _ = (universe_index, data);
            Err("BEYOND SDK DMX injection is Windows-only".into())
        }
    }

    fn channels(&mut self, values: &[f32]) -> Result<(), String> {
        #[cfg(windows)]
        {
            self.sdk.set_channels(values).map_err(|e| e.to_string())
        }

        #[cfg(not(windows))]
        {
            let _ = values;
            Err("BEYOND SDK channel injection is Windows-only".into())
        }
    }

    fn set_timecode_ms(&mut self, milliseconds: i32) -> Result<(), String> {
        #[cfg(windows)]
        {
            self.sdk
                .set_timecode_ms(milliseconds)
                .map_err(|e| e.to_string())
        }

        #[cfg(not(windows))]
        {
            let _ = milliseconds;
            Err("BEYOND SDK timecode write is Windows-only".into())
        }
    }

    fn execute_timeline(
        &mut self,
        action: &beyond_studio_core::TimelineAction,
    ) -> Result<bool, String> {
        #[cfg(windows)]
        {
            use beyond_studio_core::TimelineAction;
            match action {
                TimelineAction::Play => {
                    self.sdk.timeline_play().map_err(|e| e.to_string())?;
                    Ok(true)
                }
                TimelineAction::Stop => {
                    self.sdk.timeline_stop().map_err(|e| e.to_string())?;
                    Ok(true)
                }
                TimelineAction::SetPosition(seconds) => {
                    let ms = (*seconds * 1000.0).round() as i32;
                    self.sdk
                        .set_timeline_position_ms(ms)
                        .map_err(|e| e.to_string())?;
                    Ok(true)
                }
                TimelineAction::QuickSave => Ok(false),
                TimelineAction::EnableTimecode(enabled) => {
                    self.sdk
                        .set_timeline_online(*enabled)
                        .map_err(|e| e.to_string())?;
                    Ok(true)
                }
            }
        }

        #[cfg(not(windows))]
        {
            let _ = action;
            Ok(false)
        }
    }

    fn delete_zone_image(&mut self, image_name: &str) -> Result<(), String> {
        #[cfg(windows)]
        {
            self.sdk
                .delete_zone_image(image_name)
                .map_err(|e| e.to_string())?;
            self.zone_images.remove(image_name);
            return Ok(());
        }

        #[cfg(not(windows))]
        {
            let _ = image_name;
            Err("BEYOND SDK image deletion is Windows-only".into())
        }
    }

    fn status_packet(&self, request_id: Option<String>) -> ServerPacket {
        #[cfg(windows)]
        {
            let mut errors = Vec::new();
            let beyond_started = capture(&mut errors, || self.sdk.beyond_started());
            let beyond_ready = capture(&mut errors, || self.sdk.beyond_ready());
            let dll_version = capture(&mut errors, || self.sdk.protocol_version());
            let beyond_version = capture(&mut errors, || self.sdk.beyond_version());
            let projector_count = capture(&mut errors, || self.sdk.projector_count());
            let zone_count = capture(&mut errors, || self.sdk.zone_count());
            let timecode_ms = capture(&mut errors, || self.sdk.get_timecode_ms());
            let timeline_playing = capture(&mut errors, || self.sdk.timeline_playing());
            let timeline_position_ms = capture(&mut errors, || self.sdk.timeline_position_ms());
            let timeline_duration_ms = capture(&mut errors, || self.sdk.timeline_duration_ms());
            let timeline_online = capture(&mut errors, || self.sdk.timeline_online());
            return ServerPacket::SdkStatus {
                protocol: PROTOCOL,
                request_id,
                loaded: true,
                transport: Some(self.sdk.name().into()),
                beyond_started,
                beyond_ready,
                dll_version,
                beyond_version,
                projector_count,
                zone_count,
                timecode_ms,
                timeline_playing,
                timeline_position_ms,
                timeline_duration_ms,
                timeline_online,
                error: if errors.is_empty() {
                    None
                } else {
                    Some(errors.join("; "))
                },
            };
        }

        #[cfg(not(windows))]
        {
            ServerPacket::SdkStatus {
                protocol: PROTOCOL,
                request_id,
                loaded: false,
                transport: None,
                beyond_started: None,
                beyond_ready: None,
                dll_version: None,
                beyond_version: None,
                projector_count: None,
                zone_count: None,
                timecode_ms: None,
                timeline_playing: None,
                timeline_position_ms: None,
                timeline_duration_ms: None,
                timeline_online: None,
                error: Some("BEYONDIO.dll is Windows-only".into()),
            }
        }
    }
}

#[cfg(windows)]
fn capture<T>(
    errors: &mut Vec<String>,
    f: impl FnOnce() -> Result<T, beyond_studio_core::sdk::SdkError>,
) -> Option<T> {
    match f() {
        Ok(v) => Some(v),
        Err(e) => {
            errors.push(e.to_string());
            None
        }
    }
}

#[cfg(windows)]
fn logical_zone_to_sdk(logical_zone: u32) -> Result<u32, String> {
    logical_zone
        .checked_sub(1)
        .ok_or_else(|| "zone ids are one-based and must be >= 1".into())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeAnimatedCuePosition {
    slot: u32,
    time_ms: u32,
}
#[derive(Debug, Deserialize)]
struct NativeAnimatedCueHash {
    slot: u32,
    hash: String,
}


#[derive(Clone, Copy)]
struct FrameStats {
    points: usize,
    visible_points: usize,
    blank_points: usize,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let beyond_host = env::var("BEYOND_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let bridge_port = env_u16("BEYOND_BRIDGE_PORT", 8766);
    let config = BeyondConfig {
        host: beyond_host.clone(),
        osc_port: env_u16("BEYOND_OSC_PORT", 8000),
        local_osc_port: env_u16("BEYOND_FEEDBACK_PORT", 9000),
        talk_tcp_port: env_u16("BEYOND_TALK_PORT", 16063),
        ..BeyondConfig::default()
    };

    let mut backend = BeyondBackend::connect(config)?;
    let talk_mode = env::var("BEYOND_TALK").unwrap_or_else(|_| "auto".into());
    let talk_enabled = if matches!(talk_mode.as_str(), "0" | "off" | "false") {
        false
    } else {
        match backend.enable_talk() {
            Ok(()) => true,
            Err(e) => {
                eprintln!(
                    "BEYOND Talk unavailable at {}:{} ({e}); OSC controls remain available",
                    beyond_host,
                    env_u16("BEYOND_TALK_PORT", 16063)
                );
                false
            }
        }
    };

    let sdk_runtime = match SdkRuntime::try_load() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("BEYOND SDK unavailable: {e}; frame streaming stays disabled");
            None
        }
    };
    let sdk_enabled = sdk_runtime.is_some();

    let backend = Arc::new(Mutex::new(backend));
    let sdk = Arc::new(Mutex::new(sdk_runtime));
    let programmer: SharedProgrammer = Arc::new(Mutex::new(None));
    let subscribers: Subscribers = Arc::new(Mutex::new(Vec::new()));
    spawn_feedback_pump(backend.clone(), subscribers.clone());
    spawn_render_pump(sdk.clone(), subscribers.clone());
    spawn_cueplayers_pump(beyond_host.clone(), subscribers.clone());
    #[cfg(windows)]
    midi_feedback::spawn(subscribers.clone());

    let listener = TcpListener::bind(("0.0.0.0", bridge_port))?;
    println!(
        "BEYOND Studio bridge ws://0.0.0.0:{bridge_port} -> {} (OSC {}, feedback {}, Talk {}, SDK {})",
        beyond_host,
        env_u16("BEYOND_OSC_PORT", 8000),
        env_u16("BEYOND_FEEDBACK_PORT", 9000),
        if talk_enabled { "connected" } else { "offline" },
        if sdk_enabled { "loaded" } else { "offline" }
    );

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let backend = backend.clone();
                let sdk = sdk.clone();
                let programmer = programmer.clone();
                let subscribers = subscribers.clone();
                let host = beyond_host.clone();
                thread::spawn(move || {
                    if let Err(e) =
                        serve_client(stream, backend, sdk, programmer, subscribers, host)
                    {
                        eprintln!("bridge client ended: {e}");
                    }
                });
            }
            Err(e) => eprintln!("bridge accept failed: {e}"),
        }
    }
    Ok(())
}

fn serve_client(
    stream: TcpStream,
    backend: SharedBackend,
    sdk: SharedSdk,
    programmer: SharedProgrammer,
    subscribers: Subscribers,
    beyond_host: String,
) -> Result<(), Box<dyn std::error::Error>> {
    stream.set_nodelay(true)?;
    let mut ws = accept(stream)?;
    ws.get_mut()
        .set_read_timeout(Some(Duration::from_millis(40)))?;

    let (tx, rx) = mpsc::channel::<String>();
    subscribers.lock().unwrap().push(tx);
    send_packet(&mut ws, &hello_packet(&backend, &sdk, beyond_host.clone()))?;

    // SDK renders this client started. They keep sending frames to BEYOND until
    // stopped, and BEYOND's own Blackout does not remove them, so a client that
    // disappears (page closed, network lost, crash) must not leave them running.
    let mut owned_renders: Vec<(String, String)> = Vec::new();
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
    loop {
        while let Ok(out) = rx.try_recv() {
            ws.send(Message::Text(out.into()))?;
        }

        match ws.read() {
            Ok(Message::Text(text)) => {
                if text.contains("\"startRender\"") {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                        if v["type"] == "startRender" {
                            if let (Some(r), Some(i)) = (v["renderId"].as_str(), v["imageName"].as_str()) {
                                if !owned_renders.iter().any(|(x, _)| x == r) {
                                    owned_renders.push((r.to_owned(), i.to_owned()));
                                }
                            }
                        }
                    }
                }
                if let Some(packet) =
                    handle_packet(&text, &backend, &sdk, &programmer, &beyond_host)
                {
                    send_packet(&mut ws, &packet)?;
                }
            }
            Ok(Message::Ping(data)) => ws.send(Message::Pong(data))?,
            Ok(Message::Close(_)) => {
                let _ = ws.close(None);
                break;
            }
            Ok(_) => {}
            Err(WsError::Io(e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(WsError::ConnectionClosed | WsError::AlreadyClosed) => break,
            Err(e) => return Err(Box::new(e)),
        }
    }
    Ok(())
    })();
    for (render_id, image_name) in owned_renders {
        if let Ok(mut guard) = sdk.lock() {
            if let Some(runtime) = guard.as_mut() {
                let _ = runtime.stop_render(&render_id);
                let _ = runtime.delete_zone_image(&image_name);
            }
        }
    }
    result
}

fn build_ilda_bytes(
    name: &str, frames: u16, fps: f32, start_time_seconds: f32,
    shapes: &[ShapeObj], fx: &[FxNode], bpm: f32,
    frame: &FrameSettings,
) -> Result<(Vec<u8>, usize), String> {
    if !fps.is_finite() || fps <= 0.0 || !start_time_seconds.is_finite() {
        return Err("Invalid ILDA animation FPS/time".into());
    }
    let built = beyond_studio_core::framegen::build_frame(shapes, frame)
        .map_err(|e| e.to_string())?;
    let generated: Vec<Vec<beyond_studio_core::sdk::SdkImagePoint>> =
        (0..frames).map(|i| beyond_studio_core::fx::apply_fx(
            &built.points, fx, start_time_seconds + f32::from(i) / fps, bpm,
        ).map_err(|e| e.to_string())).collect::<Result<_, _>>()?;
    let total_points = generated.iter().map(Vec::len).sum();
    let bytes = beyond_studio_core::ilda::encode_truecolor_2d(&generated, name)?;
    Ok((bytes, total_points))
}

fn native_points_from_base(
    base: &[beyond_studio_core::sdk::SdkImagePoint],
    fx: &[FxNode],
    bam: Option<&BamMap>,
    safety: Option<&SafetyGeometry>,
    time_seconds: f32,
    bpm: f32,
) -> Result<Vec<cue_memory::NativePoint>, String> {
    let mut scan = beyond_studio_core::fx::apply_fx(base, fx, time_seconds, bpm)
        .map_err(|e| e.to_string())?;
    if let Some(bam) = bam {
        beyond_studio_core::bam::apply_bam(&mut scan, bam)
            .map_err(|e| e.to_string())?;
    }
    if let Some(safety) = safety {
        beyond_studio_core::safety::apply_safety_geometry(&mut scan, safety)
            .map_err(|e| e.to_string())?;
    }
    Ok(scan.into_iter().map(|p| {
        let rgb = p.color & 0x00ff_ffff;
        cue_memory::NativePoint {
            // SDK coordinates use ±32767; native Pangolin 0x65 uses ±8000.
            x: f64::from(p.x) / 4.096,
            y: f64::from(p.y) / 4.096,
            z: f64::from(p.z) / 4.096,
            r: rgb as u8,
            g: (rgb >> 8) as u8,
            b: (rgb >> 16) as u8,
            blanked: rgb == 0,
        }
    }).collect())
}

fn update_native_cue_animation(
    page: u32, slot: u32, start_time_seconds: f32, fps: f32,
    shapes: &[ShapeObj], fx: &[FxNode], bam: Option<&BamMap>,
    safety: Option<&SafetyGeometry>, bpm: f32, frame: &FrameSettings,
) -> Result<(usize, usize), String> {
    if !fps.is_finite() || fps <= 0.0 || !start_time_seconds.is_finite() {
        return Err("Native Cue animation sampling FPS/time invalid".into());
    }
    // Existing BEYOND TBoxEx frames are reused. No new Cue or frame is
    // synthesized in its native object tree by this operation.
    let existing = cue_memory::read_native_raw_cue(page, slot)?;
    if existing.frames.is_empty() {
        return Err("Native BEYOND Cue has no existing animation Frames".into());
    }
    if existing.frames.iter().any(|f|
        f.format != 0x65 || f.point_count == 0 || f.points.len() != f.point_count as usize
    ) {
        return Err("Native Cue contains non-vector Frames; cannot bake animation".into());
    }
    let built = beyond_studio_core::framegen::build_frame(shapes, frame)
        .map_err(|e| e.to_string())?;
    // Build every time-sampled scan frame before changing original memory.
    let generated = (0..existing.frames.len()).map(|i|
        native_points_from_base(&built.points, fx, bam, safety,
            start_time_seconds + i as f32 / fps, bpm)
    ).collect::<Result<Vec<_>, _>>()?;
    let mut written = 0usize;
    let mut points_written = 0usize;
    for (index, points) in generated.iter().enumerate() {
        if let Err(e) = cue_memory::replace_native_cue_frame(
            page, slot, index as u32 + 1, points.clone(),
        ) {
            let mut restore_errors = Vec::new();
            for previous in (0..written).rev() {
                if let Err(reason) = cue_memory::replace_native_cue_frame(
                    page, slot, previous as u32 + 1,
                    existing.frames[previous].points.clone(),
                ) {
                    restore_errors.push(format!("Frame {}: {}", previous + 1, reason));
                }
            }
            return Err(format!("Native Cue Frame {} write failed: {}{}",
                index + 1, e, if restore_errors.is_empty() { String::new() }
                else { format!("; recovery failed: {}", restore_errors.join("; ")) }));
        }
        written += 1;
        points_written += points.len();
    }
    // An ACK is not sufficient. Re-read the original running BEYOND Frame
    // list and compare every sampled scan point in its native precision.
    let verified = cue_memory::read_native_raw_cue(page, slot).and_then(|actual| {
        for (frame_index, expected) in generated.iter().enumerate() {
            let actual_frame = actual.frames.get(frame_index)
                .ok_or_else(|| format!("BEYOND Frame {} missing", frame_index + 1))?;
            if actual_frame.points.len() != expected.len() {
                return Err(format!("BEYOND Frame {} point count mismatched", frame_index + 1));
            }
            for (point_index, (a, b)) in actual_frame.points.iter().zip(expected).enumerate() {
                if (a.x-b.x).abs() > 0.25 || (a.y-b.y).abs() > 0.25 ||
                    (a.z-b.z).abs() > 0.25 || a.r != b.r || a.g != b.g ||
                    a.b != b.b || a.blanked != b.blanked {
                    return Err(format!("BEYOND Frame {} point {} readback differs",
                        frame_index + 1, point_index + 1));
                }
            }
        }
        Ok(())
    });
    if let Err(e) = verified {
        let mut failed = Vec::new();
        for (i, old) in existing.frames.iter().enumerate() {
            if let Err(error) = cue_memory::replace_native_cue_frame(
                page, slot, i as u32 + 1, old.points.clone(),
            ) { failed.push(format!("{}: {}", i + 1, error)); }
        }
        return Err(format!("Native animation readback failed: {}{}",
            e, if failed.is_empty() { String::new() }
            else { format!("; recovery failed at Frames {}", failed.join(", ")) }));
    }
    Ok((written, points_written))
}

fn handle_packet(
    raw: &str,
    backend: &SharedBackend,
    sdk: &SharedSdk,
    programmer: &SharedProgrammer,
    beyond_host: &str,
) -> Option<ServerPacket> {
    let value: serde_json::Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(e) => return Some(error_packet(None, format!("invalid JSON: {e}"))),
    };

    if let Some(protocol) = value.get("protocol").and_then(|v| v.as_str()) {
        if protocol != PROTOCOL {
            let request_id = value
                .get("requestId")
                .or_else(|| value.get("request_id"))
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned);
            return Some(error_packet(
                request_id,
                format!("unsupported protocol {protocol}"),
            ));
        }
    }

    let packet: ClientPacket = match serde_json::from_value(value) {
        Ok(p) => p,
        Err(e) => return Some(error_packet(None, format!("invalid packet: {e}"))),
    };

    match packet {
        ClientPacket::Hello { client } => {
            if let Some(client) = client {
                eprintln!("client hello: {client}");
            }
            Some(hello_packet(backend, sdk, beyond_host.to_owned()))
        }
        ClientPacket::Command {
            request_id,
            command,
        } => {
            if let Command::Timeline(action) = &command {
                let sdk_result = {
                    let mut guard = sdk.lock().unwrap();
                    match guard.as_mut() {
                        Some(runtime) => runtime.execute_timeline(action),
                        None => Ok(false),
                    }
                };
                match sdk_result {
                    Ok(true) => {
                        return Some(ServerPacket::Ack {
                            protocol: PROTOCOL,
                            request_id,
                        });
                    }
                    Err(e) => return Some(error_packet(request_id, e)),
                    Ok(false) => {}
                }
            }

            let sdk_safety = {
                let mut guard = sdk.lock().unwrap();
                match (guard.as_mut(), &command) {
                    (Some(runtime), Command::SetOutputEnabled(enabled)) => {
                        Some(runtime.set_output_enabled(*enabled))
                    }
                    (Some(runtime), Command::SetBlackout(true)) => Some(runtime.blackout()),
                    _ => None,
                }
            };
            if let Some(result) = sdk_safety {
                return match result {
                    Ok(()) => Some(ServerPacket::Ack {
                        protocol: PROTOCOL,
                        request_id,
                    }),
                    Err(e) => Some(error_packet(request_id, e)),
                };
            }

            match backend.lock().unwrap().send(&command) {
                Ok(_) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id,
                }),
                Err(e) => Some(error_packet(request_id, format!("{e:?}"))),
            }
        }
        ClientPacket::SetObject {
            request_id,
            property,
            value,
        } => match backend.lock().unwrap().set_object_f32(&property, value) {
            Ok(()) => Some(ServerPacket::Ack {
                protocol: PROTOCOL,
                request_id,
            }),
            Err(e) => Some(error_packet(request_id, format!("{e:?}"))),
        },
        ClientPacket::Subscribe {
            request_id,
            address,
            property,
        } => {
            match backend
                .lock()
                .unwrap()
                .register_feedback(&address, &property)
            {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id,
                }),
                Err(e) => Some(error_packet(request_id, format!("{e:?}"))),
            }
        }
        ClientPacket::ResetFeedback { request_id } => {
            match backend.lock().unwrap().reset_feedback() {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id,
                }),
                Err(e) => Some(error_packet(request_id, format!("{e:?}"))),
            }
        }
        ClientPacket::QueryTimecode { request_id } => {
            let address = query_address(&request_id);
            match backend.lock().unwrap().query_timecode(&address) {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), format!("{e:?}"))),
            }
        }
        ClientPacket::QueryCue {
            request_id,
            page,
            slot,
            kind,
        } => {
            let address = query_address(&request_id);
            let result = {
                let mut backend = backend.lock().unwrap();
                match kind {
                    CueQueryKind::Playing => backend.query_cue_playing(&address, page, slot),
                    CueQueryKind::Empty => backend.query_cue_empty(&address, page, slot),
                    CueQueryKind::CaptionColor => {
                        backend.query_cue_caption_color(&address, page, slot)
                    }
                    CueQueryKind::Caption => {
                        if page == 0 || slot == 0 || slot > 256 {
                            Err(beyond_studio_core::SendError::Transport(
                                "Cue page/slot out of range".into(),
                            ))
                        } else {
                            backend.query_object(
                                &address,
                                &format!("WS.{}.{}.Caption", page - 1, slot - 1),
                            )
                        }
                    }
                    CueQueryKind::Brightness => {
                        if page == 0 || slot == 0 {
                            Err(beyond_studio_core::SendError::Transport(
                                "Cue page and slot are one-based".into(),
                            ))
                        } else {
                            backend.query_object(
                                &address,
                                &format!("WS.{}.{}.Brightness", page - 1, slot - 1),
                            )
                        }
                    }
                }
            };
            match result {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), format!("{e:?}"))),
            }
        }
        ClientPacket::QueryNativeCueThumbnails { request_id, page } => {
            match cue_mobo::read_page(page, beyond_host) {
                Ok(live) => Some(ServerPacket::NativeCueThumbnails {
                    protocol: PROTOCOL,
                    request_id,
                    page,
                    page_count: live.page_count,
                    pages: live.pages,
                    cues: live.cues,
                    thumbnails: live.thumbnails,
                    cue_mode: live.cue_mode,
                    active_workspace_path: live.active_workspace_path,
                    active_players: live.active_players,
                }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::QueryNativeCueFrame {
            request_id, page, slot, time_ms,
        } => match cue_mobo::read_cue_frame(page, slot, time_ms, beyond_host) {
            Ok(png_base64) => Some(ServerPacket::NativeCueFrame {
                protocol: PROTOCOL, request_id, page, slot, time_ms, png_base64,
            }),
            Err(error) => Some(error_packet(Some(request_id), error)),
        },
        ClientPacket::QueryNativeCueAnimatedPage {
            request_id, page, slots, time_ms, preview_slot, positions, known_hashes,
        } => {
            // Prefer BEYOND's own per-Cue Player time over the old frontend
            // estimated clock. If native memory is briefly unavailable, the
            // existing estimated preview still operates.
            let native = cue_memory::read_native_cue_playheads().unwrap_or_default();
            let mut times: std::collections::HashMap<u32,u32> =
                positions.into_iter().map(|item| (item.slot, item.time_ms)).collect();
            for player in &native {
                if player.page == page {
                    times.insert(player.slot, player.time_ms);
                }
            }
            match cue_mobo::read_animated_page(
                page, &slots, time_ms, preview_slot, &times,
                &known_hashes.into_iter().map(|item| (item.slot, item.hash)).collect(),
                beyond_host,
            ) {
                Ok(images) => Some(ServerPacket::NativeCueAnimatedPage {
                    protocol: PROTOCOL, request_id, page, time_ms, images,
                    playheads: native.into_iter().filter(|p| p.page == page
                        && slots.contains(&p.slot)).collect(),
                }),
                Err(error) => Some(error_packet(Some(request_id), error)),
            }
        },
        ClientPacket::QueryNativeCueRawFrames { request_id, page, slot } => {
            match cue_memory::read_native_raw_cue(page, slot) {
                Ok(raw) => Some(ServerPacket::NativeCueRawFrames {
                    protocol: PROTOCOL,
                    request_id,
                    page,
                    slot,
                    workspace: raw.workspace,
                    page_name: raw.page_name,
                    cue_name: raw.cue_name,
                    frames: raw.frames,
                }),
                Err(error) => Some(error_packet(Some(request_id), error)),
            }
        }
        ClientPacket::UpdateNativeCueFrame {
            request_id, page, slot, frame_index, shapes, fx, bam, safety,
            time_seconds, bpm, frame,
        } => {
            // Generate the identical Rust scanning vector stream used by the
            // BEYOND SDK image, then persist one selected native TBoxEx Frame.
            // Dynamic FX are sampled at time_seconds; a single Frame cannot
            // represent a complete native animated Cue.
            let result = (|| -> Result<usize, String> {
                let built = beyond_studio_core::framegen::build_frame(&shapes, &frame)
                    .map_err(|e| e.to_string())?;
                let points = native_points_from_base(
                    &built.points, &fx, bam.as_ref(), safety.as_ref(), time_seconds, bpm,
                )?;
                let size = points.len();
                cue_memory::replace_native_cue_frame(page, slot, frame_index, points)?;
                Ok(size)
            })();
            match result {
                Ok(_) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL, request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::StoreNativeCueIlda {
            request_id, page, slot, name, frames, fps, start_time_seconds,
            shapes, fx, bpm, frame,
        } => {
            #[cfg(windows)]
            let result = (|| -> Result<(usize, usize), String> {
                // LoadCue cannot create a Cue in an empty cell: BEYOND then loads
                // into whatever Cue was focused before. Store therefore replaces
                // an EXISTING (placeholder) Cue, selected by its unique page name,
                // and proves afterwards that no other cell in any page changed.
                let before = cue_mobo::snapshot_pages(beyond_host)?;
                let (page_name, cells) = before.get(page as usize - 1)
                    .ok_or("BEYOND page does not exist")?;
                if before.iter().filter(|(n, _)| n == page_name).count() != 1 {
                    return Err(format!("Page name \"{page_name}\" is not unique; rename the page before storing"));
                }
                let target_empty = match cells.get(slot as usize - 1) {
                    Some((_, empty)) => *empty,
                    None => return Err("BEYOND cell does not exist".into()),
                };
                let template = cells.iter().position(|(_, e)| !*e).map(|i| i as u32 + 1);
                let page_name = page_name.clone();
                if target_empty {
                    // BEYOND cannot import into an empty cell. Copy an existing Cue of the same page
                    // with BEYOND's own Edit > Copy cue / Paste cue, then replace its content.
                    let template = template.ok_or("This page has no Cue to copy; put any Cue on the page first")?;
                    let sel = |b: &mut beyond_studio_core::beyond::BeyondBackend, s: u32, on: u8| -> Result<(), String> {
                        b.grid_script(&[format!("SelectCue {page},{s},{on}")]).map_err(|e| format!("{e:?}"))
                    };
                    {
                        let mut b = backend.lock().map_err(|e| e.to_string())?;
                        b.grid_script(&["SelectGrid 1".into(), format!("SelectPageName \"{page_name}\"")])
                            .map_err(|e| format!("{e:?}"))?;
                        // "Marked" cells (the sigma in a cell's corner) make BEYOND ask whether to paste into
                        // all marked Cues, so clear every mark on this page first.
                        for c in 1..=cells.len() as u32 { sel(&mut b, c, 0)?; }
                        b.grid_script(&[format!("FocusCellIndex {template}")]).map_err(|e| format!("{e:?}"))?;
                        sel(&mut b, template, 1)?;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    ui_menu::run("Edit/Copy cue")?;
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    {
                        let mut b = backend.lock().map_err(|e| e.to_string())?;
                        sel(&mut b, template, 0)?;
                        b.grid_script(&[format!("FocusCellIndex {slot}")]).map_err(|e| format!("{e:?}"))?;
                        sel(&mut b, slot, 1)?;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    ui_menu::run("Edit/Paste cue")?;
                    std::thread::sleep(std::time::Duration::from_millis(700));
                    if ui_menu::close_dialogs("Paste multiple cue")? > 0 {
                        return Err("BEYOND asked to paste into several marked Cues; cancelled it. Unmark other Cues (sigma) and try again".into());
                    }
                    let mut pasted = false;
                    for _ in 0..30 {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        let now = cue_mobo::snapshot_pages(beyond_host)?;
                        if now.get(page as usize - 1).and_then(|(_, c)| c.get(slot as usize - 1)).is_some_and(|(_, e)| !*e) { pasted = true; break; }
                    }
                    if let Ok(mut b) = backend.lock() { let _ = sel(&mut b, slot, 0); }
                    if !pasted { return Err("Paste cue did not fill the empty cell".into()); }
                }
                let (bytes, _expected_points) = build_ilda_bytes(
                    &name, frames, fps, start_time_seconds, &shapes, &fx, bpm, &frame,
                )?;
                let nonce = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|e| e.to_string())?.as_nanos();
                let path = std::env::temp_dir()
                    .join(format!("ZENStudioCue-{}-{nonce}.ild", std::process::id()));
                std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
                let operation = (|| -> Result<(usize, usize), String> {
                    backend.lock().map_err(|e| e.to_string())?
                        .import_cue_file(&page_name, slot, &path)
                        .map_err(|e| format!("{e:?}"))?;
                    // Pangolin labels LoadCue experimental; require native
                    // TlxCue/TBoxList 0x65 Frame memory, not a Talk ACK.
                    for _ in 0..40 {
                        if let Ok(cue) = cue_memory::read_native_raw_cue(page, slot) {
                            if cue.frames.len() == usize::from(frames)
                                && cue.frames.iter().all(|f|
                                    f.format == 0x65 && f.point_count > 0
                                    && f.points.len() == f.point_count as usize)
                            {
                                // Report the actual native Frame point count,
                                // never an estimate based on the ILDA source.
                                let actual_points = cue.frames.iter()
                                    .map(|f| f.points.len()).sum();
                                backend.lock().map_err(|e| e.to_string())?
                                    .set_cue_caption(page, slot, &name)
                                    .map_err(|e| format!("{e:?}"))?;
                                for _ in 0..12 {
                                    if let Ok(after) =
                                        cue_memory::read_native_raw_cue(page, slot)
                                    {
                                        if after.cue_name == name {
                                            // Prove nothing else changed anywhere.
                                            let now = cue_mobo::snapshot_pages(beyond_host)?;
                                            let mut stray = Vec::new();
                                            for (p, ((_, a), (_, b))) in before.iter().zip(now.iter()).enumerate() {
                                                for (c, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                                                    if (p as u32 + 1, c as u32 + 1) != (page, slot) && x != y {
                                                        stray.push(format!("page {} cell {}", p + 1, c + 1));
                                                    }
                                                }
                                            }
                                            if !stray.is_empty() {
                                                return Err(format!("DANGER: other cells changed ({}). Do NOT save the BEYOND workspace; close BEYOND without saving and reopen to restore.", stray.join(", ")));
                                            }
                                            return Ok((after.frames.len(), actual_points));
                                        }
                                    }
                                    std::thread::sleep(
                                        std::time::Duration::from_millis(100),
                                    );
                                }
                                return Err("BEYOND imported native Frames but did not retain the Cue caption".into());
                            }
                        }
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    Err("BEYOND did not produce the requested native Cue Frames; import unconfirmed".into())
                })();
                let _ = std::fs::remove_file(&path);
                operation
            })();
            #[cfg(not(windows))]
            let result: Result<(usize, usize), String> =
                Err("Native BEYOND Cue Store requires the Windows engine".into());
            match result {
                Ok((frames, points)) => Some(ServerPacket::NativeCueStored {
                    protocol: PROTOCOL, request_id, page, slot, frames, points,
                }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::EncodeNativeCueIlda {
            request_id, name, frames, fps, start_time_seconds,
            shapes, fx, bpm, frame,
        } => {
            let result = (|| -> Result<(Vec<u8>, usize), String> {
                let (bytes, total_points) = build_ilda_bytes(
                    &name, frames, fps, start_time_seconds, &shapes, &fx, bpm, &frame,
                )?;
                Ok((bytes, total_points))
            })();
            match result {
                Ok((bytes, points)) => Some(ServerPacket::NativeCueIldaEncoded {
                    protocol: PROTOCOL, request_id,
                    data_base64: cue_mobo::encode_base64(&bytes),
                    byte_length: bytes.len(), frames: usize::from(frames), points,
                }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::UpdateNativeCueAnimation {
            request_id, page, slot, start_time_seconds, fps,
            shapes, fx, bam, safety, bpm, frame,
        } => match update_native_cue_animation(
            page, slot, start_time_seconds, fps, &shapes, &fx,
            bam.as_ref(), safety.as_ref(), bpm, &frame,
        ) {
            Ok((frames_written, points_written)) => Some(ServerPacket::NativeCueAnimationUpdated {
                protocol: PROTOCOL, request_id, page, slot, frames_written, points_written,
            }),
            Err(e) => Some(error_packet(Some(request_id), e)),
        },
        ClientPacket::ReplaceNativeCueFramePoints {
            request_id, page, slot, frame_index, points,
        } => match cue_memory::replace_native_cue_frame(page, slot, frame_index, points) {
            Ok(()) => Some(ServerPacket::Ack {
                protocol: PROTOCOL, request_id: Some(request_id),
            }),
            Err(e) => Some(error_packet(Some(request_id), e)),
        },
        ClientPacket::ListBeyondMenu { request_id } => match ui_menu::list() {
            Ok(items) => Some(ServerPacket::BeyondMenu { protocol: PROTOCOL, request_id, items }),
            Err(e) => Some(error_packet(Some(request_id), e)),
        },
        ClientPacket::RunBeyondMenu { request_id, item } => match ui_menu::run(&item) {
            Ok(_) => Some(ServerPacket::Ack { protocol: PROTOCOL, request_id: Some(request_id) }),
            Err(e) => Some(error_packet(Some(request_id), e)),
        },
        ClientPacket::SaveWorkspaceViaMenu { request_id } => {
            // Press BEYOND's own File > Save Workspace and prove the file changed.
            let result = (|| -> Result<(String, u64, u64, u64), String> {
                let page = cue_mobo::read_page(1, beyond_host)?;
                let path = page.active_workspace_path.ok_or("BEYOND did not report the workspace file")?;
                let meta = |p: &str| std::fs::metadata(p).map_err(|e| format!("workspace file {p}: {e}"));
                let before = meta(&path)?;
                let before_t = before.modified().map_err(|e| e.to_string())?;
                // Keep a copy of the file as it is on disk before we overwrite it.
                let backup_dir = std::path::Path::new(&path).parent().map(|d| d.join("Backup")).ok_or("workspace path has no folder")?;
                std::fs::create_dir_all(&backup_dir).map_err(|e| e.to_string())?;
                let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let backup = backup_dir.join(format!("zen_before_menu_save_{stamp}.BeyondWorkspace"));
                std::fs::copy(&path, &backup).map_err(|e| format!("backup failed, not saving: {e}"))?;
                ui_menu::run("File/Save Workspace")?;
                let started = std::time::Instant::now();
                while started.elapsed() < std::time::Duration::from_secs(120) {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    let now = meta(&path)?;
                    let t = now.modified().map_err(|e| e.to_string())?;
                    // A big workspace is rewritten for a while; wait until the size settles.
                    if t > before_t {
                        let mut last = now.len();
                        let mut stable = 0;
                        while stable < 3 && started.elapsed() < std::time::Duration::from_secs(120) {
                            std::thread::sleep(std::time::Duration::from_millis(700));
                            let len = meta(&path)?.len();
                            if len == last { stable += 1 } else { stable = 0; last = len }
                        }
                        let ms = |t: std::time::SystemTime| t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
                        return Ok((path, last, ms(before_t), ms(t)));
                    }
                }
                Err("Menu command was sent but the workspace file did not change within 120 s (a BEYOND dialog may be open — check the screen)".into())
            })();
            match result {
                Ok((path, bytes, before_ms, after_ms)) => Some(ServerPacket::WorkspaceSavedViaMenu {
                    protocol: PROTOCOL, request_id, path, bytes, before_ms, after_ms,
                }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::SaveNativeWorkspace { request_id } => {
            #[cfg(windows)]
            let result = cue_memory::native_zones_file_path()
                .and_then(|file| zone_ui::save_native_zone_file(&file, || {
                    backend.lock().unwrap().open_projection_zones_dialog()
                        .map_err(|e| format!("{e:?}"))
                }))
                .and_then(|_| cue_memory::save_native_workspace());
            #[cfg(not(windows))]
            let result = cue_memory::save_native_workspace();
            match result {
                Ok((path, byte_length)) => Some(ServerPacket::NativeWorkspaceSaved {
                    protocol: PROTOCOL,
                    request_id,
                    path,
                    byte_length,
                }),
                Err(error) => Some(error_packet(Some(request_id), error)),
            }
        }
        ClientPacket::SetNativeCuePoint {
            request_id, page, slot, frame, point, edit,
        } => match cue_memory::set_native_cue_point(page, slot, frame, point, edit) {
            Ok(()) => Some(ServerPacket::Ack {
                protocol: PROTOCOL,
                request_id: Some(request_id),
            }),
            Err(error) => Some(error_packet(Some(request_id), error)),
        },
        ClientPacket::InsertNativeCuePoint { request_id, page, slot, frame, point } => {
            match cue_memory::insert_native_cue_point(page, slot, frame, point) {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL, request_id: Some(request_id),
                }),
                Err(error) => Some(error_packet(Some(request_id), error)),
            }
        }
        ClientPacket::DeleteNativeCuePoint { request_id, page, slot, frame, point } => {
            match cue_memory::delete_native_cue_point(page, slot, frame, point) {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL, request_id: Some(request_id),
                }),
                Err(error) => Some(error_packet(Some(request_id), error)),
            }
        }
        ClientPacket::QueryNativeZoneGeometry { request_id, zone } => {
            #[cfg(windows)]
            let result = zone_ui::read_native_geometry(zone, || {
                backend.lock().unwrap().open_projection_zones_dialog()
                    .map_err(|e| format!("{e:?}"))
            });
            #[cfg(not(windows))]
            let result: Result<(bool, String), String> =
                Err("Native geometry readback requires Windows BEYOND".into());
            match result {
                Ok((ugc_first, correction_type)) =>
                    Some(ServerPacket::NativeZoneGeometry {
                        protocol: PROTOCOL,
                        request_id, zone, ugc_first, correction_type,
                    }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::QueryNativeZoneBam { request_id, zone } => {
            #[cfg(windows)]
            let result = zone_ui::read_native_bam(zone, || {
                backend.lock().unwrap().open_projection_zones_dialog()
                    .map_err(|e| format!("{e:?}"))
            });
            #[cfg(not(windows))]
            let result: Result<(Option<bool>, Option<bool>, Option<bool>, bool), String> =
                Err("Native Zone BAM readback requires Windows BEYOND".into());
            match result {
                Ok((enabled, apply_to_cursor, cursor_enabled, bam_after_geometry)) =>
                    Some(ServerPacket::NativeZoneBam {
                        protocol: PROTOCOL,
                        request_id,
                        zone,
                        enabled,
                        apply_to_cursor,
                        cursor_enabled,
                        bam_after_geometry,
                    }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::QueryNativeZoneDistribution { request_id, zone } => {
            #[cfg(windows)]
            let result = zone_ui::read_distribution(zone, || {
                backend.lock().unwrap().open_projection_zones_dialog()
                    .map_err(|e| format!("{e:?}"))
            });
            #[cfg(not(windows))]
            let result: Result<Vec<String>, String> =
                Err("Native Zone distribution requires Windows BEYOND".into());
            match result {
                Ok(destinations) => Some(ServerPacket::NativeZoneDistribution {
                    protocol: PROTOCOL,
                    request_id, zone, destinations,
                }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::SetNativeZoneDistribution {
            request_id, zone, destination, enabled,
        } => {
            #[cfg(windows)]
            let result = zone_ui::set_distribution(zone, &destination, enabled, || {
                backend.lock().unwrap().open_projection_zones_dialog()
                    .map_err(|e| format!("{e:?}"))
            });
            #[cfg(not(windows))]
            let result: Result<Vec<String>, String> =
                Err("Native Zone distribution requires Windows BEYOND".into());
            match result {
                Ok(destinations) => Some(ServerPacket::NativeZoneDistribution {
                    protocol: PROTOCOL,
                    request_id, zone, destinations,
                }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::SetNativeZoneProjector {
            request_id,
            zone,
            projector_index,
        } => {
            #[cfg(windows)]
            let result = zone_ui::set_primary_projector(zone, projector_index, || {
                backend.lock().unwrap().open_projection_zones_dialog()
                    .map_err(|e| format!("{e:?}"))
            });
            #[cfg(not(windows))]
            let result: Result<(), String> =
                Err("Native Zone routing requires BEYOND on Windows".into());
            match result {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::SetCueBrightness {
            request_id,
            page,
            slot,
            brightness,
        } => {
            match backend
                .lock()
                .unwrap()
                .set_cue_brightness(page, slot, brightness)
            {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), format!("{e:?}"))),
            }
        }
        ClientPacket::SetCueCaption {
            request_id,
            page,
            slot,
            caption,
        } => {
            match backend
                .lock()
                .unwrap()
                .set_cue_caption(page, slot, &caption)
            {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), format!("{e:?}"))),
            }
        }
        ClientPacket::SetCueCaptionColor {
            request_id,
            page,
            slot,
            color,
        } => {
            match backend
                .lock()
                .unwrap()
                .set_cue_caption_color(page, slot, color)
            {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), format!("{e:?}"))),
            }
        }
        ClientPacket::QueryProjector { request_id, id } => {
            let address = query_address(&request_id);
            match backend.lock().unwrap().query_projector(&address, id) {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), format!("{e:?}"))),
            }
        }
        ClientPacket::QueryObject {
            request_id,
            property,
        } => {
            let address = query_address(&request_id);
            match backend.lock().unwrap().query_object(&address, &property) {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), format!("{e:?}"))),
            }
        }
        ClientPacket::QueryNativeZoneCalibration { request_id, zone } => {
            match cue_mobo::read_zone_calibration(zone, beyond_host) {
                Ok(native) => Some(ServerPacket::NativeZoneCalibration {
                    protocol: PROTOCOL,
                    request_id, zone, ugc: native.ugc, mesh: native.mesh,
                }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::QueryNativeZoneMesh { request_id, zone } => {
            match cue_memory::read_native_zone_mesh(zone) {
                Ok(mesh) => Some(ServerPacket::NativeZoneMesh {
                    protocol: PROTOCOL,
                    request_id, zone,
                    cols: mesh.cols, rows: mesh.rows, points: mesh.points,
                }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        }
        ClientPacket::SetNativeZoneMeshGridSize {
            request_id, zone, size,
        } => {
            let current = cue_memory::read_native_zone_mesh(zone);
            let result = if current.as_ref().is_ok_and(|m| m.cols == size && m.rows == size) {
                current
            } else {
                #[cfg(windows)]
                let set = zone_ui::set_native_mesh_grid_size(zone, size, || {
                    backend.lock().unwrap().open_projection_zones_dialog()
                        .map_err(|e| format!("{e:?}"))
                });
                #[cfg(not(windows))]
                let set: Result<(), String> =
                    Err("Original Mesh resize requires Windows BEYOND".into());
                set.and_then(|_| {
                    let mut last = "BEYOND did not apply native Mesh resolution".to_string();
                    for _ in 0..12 {
                        std::thread::sleep(std::time::Duration::from_millis(150));
                        match cue_memory::read_native_zone_mesh(zone) {
                            Ok(mesh) if mesh.cols == size && mesh.rows == size =>
                                return Ok(mesh),
                            Ok(mesh) => last = format!(
                                "BEYOND Mesh remains {}x{}, requested {}x{}",
                                mesh.cols, mesh.rows, size, size),
                            Err(e) => last = e,
                        }
                    }
                    Err(last)
                })
            };
            match result {
                Ok(mesh) => Some(ServerPacket::NativeZoneMesh {
                    protocol: PROTOCOL, request_id, zone,
                    cols: mesh.cols, rows: mesh.rows, points: mesh.points,
                }),
                Err(e) => Some(error_packet(Some(request_id), e)),
            }
        },
        ClientPacket::SetNativeZoneMeshNode {
            request_id, zone, col, row, x, y,
        } => match cue_memory::set_native_zone_mesh_node(zone, col, row, x, y) {
            Ok(mesh) => Some(ServerPacket::NativeZoneMesh {
                protocol: PROTOCOL, request_id, zone,
                cols: mesh.cols, rows: mesh.rows, points: mesh.points,
            }),
            Err(e) => Some(error_packet(Some(request_id), e)),
        },
        ClientPacket::SetNativeZoneMeshNodes {
            request_id,
            zone,
            edits,
        } => match cue_memory::set_native_zone_mesh_nodes(zone, edits) {
            Ok(mesh) => Some(ServerPacket::NativeZoneMesh {
                protocol: PROTOCOL,
                request_id,
                zone,
                cols: mesh.cols,
                rows: mesh.rows,
                points: mesh.points,
            }),
            Err(e) => Some(error_packet(Some(request_id), e)),
        },
        ClientPacket::SetNativeZoneMeshCorner {
            request_id, zone, field, value,
        } => match cue_mobo::write_zone_mesh_corner(zone, &field, value, beyond_host) {
            Ok(native) => Some(ServerPacket::NativeZoneCalibration {
                protocol: PROTOCOL,
                request_id, zone, ugc: native.ugc, mesh: native.mesh,
            }),
            Err(e) => Some(error_packet(Some(request_id), e)),
        },
        ClientPacket::SetNativeZoneUgc {
            request_id, zone, field, value,
        } => match cue_mobo::write_zone_ugc_scalar(zone, &field, value, beyond_host) {
            Ok(native) => Some(ServerPacket::NativeZoneCalibration {
                protocol: PROTOCOL,
                request_id, zone, ugc: native.ugc, mesh: native.mesh,
            }),
            Err(e) => Some(error_packet(Some(request_id), e)),
        },
        ClientPacket::SetTimecode {
            request_id,
            milliseconds,
        } => {
            let mut guard = sdk.lock().unwrap();
            match guard.as_mut() {
                Some(runtime) => match runtime.set_timecode_ms(milliseconds) {
                    Ok(()) => Some(ServerPacket::Ack {
                        protocol: PROTOCOL,
                        request_id: Some(request_id),
                    }),
                    Err(e) => Some(error_packet(Some(request_id), e)),
                },
                None => Some(error_packet(
                    Some(request_id),
                    "BEYOND SDK is not loaded on this bridge".into(),
                )),
            }
        }
        ClientPacket::SdkMidiIn {
            request_id,
            command,
            data1,
            data2,
            device_index,
        } => {
            let mut guard = sdk.lock().unwrap();
            match guard.as_mut() {
                Some(runtime) => match runtime.midi_in(command, data1, data2, device_index) {
                    Ok(()) => Some(ServerPacket::Ack {
                        protocol: PROTOCOL,
                        request_id: Some(request_id),
                    }),
                    Err(e) => Some(error_packet(Some(request_id), e)),
                },
                None => Some(error_packet(
                    Some(request_id),
                    "BEYOND SDK is not loaded on this bridge".into(),
                )),
            }
        }
        ClientPacket::SdkMidiOut {
            request_id,
            command,
            data1,
            data2,
            device_index,
        } => {
            let mut guard = sdk.lock().unwrap();
            match guard.as_mut() {
                Some(runtime) => match runtime.midi_out(command, data1, data2, device_index) {
                    Ok(()) => Some(ServerPacket::Ack {
                        protocol: PROTOCOL,
                        request_id: Some(request_id),
                    }),
                    Err(e) => Some(error_packet(Some(request_id), e)),
                },
                None => Some(error_packet(
                    Some(request_id),
                    "BEYOND SDK is not loaded on this bridge".into(),
                )),
            }
        }
        ClientPacket::SdkDmx {
            request_id,
            universe_index,
            data,
        } => {
            let mut guard = sdk.lock().unwrap();
            match guard.as_mut() {
                Some(runtime) => match runtime.dmx(universe_index, &data) {
                    Ok(()) => Some(ServerPacket::Ack {
                        protocol: PROTOCOL,
                        request_id: Some(request_id),
                    }),
                    Err(e) => Some(error_packet(Some(request_id), e)),
                },
                None => Some(error_packet(
                    Some(request_id),
                    "BEYOND SDK is not loaded on this bridge".into(),
                )),
            }
        }
        ClientPacket::SdkChannels { request_id, values } => {
            let mut guard = sdk.lock().unwrap();
            match guard.as_mut() {
                Some(runtime) => match runtime.channels(&values) {
                    Ok(()) => Some(ServerPacket::Ack {
                        protocol: PROTOCOL,
                        request_id: Some(request_id),
                    }),
                    Err(e) => Some(error_packet(Some(request_id), e)),
                },
                None => Some(error_packet(
                    Some(request_id),
                    "BEYOND SDK is not loaded on this bridge".into(),
                )),
            }
        }
        ClientPacket::Fb4ColorLevels {
            request_id,
            host,
            serial,
            r,
            g,
            b,
        } => match Fb4Client::connect(&host, &serial)
            .and_then(|client| client.set_color_levels(r, g, b))
        {
            Ok(()) => Some(ServerPacket::Ack {
                protocol: PROTOCOL,
                request_id: Some(request_id),
            }),
            Err(e) => Some(error_packet(Some(request_id), e.to_string())),
        },
        ClientPacket::ProjectorPatch {
            request_id,
            id,
            patch,
        } => {
            let commands = match projector_patch_commands(id, &patch) {
                Ok(commands) => commands,
                Err(e) => return Some(error_packet(Some(request_id), e.to_string())),
            };
            let mut backend = backend.lock().unwrap();
            for command in &commands {
                if let Err(e) = backend.send(command) {
                    return Some(error_packet(
                        Some(request_id),
                        format!("projector patch failed: {e:?}"),
                    ));
                }
            }
            Some(ServerPacket::Ack {
                protocol: PROTOCOL,
                request_id: Some(request_id),
            })
        }
        ClientPacket::SdkStatus { request_id } => match sdk.lock().unwrap().as_ref() {
            Some(runtime) => Some(runtime.status_packet(request_id)),
            None => Some(ServerPacket::SdkStatus {
                protocol: PROTOCOL,
                request_id,
                loaded: false,
                transport: None,
                beyond_started: None,
                beyond_ready: None,
                dll_version: None,
                beyond_version: None,
                projector_count: None,
                zone_count: None,
                timecode_ms: None,
                timeline_playing: None,
                timeline_position_ms: None,
                timeline_duration_ms: None,
                timeline_online: None,
                error: Some("BEYOND SDK is not loaded on this bridge".into()),
            }),
        },
        ClientPacket::StreamFrame {
            request_id,
            image_name,
            primary_zone,
            zones,
            shapes,
            fx,
            bam,
            safety,
            time_seconds,
            bpm,
            frame,
        } => {
            let mut guard = sdk.lock().unwrap();
            match guard.as_mut() {
                Some(runtime) => {
                    match runtime.stream_frame(
                        &image_name,
                        primary_zone,
                        &zones,
                        &shapes,
                        &fx,
                        bam.as_ref(),
                        safety.as_ref(),
                        time_seconds,
                        bpm,
                        &frame,
                    ) {
                        Ok(stats) => Some(ServerPacket::FrameSent {
                            protocol: PROTOCOL,
                            request_id,
                            image_name,
                            points: stats.points,
                            visible_points: stats.visible_points,
                            blank_points: stats.blank_points,
                        }),
                        Err(e) => Some(error_packet(Some(request_id), e)),
                    }
                }
                None => Some(error_packet(
                    Some(request_id),
                    "BEYOND SDK is not loaded on this bridge".into(),
                )),
            }
        }
        ClientPacket::PreviewFxFrame {
            request_id, shapes, fx, bam, safety, time_seconds, bpm, frame,
        } => {
            // Read-only: use the exact SDK Frame/FX/BAM/Safety pipeline but
            // never create an output Image for an editor preview request.
            let result = (|| -> Result<Vec<FxPreviewPoint>, String> {
                let built = beyond_studio_core::framegen::build_frame(&shapes, &frame)
                    .map_err(|e| e.to_string())?;
                let mut points = beyond_studio_core::fx::apply_fx(
                    &built.points, &fx, time_seconds, bpm,
                ).map_err(|e| e.to_string())?;
                if let Some(bam) = bam.as_ref() {
                    beyond_studio_core::bam::apply_bam(&mut points, bam)
                        .map_err(|e| e.to_string())?;
                }
                if let Some(safety) = safety.as_ref() {
                    beyond_studio_core::safety::apply_safety_geometry(&mut points, safety)
                        .map_err(|e| e.to_string())?;
                }
                Ok(points.into_iter().map(|p| FxPreviewPoint {
                    x: p.x, y: p.y, color: p.color,
                }).collect())
            })();
            match result {
                Ok(points) => Some(ServerPacket::FxFramePreview {
                    protocol: PROTOCOL, request_id, points,
                }),
                Err(error) => Some(error_packet(Some(request_id), error)),
            }
        }
        ClientPacket::StartRender {
            request_id,
            render_id,
            image_name,
            primary_zone,
            zones,
            shapes,
            fx,
            bam,
            safety,
            bpm,
            fps,
            frame,
        } => {
            let mut guard = sdk.lock().unwrap();
            match guard.as_mut() {
                Some(runtime) => match runtime.start_render(
                    &render_id,
                    &image_name,
                    primary_zone,
                    &zones,
                    &shapes,
                    &fx,
                    bam.as_ref(),
                    safety.as_ref(),
                    bpm,
                    fps,
                    &frame,
                ) {
                    Ok(event) => Some(render_packet(Some(request_id), event)),
                    Err(e) => Some(error_packet(Some(request_id), e)),
                },
                None => Some(error_packet(
                    Some(request_id),
                    "BEYOND SDK is not loaded on this bridge".into(),
                )),
            }
        }
        ClientPacket::StopRender {
            request_id,
            render_id,
        } => {
            let mut guard = sdk.lock().unwrap();
            match guard.as_mut() {
                Some(runtime) => Some(render_packet(
                    Some(request_id),
                    runtime.stop_render(&render_id),
                )),
                None => Some(error_packet(
                    Some(request_id),
                    "BEYOND SDK is not loaded on this bridge".into(),
                )),
            }
        }
        ClientPacket::DeleteSdkImage {
            request_id,
            image_name,
        } => {
            let mut guard = sdk.lock().unwrap();
            match guard.as_mut() {
                Some(runtime) => match runtime.delete_zone_image(&image_name) {
                    Ok(()) => Some(ServerPacket::Ack {
                        protocol: PROTOCOL,
                        request_id: Some(request_id),
                    }),
                    Err(e) => Some(error_packet(Some(request_id), e)),
                },
                None => Some(error_packet(
                    Some(request_id),
                    "BEYOND SDK is not loaded on this bridge".into(),
                )),
            }
        }
        ClientPacket::ListNativeWorkspaces { request_id } => {
            let directory = beyond_workspace_directory();
            match std::fs::read_dir(&directory) {
                Ok(entries) => {
                    let mut names: Vec<String> = entries
                        .filter_map(Result::ok)
                        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
                        .filter_map(|entry| entry.file_name().into_string().ok())
                        .filter(|name| name.to_ascii_lowercase().ends_with(".beyondworkspace"))
                        .collect();
                    names.sort();
                    Some(ServerPacket::NativeWorkspaceList {
                        protocol: PROTOCOL,
                        request_id,
                        directory: directory.to_string_lossy().into_owned(),
                        names,
                    })
                }
                Err(e) => Some(error_packet(
                    Some(request_id),
                    format!("list BEYOND workspaces failed: {e}"),
                )),
            }
        }
        ClientPacket::ListShows { request_id } => {
            let directory = studio_shows_directory();
            let result =
                std::fs::create_dir_all(&directory).and_then(|_| std::fs::read_dir(&directory));
            match result {
                Ok(entries) => {
                    let mut names: Vec<String> = entries
                        .filter_map(Result::ok)
                        .filter_map(|entry| entry.file_name().into_string().ok())
                        .filter_map(|name| name.strip_suffix(".zenlaser").map(ToOwned::to_owned))
                        .collect();
                    names.sort();
                    Some(ServerPacket::ShowList {
                        protocol: PROTOCOL,
                        request_id,
                        directory: directory.to_string_lossy().into_owned(),
                        names,
                    })
                }
                Err(e) => Some(error_packet(
                    Some(request_id),
                    format!("list shows failed: {e}"),
                )),
            }
        }
        ClientPacket::SaveShow {
            request_id,
            path,
            state,
        } => match save_show(&path, state) {
            Ok(show) => Some(ServerPacket::ShowSaved {
                protocol: PROTOCOL,
                request_id,
                path,
                saved_at_unix_ms: show.saved_at_unix_ms,
            }),
            Err(e) => Some(error_packet(
                Some(request_id),
                format!("save show failed: {e}"),
            )),
        },
        ClientPacket::LoadShow { request_id, path } => match load_show(&path) {
            Ok(show) => Some(ServerPacket::ShowLoaded {
                protocol: PROTOCOL,
                request_id,
                path,
                saved_at_unix_ms: show.saved_at_unix_ms,
                state: show.state,
            }),
            Err(e) => Some(error_packet(
                Some(request_id),
                format!("load show failed: {e}"),
            )),
        },
        ClientPacket::LoadProgrammer { request_id, state } => {
            if let Err(error) = sync_programmer_routing(backend, &state) {
                return Some(error_packet(Some(request_id), error));
            }
            let state = {
                let mut guard = programmer.lock().unwrap();
                *guard = Some(ProgrammerEngine::new(state));
                guard.as_ref().unwrap().state.clone()
            };
            Some(ServerPacket::ProgrammerState {
                protocol: PROTOCOL,
                request_id,
                state,
                laser_changes: Vec::new(),
            })
        }
        ClientPacket::ProgrammerState { request_id } => {
            let guard = programmer.lock().unwrap();
            match guard.as_ref() {
                Some(engine) => Some(ServerPacket::ProgrammerState {
                    protocol: PROTOCOL,
                    request_id,
                    state: engine.state.clone(),
                    laser_changes: Vec::new(),
                }),
                None => Some(error_packet(
                    Some(request_id),
                    "programmer state is not loaded".into(),
                )),
            }
        }
        ClientPacket::ProgrammerCommand {
            request_id,
            command,
        } => {
            let (before, result) = {
                let mut guard = programmer.lock().unwrap();
                let Some(engine) = guard.as_mut() else {
                    return Some(error_packet(
                        Some(request_id),
                        "programmer state is not loaded".into(),
                    ));
                };
                let before = engine.state.clone();
                let result = engine.apply(&command);
                (before, result)
            };

            let hardware_commands = match programmer_hardware_commands(&before, &result) {
                Ok(commands) => commands,
                Err(error) => {
                    if let Some(engine) = programmer.lock().unwrap().as_mut() {
                        engine.state = before;
                    }
                    return Some(error_packet(Some(request_id), error));
                }
            };

            if let Err(error) = send_programmer_hardware(backend, &hardware_commands) {
                // SetLaserZones mutates only our local routing table, so restore it
                // together with the programmer snapshot if a later hardware write fails.
                let _ = sync_programmer_routing(backend, &before);
                if let Some(engine) = programmer.lock().unwrap().as_mut() {
                    engine.state = before;
                }
                return Some(error_packet(Some(request_id), error));
            }

            Some(ServerPacket::ProgrammerState {
                protocol: PROTOCOL,
                request_id,
                state: result.state,
                laser_changes: result.laser_changes,
            })
        }
        ClientPacket::Capabilities { request_id } => Some(ServerPacket::Capabilities {
            protocol: PROTOCOL,
            request_id,
            capabilities: capabilities(&backend.lock().unwrap(), sdk.lock().unwrap().is_some()),
        }),
    }
}

fn spawn_feedback_pump(backend: SharedBackend, subscribers: Subscribers) {
    thread::spawn(move || loop {
        let feedback = backend
            .lock()
            .unwrap()
            .poll_osc_feedback()
            .unwrap_or_default();
        if !feedback.is_empty() {
            let payload = serde_json::to_string(&ServerPacket::Feedback {
                protocol: PROTOCOL,
                items: feedback,
            })
            .unwrap();
            subscribers
                .lock()
                .unwrap()
                .retain(|tx| tx.send(payload.clone()).is_ok());
        }
        thread::sleep(Duration::from_millis(15));
    });
}

fn spawn_cueplayers_pump(host: String, subscribers: Subscribers) {
    thread::spawn(move || loop {
        if let Err(error) = cue_mobo::listen_cueplayers(&host, |active_players| {
            let packet = ServerPacket::NativeCuePlayers {
                protocol: PROTOCOL,
                active_players,
            };
            if let Ok(payload) = serde_json::to_string(&packet) {
                subscribers.lock().unwrap().retain(|tx| tx.send(payload.clone()).is_ok());
            }
        }) {
            eprintln!("MoboLaser native Cue feedback: {error}");
        }
        thread::sleep(Duration::from_millis(700));
    });
}

fn spawn_render_pump(sdk: SharedSdk, subscribers: Subscribers) {
    thread::spawn(move || loop {
        let events = {
            let mut guard = sdk.lock().unwrap();
            match guard.as_mut() {
                Some(runtime) => runtime.render_tick(),
                None => Vec::new(),
            }
        };

        for event in events {
            let payload = serde_json::to_string(&render_packet(None, event)).unwrap();
            subscribers
                .lock()
                .unwrap()
                .retain(|tx| tx.send(payload.clone()).is_ok());
        }

        thread::sleep(Duration::from_millis(2));
    });
}

fn hello_packet(backend: &SharedBackend, sdk: &SharedSdk, beyond_host: String) -> ServerPacket {
    let backend = backend.lock().unwrap();
    let sdk_enabled = sdk.lock().unwrap().is_some();
    ServerPacket::Hello {
        protocol: PROTOCOL,
        backend: backend.name().to_owned(),
        beyond_host,
        talk: backend.talk_enabled(),
        sdk: sdk_enabled,
        capabilities: capabilities(&backend, sdk_enabled),
        native_cue_animation_writer: cfg!(windows),
    }
}

fn programmer_hardware_commands(
    before: &ProgrammerState,
    result: &ProgrammerResult,
) -> Result<Vec<Command>, String> {
    let mut out = Vec::new();

    if before.selection != result.state.selection {
        out.push(Command::SelectLasers(result.state.selection.clone()));
    }

    for change in &result.laser_changes {
        let p = &change.patch;
        if let Some(zone_ids) = &p.zone_ids {
            out.push(Command::SetLaserZones {
                laser: change.id,
                zone_ids: zone_ids.clone(),
            });
        }
        if p.fx.as_ref().is_some_and(|fx| !fx.is_empty()) {
            return Err(
                "legacy per-laser FX preset cannot be mapped safely; use the FxNode renderer"
                    .into(),
            );
        }

        if let Some(pos) = p.pos {
            out.push(Command::SetPosition {
                ids: vec![change.id],
                x: pos.x,
                y: pos.y,
            });
        }
        if let Some(size) = p.size {
            out.push(Command::SetAttr {
                ids: vec![change.id],
                attr: "sizeX".into(),
                value: size.x,
            });
            out.push(Command::SetAttr {
                ids: vec![change.id],
                attr: "sizeY".into(),
                value: size.y,
            });
        }
        if let Some(rotation) = p.rotation {
            out.push(Command::SetAttr {
                ids: vec![change.id],
                attr: "rotation".into(),
                value: rotation,
            });
        }
        if let Some(zoom) = p.zoom {
            out.push(Command::SetAttr {
                ids: vec![change.id],
                attr: "zoom".into(),
                value: zoom,
            });
        }
        if let Some(color) = p.color {
            for (attr, value) in [
                ("r", color.r),
                ("g", color.g),
                ("b", color.b),
                ("a", color.a),
            ] {
                out.push(Command::SetAttr {
                    ids: vec![change.id],
                    attr: attr.into(),
                    value,
                });
            }
        }
    }

    Ok(out)
}

fn sync_programmer_routing(backend: &SharedBackend, state: &ProgrammerState) -> Result<(), String> {
    let mut backend = backend.lock().unwrap();
    for laser in &state.lasers {
        backend
            .send(&Command::SetLaserZones {
                laser: laser.id,
                zone_ids: laser.zone_ids.clone(),
            })
            .map_err(|e| format!("failed to sync laser {} zone routing: {e:?}", laser.id))?;
    }
    Ok(())
}

fn send_programmer_hardware(backend: &SharedBackend, commands: &[Command]) -> Result<(), String> {
    let mut backend = backend.lock().unwrap();
    for command in commands {
        backend
            .send(command)
            .map_err(|e| format!("BEYOND programmer sync failed: {e:?}"))?;
    }
    Ok(())
}

fn capabilities(backend: &BeyondBackend, sdk_enabled: bool) -> Vec<CapabilityItem> {
    const FEATURES: &[Feature] = &[
        Feature::Selection,
        Feature::Position,
        Feature::Color,
        Feature::Presets,
        Feature::Cues,
        Feature::ShapeEditor,
        Feature::FxEditor,
        Feature::ZoneGeometry,
        Feature::ZoneMesh,
        Feature::Projector,
        Feature::ColorCalibration,
        Feature::Safety,
        Feature::Bam,
        Feature::LiveMaster,
        Feature::LiveCue,
        Feature::LiveZone,
        Feature::QuickFx,
        Feature::Timeline,
        Feature::Timecode,
        Feature::Workspace,
    ];

    FEATURES
        .iter()
        .copied()
        .map(|feature| {
            let capability = if matches!(
                feature,
                Feature::Presets | Feature::Cues | Feature::Workspace
            ) {
                Capability::Supported
            } else if matches!(
                feature,
                Feature::ShapeEditor
                    | Feature::FxEditor
                    | Feature::Bam
                    | Feature::Safety
                    | Feature::Timecode
            ) && sdk_enabled
            {
                Capability::Supported
            } else {
                backend.capability(feature)
            };
            CapabilityItem {
                feature,
                capability,
            }
        })
        .collect()
}

fn send_packet(
    ws: &mut WebSocket<TcpStream>,
    packet: &ServerPacket,
) -> Result<(), Box<dyn std::error::Error>> {
    ws.send(Message::Text(serde_json::to_string(packet)?.into()))?;
    Ok(())
}

fn render_packet(request_id: Option<String>, event: RenderEvent) -> ServerPacket {
    ServerPacket::RenderState {
        protocol: PROTOCOL,
        request_id,
        render_id: event.render_id,
        running: event.running,
        frames: event.frames,
        fps: event.fps,
        error: event.error,
    }
}

fn error_packet(request_id: Option<String>, error: String) -> ServerPacket {
    ServerPacket::Error {
        protocol: PROTOCOL,
        request_id,
        error,
    }
}

fn beyond_workspace_directory() -> std::path::PathBuf {
    env::var_os("BEYOND_WORKSPACES_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\BEYOND55\Workspaces"))
}

fn studio_shows_directory() -> std::path::PathBuf {
    env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join("ZEN")
        .join("BEYONDStudio")
        .join("Shows")
}

fn query_address(request_id: &str) -> String {
    let safe: String = request_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(96)
        .collect();
    format!("/beyond-studio/query/{safe}")
}

fn default_bpm() -> f32 {
    120.0
}

fn default_render_fps() -> f32 {
    60.0
}

fn env_u16(name: &str, default: u16) -> u16 {
    env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
