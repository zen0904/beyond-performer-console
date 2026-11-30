//! BEYOND Studio core: the command + capability contract shared by every backend.
//! The web UI sends the same commands (see app/studio/backend.ts); a backend
//! (OSC, PangoScript, SDK, mock) executes them and reports authoritative state.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability { Supported, ReadOnly, WriteOnly, Unsupported }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Feature {
    Selection, Position, Color, Presets, Cues, ShapeEditor, FxEditor, ZoneGeometry, ZoneMesh,
    Projector, ColorCalibration, Safety, Bam, LiveMaster, LiveCue, LiveZone, QuickFx,
    Timeline, Timecode, Workspace,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CueAction { Toggle, FlashOn, FlashOff, Restart }

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    SelectLasers(Vec<u32>),
    SetPosition { ids: Vec<u32>, x: f32, y: f32 },
    SetAttr { ids: Vec<u32>, attr: String, value: f32 },
    PlayCue { page: u32, slot: u32, action: CueAction },
    StopCue { page: u32, slot: u32 },
    StopAll,
    SetZoneGeometry { zone: u32, key: String, value: f32 },
    /// Clear live position/size/rotation offsets on these lasers' zones.
    ResetZoneLive { ids: Vec<u32> },
    SetLiveControl { key: String, value: f32 },
    SetProjector { id: u32, key: String, value: f32 },
    SetBlackout(bool),
    SetOutputEnabled(bool),
    SetPause(bool),
    SaveWorkspace { as_name: Option<String> },
}

impl Command {
    pub fn feature(&self) -> Feature {
        match self {
            Command::SelectLasers(_) => Feature::Selection,
            // Program-page position/size/rotation drive the zone's Live Control,
            // not zone geometry (calibration) and not the projector.
            Command::SetPosition { .. } | Command::SetAttr { .. } | Command::ResetZoneLive { .. } => Feature::LiveZone,
            Command::PlayCue { .. } | Command::StopCue { .. } | Command::StopAll => Feature::Cues,
            Command::SetZoneGeometry { .. } => Feature::ZoneGeometry,
            Command::SetLiveControl { .. } | Command::SetPause(_) => Feature::LiveMaster,
            Command::SetProjector { .. } => Feature::Projector,
            Command::SetBlackout(_) | Command::SetOutputEnabled(_) => Feature::Safety,
            Command::SaveWorkspace { .. } => Feature::Workspace,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum SendError { Unsupported(Feature), ReadOnly(Feature), Transport(String) }

/// Engine feedback: a value BEYOND reports back. The UI always displays these, never its own cache.
#[derive(Clone, Debug, PartialEq)]
pub struct Feedback { pub key: String, pub value: f32 }

pub trait Backend {
    fn name(&self) -> &str;
    fn capability(&self, f: Feature) -> Capability;
    fn execute(&mut self, cmd: &Command) -> Result<Vec<Feedback>, SendError>;

    /// Capability gate every backend gets for free.
    fn send(&mut self, cmd: &Command) -> Result<Vec<Feedback>, SendError> {
        let f = cmd.feature();
        match self.capability(f) {
            Capability::Unsupported => Err(SendError::Unsupported(f)),
            Capability::ReadOnly => Err(SendError::ReadOnly(f)),
            _ => self.execute(cmd),
        }
    }
}

/// In-memory engine used for UI development and tests.
#[derive(Default)]
pub struct MockBackend { pub values: BTreeMap<String, f32>, pub selection: Vec<u32> }

impl Backend for MockBackend {
    fn name(&self) -> &str { "Mock" }
    fn capability(&self, _f: Feature) -> Capability { Capability::Supported }
    fn execute(&mut self, cmd: &Command) -> Result<Vec<Feedback>, SendError> {
        let mut out = Vec::new();
        let mut set = |k: String, v: f32, out: &mut Vec<Feedback>| { self.values.insert(k.clone(), v); out.push(Feedback { key: k, value: v }); };
        match cmd {
            Command::SelectLasers(ids) => { self.selection = ids.clone(); }
            Command::SetPosition { ids, x, y } => for id in ids {
                set(format!("zone-live/{id}/x"), x.clamp(-1.0, 1.0), &mut out);
                set(format!("zone-live/{id}/y"), y.clamp(-1.0, 1.0), &mut out);
            },
            Command::SetAttr { ids, attr, value } => for id in ids { set(format!("zone-live/{id}/{attr}"), *value, &mut out); },
            Command::PlayCue { page, slot, action } => {
                let on = !matches!(action, CueAction::FlashOff);
                set(format!("cue/{page}/{slot}"), if on { 1.0 } else { 0.0 }, &mut out);
            }
            Command::StopCue { page, slot } => set(format!("cue/{page}/{slot}"), 0.0, &mut out),
            Command::StopAll => set("cue/all".into(), 0.0, &mut out),
            Command::ResetZoneLive { ids } => for id in ids {
                for k in ["x", "y", "rotation"] { set(format!("zone-live/{id}/{k}"), 0.0, &mut out); }
            },
            Command::SetZoneGeometry { zone, key, value } => set(format!("zone/{zone}/{key}"), *value, &mut out),
            Command::SetLiveControl { key, value } => set(format!("master/{key}"), *value, &mut out),
            Command::SetProjector { id, key, value } => set(format!("projector/{id}/{key}"), *value, &mut out),
            Command::SetBlackout(b) => set("safety/blackout".into(), *b as u8 as f32, &mut out),
            Command::SetOutputEnabled(b) => set("safety/output".into(), *b as u8 as f32, &mut out),
            Command::SetPause(b) => set("master/pause".into(), *b as u8 as f32, &mut out),
            Command::SaveWorkspace { .. } => set("workspace/dirty".into(), 0.0, &mut out),
        }
        Ok(out)
    }
}

/// Placeholder for the OSC backend: capability table only until the protocol map is verified.
pub struct BeyondOscBackend;
impl Backend for BeyondOscBackend {
    fn name(&self) -> &str { "BeyondOSC" }
    fn capability(&self, f: Feature) -> Capability {
        use Capability::*; use Feature::*;
        match f {
            Selection | Cues | LiveMaster | QuickFx => Supported,
            Position | Color | ZoneGeometry | Safety | LiveCue | LiveZone | Timeline => WriteOnly,
            Timecode => ReadOnly,
            _ => Unsupported,
        }
    }
    fn execute(&mut self, _cmd: &Command) -> Result<Vec<Feedback>, SendError> {
        Err(SendError::Transport("OSC transport not wired yet".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_clamps_and_reports_authoritative_value() {
        let mut b = MockBackend::default();
        let fb = b.send(&Command::SetPosition { ids: vec![1], x: 3.0, y: -0.5 }).unwrap();
        assert_eq!(fb[0], Feedback { key: "zone-live/1/x".into(), value: 1.0 });
    }

    #[test]
    fn capability_gate_blocks_unsupported() {
        let mut b = BeyondOscBackend;
        assert_eq!(b.send(&Command::SetProjector { id: 1, key: "scan".into(), value: 1.0 }), Err(SendError::Unsupported(Feature::Projector)));
        assert!(matches!(b.send(&Command::StopAll), Err(SendError::Transport(_))));
    }
}
