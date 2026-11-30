use crate::framegen::ShapeKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Laser {
    pub id: u32,
    pub name: String,
    pub stage: Vec2,
    pub zone_ids: Vec<u32>,
    pub pos: Vec2,
    pub size: Vec2,
    pub rotation: f32,
    pub zoom: f32,
    pub color: Rgba,
    #[serde(default)]
    pub fx: BTreeMap<String, f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaserPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<Vec2>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone_ids: Option<Vec<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pos: Option<Vec2>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<Vec2>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgba>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fx: Option<BTreeMap<String, f32>>,
}

impl LaserPatch {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PoolKind {
    Position,
    Color,
    Shape,
    Fx,
    Zone,
    Output,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builtin: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: u32,
    pub name: String,
    pub kind: PoolKind,
    pub values: BTreeMap<u32, LaserPatch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CueTrigger {
    Toggle,
    Flash,
    Restart,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cue {
    pub page: u32,
    pub slot: u32,
    pub name: String,
    pub color: String,
    pub shape: ShapeKind,
    pub running: bool,
    pub mode: CueTrigger,
    pub transition: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    pub delay: f32,
    pub content: BTreeMap<u32, LaserPatch>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<ShapeKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<CueTrigger>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_in: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_out: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<BTreeMap<u32, LaserPatch>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CueMode {
    Single,
    #[default]
    Multi,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgrammerState {
    pub lasers: Vec<Laser>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub presets: Vec<Preset>,
    #[serde(default)]
    pub cues: Vec<Cue>,
    #[serde(default)]
    pub selection: Vec<u32>,
    #[serde(default)]
    pub active_presets: BTreeMap<PoolKind, Option<u32>>,
    #[serde(default)]
    pub focused_cue: Option<String>,
    #[serde(default)]
    pub cue_mode: CueMode,
    #[serde(default)]
    pub touched: BTreeMap<u32, BTreeSet<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PresetOp {
    Delete,
    Rename,
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CueOp {
    Store,
    Update,
    Rename,
    Delete,
    Move,
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlayHow {
    Toggle,
    FlashOn,
    FlashOff,
    Restart,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ProgrammerCommand {
    SelectLasers {
        ids: Vec<u32>,
    },
    SaveGroup {
        name: String,
        members: Vec<u32>,
    },
    SetPosition {
        ids: Vec<u32>,
        pos: BTreeMap<u32, Vec2>,
    },
    SetAttr {
        ids: Vec<u32>,
        attr: String,
        value: f32,
    },
    SetLaserZones {
        laser: u32,
        zone_ids: Vec<u32>,
    },
    ApplyPreset {
        kind: PoolKind,
        id: u32,
        ids: Vec<u32>,
    },
    StorePreset {
        kind: PoolKind,
        id: u32,
        ids: Vec<u32>,
        #[serde(default)]
        name: Option<String>,
    },
    PresetOp {
        kind: PoolKind,
        op: PresetOp,
        id: u32,
        #[serde(default)]
        name: Option<String>,
    },
    MovePreset {
        kind: PoolKind,
        from: u32,
        to: u32,
        copy: bool,
    },
    PlayCue {
        page: u32,
        slot: u32,
        how: PlayHow,
    },
    StopCue {
        page: u32,
        slot: u32,
    },
    StopAll,
    FocusCue {
        page: u32,
        slot: u32,
    },
    SetCueMode {
        mode: CueMode,
    },
    CueOp {
        op: CueOp,
        page: u32,
        slot: u32,
        #[serde(default)]
        to: Option<u32>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        shape: Option<ShapeKind>,
    },
    SetCue {
        page: u32,
        slot: u32,
        patch: CuePatch,
    },
    Undo,
    Redo,
    Clear,
    ClearAll,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaserChange {
    pub id: u32,
    pub patch: LaserPatch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgrammerResult {
    pub state: ProgrammerState,
    pub laser_changes: Vec<LaserChange>,
}

#[derive(Clone, Debug, Default)]
pub struct ProgrammerEngine {
    pub state: ProgrammerState,
    past: Vec<ProgrammerState>,
    future: Vec<ProgrammerState>,
}

impl ProgrammerEngine {
    pub fn new(state: ProgrammerState) -> Self {
        Self {
            state,
            past: Vec::new(),
            future: Vec::new(),
        }
    }

    pub fn apply(&mut self, command: &ProgrammerCommand) -> ProgrammerResult {
        let before_state = self.state.clone();
        let before_lasers = self.state.lasers.clone();

        match command {
            ProgrammerCommand::Undo => {
                if let Some(previous) = self.past.pop() {
                    self.future.push(self.state.clone());
                    self.state = previous;
                }
            }
            ProgrammerCommand::Redo => {
                if let Some(next) = self.future.pop() {
                    self.past.push(self.state.clone());
                    self.state = next;
                }
            }
            _ => {
                if undoable(command) {
                    self.past.push(before_state);
                    if self.past.len() > 200 {
                        self.past.remove(0);
                    }
                    self.future.clear();
                }
                self.reduce(command);
            }
        }

        ProgrammerResult {
            laser_changes: diff_lasers(&before_lasers, &self.state.lasers),
            state: self.state.clone(),
        }
    }

    fn reduce(&mut self, command: &ProgrammerCommand) {
        match command {
            ProgrammerCommand::SelectLasers { ids } => {
                self.state.selection = unique(ids);
            }
            ProgrammerCommand::SaveGroup { name, members } => {
                let members = unique(members);
                if members.is_empty() {
                    return;
                }
                let id = next_group_id(&self.state.groups);
                self.state.groups.push(Group {
                    id,
                    name: name.clone(),
                    members,
                    builtin: None,
                });
            }
            ProgrammerCommand::SetPosition { ids, pos } => {
                for laser in selected_mut(&mut self.state.lasers, ids) {
                    if let Some(p) = pos.get(&laser.id) {
                        laser.pos = Vec2 {
                            x: p.x.clamp(-1.0, 1.0),
                            y: p.y.clamp(-1.0, 1.0),
                        };
                    }
                }
                self.touch(ids, "pos");
            }
            ProgrammerCommand::SetAttr { ids, attr, value } => {
                for laser in selected_mut(&mut self.state.lasers, ids) {
                    set_laser_attr(laser, attr, *value);
                }
                self.touch(ids, &attr_family(attr));
            }
            ProgrammerCommand::SetLaserZones { laser, zone_ids } => {
                if let Some(target) = self.state.lasers.iter_mut().find(|l| l.id == *laser) {
                    target.zone_ids = unique(zone_ids);
                    target.zone_ids.retain(|zone| *zone > 0);
                }
            }
            ProgrammerCommand::ApplyPreset { kind, id, ids } => {
                let Some(preset) = self
                    .state
                    .presets
                    .iter()
                    .find(|p| p.kind == *kind && p.id == *id)
                    .cloned()
                else {
                    return;
                };
                for laser in selected_mut(&mut self.state.lasers, ids) {
                    if let Some(patch) = preset.values.get(&laser.id) {
                        apply_patch(laser, patch);
                    }
                }
                self.state.active_presets.insert(*kind, Some(*id));
                for family in preset_families(*kind) {
                    self.touch(ids, family);
                }
            }
            ProgrammerCommand::StorePreset {
                kind,
                id,
                ids,
                name,
            } => {
                let mut values = BTreeMap::new();
                for laser in self.state.lasers.iter().filter(|l| ids.contains(&l.id)) {
                    values.insert(laser.id, preset_patch(laser, *kind));
                }

                if let Some(existing) = self
                    .state
                    .presets
                    .iter_mut()
                    .find(|p| p.kind == *kind && p.id == *id)
                {
                    existing.values.extend(values);
                    existing.modified = Some(false);
                    if let Some(name) = name {
                        existing.name = name.clone();
                    }
                } else {
                    self.state.presets.push(Preset {
                        id: *id,
                        name: name
                            .clone()
                            .unwrap_or_else(|| format!("{} {}", pool_name(*kind), id)),
                        kind: *kind,
                        values,
                        modified: None,
                    });
                }
                self.state.active_presets.insert(*kind, Some(*id));
            }
            ProgrammerCommand::PresetOp { kind, op, id, name } => match op {
                PresetOp::Release => {
                    self.state.active_presets.insert(*kind, None);
                }
                PresetOp::Delete => {
                    self.state
                        .presets
                        .retain(|p| !(p.kind == *kind && p.id == *id));
                    if self.state.active_presets.get(kind) == Some(&Some(*id)) {
                        self.state.active_presets.insert(*kind, None);
                    }
                }
                PresetOp::Rename => {
                    if let Some(p) = self
                        .state
                        .presets
                        .iter_mut()
                        .find(|p| p.kind == *kind && p.id == *id)
                    {
                        if let Some(name) = name {
                            p.name = name.clone();
                        }
                    }
                }
            },
            ProgrammerCommand::MovePreset {
                kind,
                from,
                to,
                copy,
            } => {
                if self
                    .state
                    .presets
                    .iter()
                    .any(|p| p.kind == *kind && p.id == *to)
                {
                    return;
                }
                let Some(index) = self
                    .state
                    .presets
                    .iter()
                    .position(|p| p.kind == *kind && p.id == *from)
                else {
                    return;
                };
                let mut moved = self.state.presets[index].clone();
                moved.id = *to;
                if *copy {
                    self.state.presets.push(moved);
                } else {
                    self.state.presets[index] = moved;
                }
            }
            ProgrammerCommand::PlayCue { page, slot, how } => {
                self.play_cue(*page, *slot, *how);
            }
            ProgrammerCommand::StopCue { page, slot } => {
                if let Some(cue) = self
                    .state
                    .cues
                    .iter_mut()
                    .find(|c| c.page == *page && c.slot == *slot)
                {
                    cue.running = false;
                }
            }
            ProgrammerCommand::StopAll => {
                for cue in &mut self.state.cues {
                    cue.running = false;
                }
            }
            ProgrammerCommand::FocusCue { page, slot } => {
                self.state.focused_cue = Some(cue_key(*page, *slot));
            }
            ProgrammerCommand::SetCueMode { mode } => {
                self.state.cue_mode = *mode;
            }
            ProgrammerCommand::CueOp {
                op,
                page,
                slot,
                to,
                name,
                shape,
            } => self.cue_op(*op, *page, *slot, *to, name.as_deref(), *shape),
            ProgrammerCommand::SetCue { page, slot, patch } => {
                if let Some(cue) = self
                    .state
                    .cues
                    .iter_mut()
                    .find(|cue| cue.page == *page && cue.slot == *slot)
                {
                    apply_cue_patch(cue, patch);
                }
            }
            ProgrammerCommand::Undo | ProgrammerCommand::Redo => {
                // History is handled in apply().
            }
            ProgrammerCommand::Clear => {
                if !self.state.selection.is_empty() {
                    self.state.selection.clear();
                } else if !self.state.touched.is_empty() {
                    self.state.touched.clear();
                }
            }
            ProgrammerCommand::ClearAll => {
                self.state.selection.clear();
                self.state.touched.clear();
            }
        }
    }

    fn play_cue(&mut self, page: u32, slot: u32, how: PlayHow) {
        let key = cue_key(page, slot);
        let target = self
            .state
            .cues
            .iter()
            .position(|c| c.page == page && c.slot == slot);
        let Some(target) = target else {
            return;
        };
        if self.state.cues[target].name.is_empty() {
            return;
        }

        if self.state.cue_mode == CueMode::Single && how != PlayHow::FlashOff {
            for cue in &mut self.state.cues {
                cue.running = false;
            }
        }

        let running = match how {
            PlayHow::Toggle => !self.state.cues[target].running,
            PlayHow::FlashOff => false,
            PlayHow::FlashOn | PlayHow::Restart => true,
        };
        self.state.cues[target].running = running;
        self.state.focused_cue = Some(key);

        if running {
            let content = self.state.cues[target].content.clone();
            for laser in &mut self.state.lasers {
                if let Some(patch) = content.get(&laser.id) {
                    apply_patch(laser, patch);
                }
            }
        }
    }

    fn cue_op(
        &mut self,
        op: CueOp,
        page: u32,
        slot: u32,
        to: Option<u32>,
        name: Option<&str>,
        shape: Option<ShapeKind>,
    ) {
        let Some(index) = self
            .state
            .cues
            .iter()
            .position(|c| c.page == page && c.slot == slot)
        else {
            return;
        };

        match op {
            CueOp::Store | CueOp::Update => {
                let existing = self.state.cues[index].clone();
                let mut content = if op == CueOp::Update {
                    existing.content.clone()
                } else {
                    BTreeMap::new()
                };

                for (id, families) in &self.state.touched {
                    let Some(laser) = self.state.lasers.iter().find(|l| l.id == *id) else {
                        continue;
                    };
                    let patch = content.entry(*id).or_default();
                    for family in families {
                        store_family(patch, laser, family);
                    }
                }

                self.state.cues[index].content = content;
                if self.state.cues[index].name.is_empty() {
                    self.state.cues[index].name = name
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| format!("Cue {slot}"));
                }
                if self.state.cues[index].color.is_empty() {
                    self.state.cues[index].color = "#3b7bff".into();
                }
                if let Some(shape) = shape {
                    self.state.cues[index].shape = shape;
                }
            }
            CueOp::Rename => {
                if let Some(name) = name {
                    self.state.cues[index].name = name.to_owned();
                }
            }
            CueOp::Delete => {
                let cue = &mut self.state.cues[index];
                cue.name.clear();
                cue.color.clear();
                cue.running = false;
                cue.content.clear();
            }
            CueOp::Move | CueOp::Copy => {
                let Some(to) = to else {
                    return;
                };
                let Some(destination) = self
                    .state
                    .cues
                    .iter()
                    .position(|c| c.page == page && c.slot == to)
                else {
                    return;
                };
                if !self.state.cues[destination].name.is_empty() {
                    return;
                }

                let mut copied = self.state.cues[index].clone();
                copied.slot = to;
                copied.running = false;
                self.state.cues[destination] = copied;

                if op == CueOp::Move {
                    let cue = &mut self.state.cues[index];
                    cue.name.clear();
                    cue.color.clear();
                    cue.running = false;
                    cue.content.clear();
                }
            }
        }
    }

    fn touch(&mut self, ids: &[u32], family: &str) {
        for id in ids {
            self.state
                .touched
                .entry(*id)
                .or_default()
                .insert(family.to_owned());
        }
    }
}

fn apply_cue_patch(cue: &mut Cue, patch: &CuePatch) {
    if let Some(page) = patch.page {
        cue.page = page;
    }
    if let Some(slot) = patch.slot {
        cue.slot = slot;
    }
    if let Some(name) = &patch.name {
        cue.name = name.clone();
    }
    if let Some(color) = &patch.color {
        cue.color = color.clone();
    }
    if let Some(shape) = patch.shape {
        cue.shape = shape;
    }
    if let Some(running) = patch.running {
        cue.running = running;
    }
    if let Some(mode) = patch.mode {
        cue.mode = mode;
    }
    if let Some(transition) = patch.transition {
        cue.transition = transition.max(0.0);
    }
    if let Some(fade_in) = patch.fade_in {
        cue.fade_in = fade_in.max(0.0);
    }
    if let Some(fade_out) = patch.fade_out {
        cue.fade_out = fade_out.max(0.0);
    }
    if let Some(delay) = patch.delay {
        cue.delay = delay.max(0.0);
    }
    if let Some(content) = &patch.content {
        cue.content = content.clone();
    }
}

fn undoable(command: &ProgrammerCommand) -> bool {
    matches!(
        command,
        ProgrammerCommand::SelectLasers { .. }
            | ProgrammerCommand::SaveGroup { .. }
            | ProgrammerCommand::SetPosition { .. }
            | ProgrammerCommand::SetAttr { .. }
            | ProgrammerCommand::SetLaserZones { .. }
            | ProgrammerCommand::ApplyPreset { .. }
            | ProgrammerCommand::StorePreset { .. }
            | ProgrammerCommand::PresetOp { .. }
            | ProgrammerCommand::MovePreset { .. }
            | ProgrammerCommand::SetCueMode { .. }
            | ProgrammerCommand::CueOp { .. }
            | ProgrammerCommand::SetCue { .. }
    )
}

fn next_group_id(groups: &[Group]) -> String {
    let mut n = 1u32;
    loop {
        let candidate = format!("g{n}");
        if !groups.iter().any(|group| group.id == candidate) {
            return candidate;
        }
        n = n.saturating_add(1);
    }
}

fn cue_key(page: u32, slot: u32) -> String {
    format!("{page}:{slot}")
}

fn selected_mut<'a>(
    lasers: &'a mut [Laser],
    ids: &'a [u32],
) -> impl Iterator<Item = &'a mut Laser> + 'a {
    lasers.iter_mut().filter(|l| ids.contains(&l.id))
}

fn unique(ids: &[u32]) -> Vec<u32> {
    let mut seen = BTreeSet::new();
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}

fn set_laser_attr(laser: &mut Laser, attr: &str, value: f32) {
    match attr {
        "x" => laser.pos.x = value.clamp(-1.0, 1.0),
        "y" => laser.pos.y = value.clamp(-1.0, 1.0),
        "sizeX" => laser.size.x = value.clamp(0.0, 1.0),
        "sizeY" => laser.size.y = value.clamp(0.0, 1.0),
        "rotation" => laser.rotation = value.clamp(-180.0, 180.0),
        "zoom" => laser.zoom = value.clamp(0.0, 1.0),
        "r" => laser.color.r = value.clamp(0.0, 1.0),
        "g" => laser.color.g = value.clamp(0.0, 1.0),
        "b" => laser.color.b = value.clamp(0.0, 1.0),
        "a" => laser.color.a = value.clamp(0.0, 1.0),
        other => {
            laser.fx.insert(other.to_owned(), value);
        }
    }
}

fn attr_family(attr: &str) -> String {
    match attr {
        "x" | "y" => "pos".into(),
        "sizeX" | "sizeY" => "size".into(),
        "r" | "g" | "b" | "a" => "color".into(),
        "rotation" | "zoom" => attr.into(),
        other => other.into(),
    }
}

fn preset_families(kind: PoolKind) -> &'static [&'static str] {
    match kind {
        PoolKind::Position => &["pos"],
        PoolKind::Color => &["color"],
        PoolKind::Shape => &["size", "rotation", "zoom"],
        PoolKind::Fx => &["fx"],
        PoolKind::Zone | PoolKind::Output => &[],
    }
}

fn preset_patch(laser: &Laser, kind: PoolKind) -> LaserPatch {
    match kind {
        PoolKind::Position => LaserPatch {
            pos: Some(laser.pos),
            ..Default::default()
        },
        PoolKind::Color => LaserPatch {
            color: Some(laser.color),
            ..Default::default()
        },
        PoolKind::Shape => LaserPatch {
            size: Some(laser.size),
            rotation: Some(laser.rotation),
            zoom: Some(laser.zoom),
            ..Default::default()
        },
        PoolKind::Fx => LaserPatch {
            fx: Some(laser.fx.clone()),
            ..Default::default()
        },
        PoolKind::Zone | PoolKind::Output => LaserPatch::default(),
    }
}

fn store_family(patch: &mut LaserPatch, laser: &Laser, family: &str) {
    match family {
        "pos" => patch.pos = Some(laser.pos),
        "size" => patch.size = Some(laser.size),
        "color" => patch.color = Some(laser.color),
        "rotation" => patch.rotation = Some(laser.rotation),
        "zoom" => patch.zoom = Some(laser.zoom),
        "fx" => patch.fx = Some(laser.fx.clone()),
        other => {
            let Some(value) = laser.fx.get(other).copied() else {
                return;
            };
            patch
                .fx
                .get_or_insert_with(BTreeMap::new)
                .insert(other.to_owned(), value);
        }
    }
}

fn apply_patch(laser: &mut Laser, patch: &LaserPatch) {
    if let Some(name) = &patch.name {
        laser.name = name.clone();
    }
    if let Some(stage) = patch.stage {
        laser.stage = stage;
    }
    if let Some(zone_ids) = &patch.zone_ids {
        laser.zone_ids = unique(zone_ids);
    }
    if let Some(pos) = patch.pos {
        laser.pos = pos;
    }
    if let Some(size) = patch.size {
        laser.size = size;
    }
    if let Some(rotation) = patch.rotation {
        laser.rotation = rotation;
    }
    if let Some(zoom) = patch.zoom {
        laser.zoom = zoom;
    }
    if let Some(color) = patch.color {
        laser.color = color;
    }
    if let Some(fx) = &patch.fx {
        laser.fx.extend(fx.clone());
    }
}

fn diff_lasers(before: &[Laser], after: &[Laser]) -> Vec<LaserChange> {
    let mut changes = Vec::new();
    for current in after {
        let Some(previous) = before.iter().find(|l| l.id == current.id) else {
            continue;
        };
        let mut patch = LaserPatch::default();
        if current.name != previous.name {
            patch.name = Some(current.name.clone());
        }
        if current.stage != previous.stage {
            patch.stage = Some(current.stage);
        }
        if current.zone_ids != previous.zone_ids {
            patch.zone_ids = Some(current.zone_ids.clone());
        }
        if current.pos != previous.pos {
            patch.pos = Some(current.pos);
        }
        if current.size != previous.size {
            patch.size = Some(current.size);
        }
        if current.rotation != previous.rotation {
            patch.rotation = Some(current.rotation);
        }
        if current.zoom != previous.zoom {
            patch.zoom = Some(current.zoom);
        }
        if current.color != previous.color {
            patch.color = Some(current.color);
        }
        if current.fx != previous.fx {
            let changed = current
                .fx
                .iter()
                .filter_map(|(key, value)| {
                    (previous.fx.get(key) != Some(value)).then(|| (key.clone(), *value))
                })
                .collect::<BTreeMap<_, _>>();
            if !changed.is_empty() {
                patch.fx = Some(changed);
            }
        }
        if !patch.is_empty() {
            changes.push(LaserChange {
                id: current.id,
                patch,
            });
        }
    }
    changes
}

fn pool_name(kind: PoolKind) -> &'static str {
    match kind {
        PoolKind::Position => "position",
        PoolKind::Color => "color",
        PoolKind::Shape => "shape",
        PoolKind::Fx => "fx",
        PoolKind::Zone => "zone",
        PoolKind::Output => "output",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laser(id: u32) -> Laser {
        Laser {
            id,
            name: format!("L{id}"),
            stage: Vec2::default(),
            zone_ids: vec![id],
            pos: Vec2::default(),
            size: Vec2 { x: 0.6, y: 0.6 },
            rotation: 0.0,
            zoom: 0.5,
            color: Rgba {
                r: 0.2,
                g: 0.6,
                b: 1.0,
                a: 1.0,
            },
            fx: BTreeMap::new(),
        }
    }

    fn empty_cue(slot: u32) -> Cue {
        Cue {
            page: 1,
            slot,
            name: String::new(),
            color: String::new(),
            shape: ShapeKind::Circle,
            running: false,
            mode: CueTrigger::Toggle,
            transition: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            delay: 0.0,
            content: BTreeMap::new(),
        }
    }

    fn engine() -> ProgrammerEngine {
        ProgrammerEngine::new(ProgrammerState {
            lasers: vec![laser(1), laser(2)],
            cues: vec![empty_cue(1), empty_cue(2)],
            ..Default::default()
        })
    }

    #[test]
    fn command_json_matches_cloud_command_shape() {
        let cmd: ProgrammerCommand =
            serde_json::from_str(r#"{"t":"setAttr","ids":[1,2],"attr":"r","value":0.75}"#).unwrap();
        assert!(matches!(cmd, ProgrammerCommand::SetAttr { .. }));
    }

    #[test]
    fn store_and_apply_position_preset_is_per_laser() {
        let mut e = engine();
        e.apply(&ProgrammerCommand::SetPosition {
            ids: vec![1, 2],
            pos: BTreeMap::from([(1, Vec2 { x: -0.5, y: 0.2 }), (2, Vec2 { x: 0.5, y: 0.2 })]),
        });
        e.apply(&ProgrammerCommand::StorePreset {
            kind: PoolKind::Position,
            id: 10,
            ids: vec![1, 2],
            name: Some("Fan".into()),
        });
        e.apply(&ProgrammerCommand::SetPosition {
            ids: vec![1, 2],
            pos: BTreeMap::from([(1, Vec2::default()), (2, Vec2::default())]),
        });
        e.apply(&ProgrammerCommand::ApplyPreset {
            kind: PoolKind::Position,
            id: 10,
            ids: vec![1, 2],
        });

        assert_eq!(e.state.lasers[0].pos.x, -0.5);
        assert_eq!(e.state.lasers[1].pos.x, 0.5);
    }

    #[test]
    fn cue_store_only_records_touched_families() {
        let mut e = engine();
        e.apply(&ProgrammerCommand::SetAttr {
            ids: vec![1],
            attr: "r".into(),
            value: 1.0,
        });
        e.apply(&ProgrammerCommand::SetAttr {
            ids: vec![1],
            attr: "speed".into(),
            value: 0.8,
        });
        e.apply(&ProgrammerCommand::CueOp {
            op: CueOp::Store,
            page: 1,
            slot: 1,
            to: None,
            name: Some("Hit".into()),
            shape: Some(ShapeKind::Star),
        });

        let patch = e.state.cues[0].content.get(&1).unwrap();
        assert!(patch.color.is_some());
        assert_eq!(patch.fx.as_ref().unwrap().get("speed"), Some(&0.8));
        assert!(patch.pos.is_none());
        assert_eq!(e.state.cues[0].shape, ShapeKind::Star);
    }

    #[test]
    fn single_cue_stops_previous_and_applies_new_content() {
        let mut e = engine();
        e.state.cue_mode = CueMode::Single;
        e.state.cues[0].name = "A".into();
        e.state.cues[0].running = true;
        e.state.cues[1].name = "B".into();
        e.state.cues[1].content.insert(
            1,
            LaserPatch {
                pos: Some(Vec2 { x: 0.7, y: -0.2 }),
                ..Default::default()
            },
        );

        let result = e.apply(&ProgrammerCommand::PlayCue {
            page: 1,
            slot: 2,
            how: PlayHow::Toggle,
        });

        assert!(!e.state.cues[0].running);
        assert!(e.state.cues[1].running);
        assert_eq!(e.state.lasers[0].pos.x, 0.7);
        assert_eq!(result.laser_changes.len(), 1);
    }

    #[test]
    fn undo_redo_restores_programmer_and_returns_laser_diff() {
        let mut e = engine();
        e.apply(&ProgrammerCommand::SetAttr {
            ids: vec![1],
            attr: "r".into(),
            value: 0.9,
        });
        assert_eq!(e.state.lasers[0].color.r, 0.9);

        let undone = e.apply(&ProgrammerCommand::Undo);
        assert_eq!(e.state.lasers[0].color.r, 0.2);
        assert_eq!(undone.laser_changes.len(), 1);

        let redone = e.apply(&ProgrammerCommand::Redo);
        assert_eq!(e.state.lasers[0].color.r, 0.9);
        assert_eq!(redone.laser_changes.len(), 1);
    }

    #[test]
    fn set_cue_accepts_cloud_partial_cue_patch() {
        let mut e = engine();
        let cmd: ProgrammerCommand = serde_json::from_str(
            r#"{"t":"setCue","page":1,"slot":1,"patch":{"transition":2.5,"fadeIn":1.2,"fadeOut":0.7,"delay":0.25,"name":"Build"}}"#,
        )
        .unwrap();
        e.apply(&cmd);
        let cue = &e.state.cues[0];
        assert_eq!(cue.name, "Build");
        assert_eq!(cue.transition, 2.5);
        assert_eq!(cue.fade_in, 1.2);
        assert_eq!(cue.fade_out, 0.7);
        assert_eq!(cue.delay, 0.25);
    }

    #[test]
    fn set_laser_zones_matches_cloud_json_and_updates_laser() {
        let mut e = engine();
        let cmd: ProgrammerCommand =
            serde_json::from_str(r#"{"t":"setLaserZones","laser":1,"zoneIds":[3,1,3,0]}"#).unwrap();
        let result = e.apply(&cmd);
        assert_eq!(result.state.lasers[0].zone_ids, vec![3, 1]);
        assert_eq!(result.laser_changes.len(), 1);
        assert_eq!(
            result.laser_changes[0].patch.zone_ids.as_deref(),
            Some(&[3, 1][..])
        );
    }

    #[test]
    fn save_group_matches_cloud_command_and_uses_stable_id() {
        let mut e = engine();
        e.state.groups = vec![
            Group {
                id: "all".into(),
                name: "ALL".into(),
                members: vec![1, 2],
                builtin: Some(true),
            },
            Group {
                id: "g1".into(),
                name: "Existing".into(),
                members: vec![2],
                builtin: None,
            },
        ];

        let cmd: ProgrammerCommand =
            serde_json::from_str(r#"{"t":"saveGroup","name":"Pair","members":[2,1,2]}"#).unwrap();
        e.apply(&cmd);

        let group = e.state.groups.last().unwrap();
        assert_eq!(group.id, "g2");
        assert_eq!(group.name, "Pair");
        assert_eq!(group.members, vec![2, 1]);

        e.apply(&ProgrammerCommand::Undo);
        assert_eq!(e.state.groups.len(), 2);
        e.apply(&ProgrammerCommand::Redo);
        assert_eq!(e.state.groups.last().unwrap().id, "g2");
    }

    #[test]
    fn clear_follows_ma_selection_then_programmer_chain() {
        let mut e = engine();
        e.state.selection = vec![1];
        e.state.touched.insert(1, BTreeSet::from(["pos".into()]));

        e.apply(&ProgrammerCommand::Clear);
        assert!(e.state.selection.is_empty());
        assert!(!e.state.touched.is_empty());

        e.apply(&ProgrammerCommand::Clear);
        assert!(e.state.touched.is_empty());
    }
}
