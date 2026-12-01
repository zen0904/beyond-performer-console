//! BEYOND Studio core: backend-neutral commands plus concrete BEYOND 5.6 transports.

pub mod bam;
pub mod beyond;
pub mod fb4;
pub mod framegen;
pub mod ilda;
pub mod fx;
pub mod native_sdk;
pub mod osc;
pub mod pangoscript;
pub mod programmer;
pub mod projector;
pub mod safety;
pub mod sdk;
pub mod showfile;

pub use beyond::{BeyondBackend, BeyondConfig};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Capability {
    Supported,
    ReadOnly,
    WriteOnly,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Feature {
    Selection,
    Position,
    Color,
    Presets,
    Cues,
    ShapeEditor,
    FxEditor,
    ZoneGeometry,
    ZoneMesh,
    Projector,
    ColorCalibration,
    Safety,
    Bam,
    LiveMaster,
    LiveCue,
    LiveZone,
    QuickFx,
    Timeline,
    Timecode,
    Workspace,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CueAction {
    Toggle,
    FlashOn,
    FlashOff,
    Restart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CueMode {
    One,
    Multi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PageDirection {
    Next,
    Prev,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GridClickMode {
    Toggle,
    Restart,
    Flash,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum TimelineAction {
    Play,
    Stop,
    SetPosition(f32),
    EnableTimecode(bool),
    QuickSave,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ZonePoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", content = "args", rename_all = "camelCase")]
pub enum Command {
    SelectLasers(Vec<u32>),
    SetPosition {
        ids: Vec<u32>,
        x: f32,
        y: f32,
    },
    SetAttr {
        ids: Vec<u32>,
        attr: String,
        value: f32,
    },
    PlayCue {
        page: u32,
        slot: u32,
        action: CueAction,
    },
    StopCue {
        page: u32,
        slot: u32,
    },
    StopAll,
    SetCueMode(CueMode),
    SetPage(u32),
    NavigatePage(PageDirection),
    SetSecondaryPage(u32),
    SetGridClickMode(GridClickMode),
    ResyncBeat(bool),
    SetBpm(f32),
    SetCueLiveControl {
        page: u32,
        slot: u32,
        key: String,
        value: f32,
    },
    SetZoneGeometry {
        zone: u32,
        key: String,
        value: f32,
    },
    SetZoneLive {
        zone: u32,
        key: String,
        value: f32,
    },
    SetZoneMesh {
        zone: u32,
        cols: u32,
        rows: u32,
        points: Vec<ZonePoint>,
    },
    SetZoneMeshPoint {
        zone: u32,
        col: u32,
        row: u32,
        x: f32,
        y: f32,
    },
    SetZoneMute {
        zone: u32,
        muted: bool,
    },
    SetLaserZones {
        laser: u32,
        zone_ids: Vec<u32>,
    },
    ResetZoneLive {
        ids: Vec<u32>,
    },
    SetLiveControl {
        key: String,
        value: f32,
    },
    SetProjector {
        id: u32,
        key: String,
        value: f32,
    },
    QuickFx {
        layer: u32,
        slot: u32,
        on: bool,
    },
    Timeline(TimelineAction),
    SetBlackout(bool),
    SetOutputEnabled(bool),
    SetPause(bool),
    OpenWorkspace {
        path: String,
    },
    SaveWorkspace {
        as_name: Option<String>,
    },
}

impl Command {
    pub fn feature(&self) -> Feature {
        match self {
            Command::SelectLasers(_) => Feature::Selection,
            Command::SetPosition { .. }
            | Command::SetAttr { .. }
            | Command::ResetZoneLive { .. }
            | Command::SetZoneMute { .. }
            | Command::SetLaserZones { .. } => Feature::LiveZone,
            Command::PlayCue { .. }
            | Command::StopCue { .. }
            | Command::StopAll
            | Command::SetCueMode(_)
            | Command::SetPage(_)
            | Command::NavigatePage(_)
            | Command::SetSecondaryPage(_)
            | Command::SetGridClickMode(_) => Feature::Cues,
            Command::ResyncBeat(_) => Feature::LiveMaster,
            Command::SetBpm(_) | Command::SetLiveControl { .. } | Command::SetPause(_) => {
                Feature::LiveMaster
            }
            Command::SetCueLiveControl { .. } => Feature::LiveCue,
            Command::SetZoneGeometry { .. } => Feature::ZoneGeometry,
            Command::SetZoneLive { .. } => Feature::LiveZone,
            Command::SetZoneMesh { .. } | Command::SetZoneMeshPoint { .. } => Feature::ZoneMesh,
            Command::SetProjector { .. } => Feature::Projector,
            Command::QuickFx { .. } => Feature::QuickFx,
            Command::Timeline(_) => Feature::Timeline,
            Command::SetBlackout(_) | Command::SetOutputEnabled(_) => Feature::Safety,
            Command::OpenWorkspace { .. } | Command::SaveWorkspace { .. } => Feature::Workspace,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum SendError {
    Unsupported(Feature),
    ReadOnly(Feature),
    Transport(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feedback {
    pub key: String,
    pub value: f32,
}

pub trait Backend {
    fn name(&self) -> &str;
    fn capability(&self, feature: Feature) -> Capability;
    fn execute(&mut self, cmd: &Command) -> Result<Vec<Feedback>, SendError>;

    fn send(&mut self, cmd: &Command) -> Result<Vec<Feedback>, SendError> {
        let feature = cmd.feature();
        match self.capability(feature) {
            Capability::Unsupported => Err(SendError::Unsupported(feature)),
            Capability::ReadOnly => Err(SendError::ReadOnly(feature)),
            Capability::Supported | Capability::WriteOnly => self.execute(cmd),
        }
    }
}

#[derive(Default)]
pub struct MockBackend {
    pub values: BTreeMap<String, f32>,
    pub selection: Vec<u32>,
    pub laser_zones: BTreeMap<u32, Vec<u32>>,
}

impl Backend for MockBackend {
    fn name(&self) -> &str {
        "Mock"
    }

    fn capability(&self, _feature: Feature) -> Capability {
        Capability::Supported
    }

    fn execute(&mut self, cmd: &Command) -> Result<Vec<Feedback>, SendError> {
        let mut out = Vec::new();
        let current_page = self.values.get("cue/page").copied().unwrap_or(1.0);
        let mut set = |key: String, value: f32, out: &mut Vec<Feedback>| {
            self.values.insert(key.clone(), value);
            out.push(Feedback { key, value });
        };

        match cmd {
            Command::SelectLasers(ids) => self.selection = ids.clone(),
            Command::SetPosition { ids, x, y } => {
                for id in ids {
                    set(format!("zone-live/{id}/x"), x.clamp(-1.0, 1.0), &mut out);
                    set(format!("zone-live/{id}/y"), y.clamp(-1.0, 1.0), &mut out);
                }
            }
            Command::SetAttr { ids, attr, value } => {
                for id in ids {
                    set(format!("zone-live/{id}/{attr}"), *value, &mut out);
                }
            }
            Command::PlayCue { page, slot, action } => {
                let on = !matches!(action, CueAction::FlashOff);
                set(
                    format!("cue/{page}/{slot}"),
                    if on { 1.0 } else { 0.0 },
                    &mut out,
                );
            }
            Command::StopCue { page, slot } => {
                set(format!("cue/{page}/{slot}"), 0.0, &mut out);
            }
            Command::StopAll => {
                set("cue/all".into(), 0.0, &mut out);
            }
            Command::SetCueMode(mode) => {
                set(
                    "cue/mode".into(),
                    if matches!(mode, CueMode::Multi) {
                        1.0
                    } else {
                        0.0
                    },
                    &mut out,
                );
            }
            Command::SetPage(page) => {
                set("cue/page".into(), *page as f32, &mut out);
            }
            Command::NavigatePage(direction) => {
                let next = (current_page + match direction {
                    PageDirection::Next => 1.0,
                    PageDirection::Prev => -1.0,
                }).max(1.0);
                set("cue/page".into(), next, &mut out);
            }
            Command::SetSecondaryPage(page) => {
                set("cue/secondaryPage".into(), *page as f32, &mut out);
            }
            Command::SetGridClickMode(mode) => {
                set("grid/mode".into(), match mode {
                    GridClickMode::Toggle => 3.0,
                    GridClickMode::Restart => 4.0,
                    GridClickMode::Flash => 1.0,
                }, &mut out);
            }
            Command::ResyncBeat(value) => {
                if *value { set("master/beatResync".into(), 1.0, &mut out); }
            }
            Command::SetBpm(bpm) => {
                set("master/bpm".into(), *bpm, &mut out);
            }
            Command::SetCueLiveControl {
                page,
                slot,
                key,
                value,
            } => {
                set(format!("cue-live/{page}/{slot}/{key}"), *value, &mut out);
            }
            Command::SetLaserZones { laser, zone_ids } => {
                self.laser_zones.insert(*laser, zone_ids.clone());
            }
            Command::ResetZoneLive { ids } => {
                for id in ids {
                    for key in ["x", "y", "rotation"] {
                        set(format!("zone-live/{id}/{key}"), 0.0, &mut out);
                    }
                }
            }
            Command::SetZoneGeometry { zone, key, value } => {
                set(format!("zone/{zone}/{key}"), *value, &mut out);
            }
            Command::SetZoneLive { zone, key, value } => {
                set(format!("zone-live/{zone}/{key}"), *value, &mut out);
            }
            Command::SetZoneMesh {
                zone,
                cols,
                rows,
                points,
            } => {
                set(format!("zone/{zone}/mesh/cols"), *cols as f32, &mut out);
                set(format!("zone/{zone}/mesh/rows"), *rows as f32, &mut out);
                for (i, point) in points.iter().enumerate() {
                    set(format!("zone/{zone}/mesh/{i}/x"), point.x, &mut out);
                    set(format!("zone/{zone}/mesh/{i}/y"), point.y, &mut out);
                }
            }
            Command::SetZoneMeshPoint {
                zone,
                col,
                row,
                x,
                y,
            } => {
                set(format!("zone/{zone}/mesh/{col}/{row}/x"), *x, &mut out);
                set(format!("zone/{zone}/mesh/{col}/{row}/y"), *y, &mut out);
            }
            Command::SetZoneMute { zone, muted } => {
                set(
                    format!("zone/{zone}/mute"),
                    u8::from(*muted) as f32,
                    &mut out,
                );
            }
            Command::SetLiveControl { key, value } => {
                set(format!("master/{key}"), *value, &mut out);
            }
            Command::SetProjector { id, key, value } => {
                set(format!("projector/{id}/{key}"), *value, &mut out);
            }
            Command::QuickFx { layer, slot, on } => {
                set(
                    format!("quickfx/{layer}/{slot}"),
                    u8::from(*on) as f32,
                    &mut out,
                );
            }
            Command::Timeline(action) => match action {
                TimelineAction::Play => set("timeline/playing".into(), 1.0, &mut out),
                TimelineAction::Stop => set("timeline/playing".into(), 0.0, &mut out),
                TimelineAction::SetPosition(pos) => set("timeline/position".into(), *pos, &mut out),
                TimelineAction::EnableTimecode(on) => {
                    set("timeline/timecode".into(), u8::from(*on) as f32, &mut out)
                }
                TimelineAction::QuickSave => set("timeline/saved".into(), 1.0, &mut out),
            },
            Command::SetBlackout(value) => {
                set("safety/blackout".into(), u8::from(*value) as f32, &mut out);
            }
            Command::SetOutputEnabled(value) => {
                set("safety/output".into(), u8::from(*value) as f32, &mut out);
            }
            Command::SetPause(value) => {
                set("master/pause".into(), u8::from(*value) as f32, &mut out);
            }
            Command::OpenWorkspace { .. } => {
                set("workspace/open".into(), 1.0, &mut out);
            }
            Command::SaveWorkspace { .. } => {
                set("workspace/dirty".into(), 0.0, &mut out);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_clamps_and_reports_authoritative_value() {
        let mut backend = MockBackend::default();
        let feedback = backend
            .send(&Command::SetPosition {
                ids: vec![1],
                x: 3.0,
                y: -0.5,
            })
            .unwrap();
        assert_eq!(
            feedback[0],
            Feedback {
                key: "zone-live/1/x".into(),
                value: 1.0
            }
        );
    }

    #[test]
    fn feature_routes_mesh_and_timeline_separately() {
        assert_eq!(
            Command::SetZoneMeshPoint {
                zone: 1,
                col: 0,
                row: 0,
                x: 0.0,
                y: 0.0,
            }
            .feature(),
            Feature::ZoneMesh
        );
        assert_eq!(
            Command::Timeline(TimelineAction::Play).feature(),
            Feature::Timeline
        );
    }
}
