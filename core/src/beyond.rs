use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

use crate::{
    osc::{OscArg, OscClient, OscMessage},
    pangoscript::TalkClient,
    Backend, Capability, Command, CueAction, CueMode, Feature, Feedback, GridClickMode, PageDirection, SendError, TimelineAction,
    ZonePoint,
};

#[derive(Clone, Debug)]
pub struct BeyondConfig {
    pub host: String,
    pub osc_port: u16,
    pub local_osc_port: u16,
    pub talk_tcp_port: u16,
    /// Logical Studio zone id -> BEYOND zero-based OSC zone index.
    /// If absent, logical zone 1 maps to BEYOND zone index 0.
    pub zone_map: BTreeMap<u32, u32>,
    /// Studio laser id -> one or more logical Studio zone ids.
    /// If a laser has no entry, it falls back to a same-numbered zone for backward compatibility.
    pub laser_zones: BTreeMap<u32, Vec<u32>>,
}

impl Default for BeyondConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            // Pangolin's documented defaults: BEYOND OSC Server input 8000,
            // BEYOND OSC Client output 9000. Configure BEYOND's output destination
            // IP to the machine running this backend.
            osc_port: 8000,
            local_osc_port: 9000,
            talk_tcp_port: 16063,
            zone_map: BTreeMap::new(),
            laser_zones: BTreeMap::new(),
        }
    }
}

/// One decoded OSC return value, preserving BEYOND's numeric and string properties.
#[derive(Clone, Debug, serde::Serialize)]
pub struct OscFeedback {
    pub key: String,
    pub value: serde_json::Value,
}

pub struct BeyondBackend {
    config: BeyondConfig,
    osc: OscClient,
    talk: Option<TalkClient>,
    selection: Vec<u32>,
}

impl BeyondBackend {
    pub fn connect(config: BeyondConfig) -> io::Result<Self> {
        let osc = OscClient::connect(&config.host, config.osc_port, config.local_osc_port)?;
        Ok(Self {
            config,
            osc,
            talk: None,
            selection: Vec::new(),
        })
    }

    pub fn enable_talk(&mut self) -> io::Result<()> {
        self.talk = Some(TalkClient::connect(
            &self.config.host,
            self.config.talk_tcp_port,
        )?);
        Ok(())
    }

    pub fn talk_enabled(&self) -> bool {
        self.talk.is_some()
    }

    pub fn osc_local_addr(&self) -> io::Result<std::net::SocketAddr> {
        self.osc.local_addr()
    }

    /// Open BEYOND's original Projection Zones dialog. Zone-to-projector
    /// assignments are persisted by that dialog, not the generic /b/ setter.
    pub fn open_projection_zones_dialog(&self) -> Result<(), SendError> {
        self.send_osc("/beyond/general/ProjectionZonesDialog", vec![])
    }

    /// Direct BEYOND object gateway. Example property "Master.Brightness" becomes
    /// OSC address "/b/master/brightness" and receives native /b/ feedback.
    pub fn set_object_f32(&self, property: &str, value: f32) -> Result<(), SendError> {
        self.send_osc(object_to_b_address(property)?, vec![OscArg::Float(value)])
    }

    /// Ask BEYOND to watch one PangoScript-accessible property and emit OSC feedback.
    /// BEYOND's OSC Client output must point at this backend's local OSC address.
    pub fn register_feedback(
        &mut self,
        osc_address: &str,
        object_property: &str,
    ) -> Result<(), SendError> {
        if !osc_address.starts_with('/') {
            return Err(SendError::Transport(
                "OSC feedback address must start with '/'".into(),
            ));
        }
        self.talk_command(&format!(
            "RegisterOscFeedback {},{}",
            pango_string(osc_address),
            pango_string(object_property)
        ))
    }

    pub fn reset_feedback(&mut self) -> Result<(), SendError> {
        self.talk_command("ResetOscFeedback")
    }

    /// Ask BEYOND to evaluate GetTimeCode and send the numeric result through its
    /// OSC Client. This works on 5.6 without the 5.8 HTTP API.
    pub fn query_timecode(&mut self, osc_address: &str) -> Result<(), SendError> {
        self.query_expression(osc_address, "GetTimeCode")
    }

    pub fn query_cue_playing(
        &mut self,
        osc_address: &str,
        page: u32,
        slot: u32,
    ) -> Result<(), SendError> {
        self.query_expression(osc_address, &format!("CuePlaying({page},{slot})"))
    }

    pub fn query_cue_empty(
        &mut self,
        osc_address: &str,
        page: u32,
        slot: u32,
    ) -> Result<(), SendError> {
        self.query_expression(osc_address, &format!("CueEmpty({page},{slot})"))
    }

    pub fn query_cue_caption_color(
        &mut self,
        osc_address: &str,
        page: u32,
        slot: u32,
    ) -> Result<(), SendError> {
        self.query_expression(osc_address, &format!("GetCueCaptionColor({page},{slot})"))
    }

    /// BEYOND's native Cue caption color is 0x00BBGGRR (GDI order).
    pub fn set_cue_caption_color(
        &mut self,
        page: u32,
        slot: u32,
        gdi_color: u32,
    ) -> Result<(), SendError> {
        self.talk_command(&format!("SetCueCaptionColor {page},{slot},{gdi_color}"))
    }

    /// WS is the original BEYOND Workspace Object Tree. A Cue's Caption is
    /// zero-based WS.<page>.<slot>.Caption and accepts an OSC string setter.
    pub fn set_cue_caption(&self, page: u32, slot: u32, caption: &str) -> Result<(), SendError> {
        if page == 0 || slot == 0 {
            return Err(SendError::Transport(
                "Cue page and slot are one-based".into(),
            ));
        }
        self.send_osc(
            format!("/b/WS/{}/{}/Caption", page - 1, slot - 1),
            vec![OscArg::Str(caption.to_owned())],
        )
    }

    /// BEYOND's built-in file importer, using PangoScript rather than
    /// allocating undocumented Delphi Cue objects ourselves.
    /// LoadCue is marked experimental by Pangolin; callers must confirm the
    /// original Cue with read_native_raw_cue before treating it as stored.
    pub fn import_cue_file(
        &mut self, page_name: &str, slot: u32, file: &std::path::Path,
    ) -> Result<(), SendError> {
        if slot == 0 || slot > 256 {
            return Err(SendError::Transport("Invalid native Cue destination".into()));
        }
        let name = file.to_str().ok_or_else(|| {
            SendError::Transport("Native Cue import path is not UTF-8".into())
        })?;
        for text in [name, page_name] {
            if text.is_empty() || text.contains('"') || text.contains('\n') || text.contains('\r') {
                return Err(SendError::Transport("Invalid native Cue import path or page name".into()));
            }
        }
        // BEYOND LoadCue replaces the content of the CURRENT focused Cue of the
        // visible main grid. Verified on BEYOND 5.5 build 2030 (2026-12-03):
        // SetPage/SelectPage numbers follow the visible category's tabs and can
        // silently leave another page on screen, while FocusCellIndex then moves
        // focus on that wrong page. SelectPageName switches category and page
        // together, so select by the page's unique name.
        self.talk_command("SelectGrid 1")?;
        self.talk_command(&format!("SelectPageName \"{page_name}\""))?;
        self.talk_command(&format!("FocusCellIndex {slot}"))?;
        self.talk_command(&format!("LoadCue \"{name}\""))
    }

    /// A few PangoScript lines used to point BEYOND's main grid at a Cue (never anything else).
    pub fn grid_script(&mut self, lines: &[String]) -> Result<(), SendError> {
        for l in lines {
            let ok = l == "SelectGrid 1"
                || l.starts_with("SelectPageName \"") && !l[16..].contains(['\n', '\r']) && l.ends_with('"') && l[16..l.len() - 1].find('"').is_none()
                || l.strip_prefix("FocusCellIndex ").is_some_and(|n| n.parse::<u32>().is_ok())
                || l.strip_prefix("SelectCue ").is_some_and(|a| {
                    let p: Vec<&str> = a.split(',').collect();
                    p.len() == 3 && p.iter().all(|x| x.parse::<u32>().is_ok()) && matches!(p[2], "0" | "1")
                });
            if !ok { return Err(SendError::Transport(format!("grid script line not allowed: {l}"))); }
            // A busy BEYOND redraws its grid after each selection; give it time to answer.
            if self.talk.is_none() { self.enable_talk().map_err(io_err)?; }
            if let Some(t) = self.talk.as_mut() { t.set_read_timeout(std::time::Duration::from_millis(2000)); }
            self.talk_command(l)?;
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        Ok(())
    }

    /// Native Cue Brightness belongs to the selected BEYOND grid Cue, not
    /// Studio's global Master Brightness.
    pub fn set_cue_brightness(
        &self,
        page: u32,
        slot: u32,
        brightness: f32,
    ) -> Result<(), SendError> {
        if page == 0 || slot == 0 {
            return Err(SendError::Transport(
                "Cue page and slot are one-based".into(),
            ));
        }
        self.send_osc(
            format!("/b/WS/{}/{}/Brightness", page - 1, slot - 1),
            vec![OscArg::Float(brightness)],
        )
    }

    /// Read all scalar properties exposed by the native Projector Object Tree.
    /// Feedback is emitted asynchronously with keys:
    ///   "{address_prefix}/projector/{logical_id}/{NativePropertyName}"
    /// The logical ID is one-based; the PangoScript Projector array index is zero-based.
    pub fn query_projector(
        &mut self,
        address_prefix: &str,
        logical_id: u32,
    ) -> Result<(), SendError> {
        if logical_id == 0 {
            return Err(SendError::Transport(
                "projector ID must be at least 1".into(),
            ));
        }
        let native_index = self.projector_index(logical_id);
        for name in crate::projector::READABLE_PROJECTOR_SCALARS {
            self.query_object(
                &format!("{address_prefix}/projector/{logical_id}/{name}"),
                &format!("Projector.{native_index}.{name}"),
            )?;
        }
        Ok(())
    }

    /// One-shot read of a PangoScript object property. The property grammar is
    /// deliberately limited to dotted identifiers/indexes; arbitrary script text
    /// is not accepted through this API.
    pub fn query_object(
        &mut self,
        osc_address: &str,
        object_property: &str,
    ) -> Result<(), SendError> {
        if !valid_object_property(object_property) {
            return Err(SendError::Transport(
                "invalid BEYOND object property".into(),
            ));
        }
        self.query_expression(osc_address, object_property)
    }

    fn query_expression(&mut self, osc_address: &str, expression: &str) -> Result<(), SendError> {
        if !valid_osc_address(osc_address) {
            return Err(SendError::Transport("invalid OSC query address".into()));
        }
        self.talk_command(&format!(
            "OscOut {}, {}",
            pango_string(osc_address),
            expression
        ))
    }

    pub fn poll_osc_feedback(&self) -> Result<Vec<OscFeedback>, SendError> {
        let packets = self.osc.poll().map_err(io_err)?;
        let mut out = Vec::new();
        for msg in packets {
            // The Object Tree's Cue Caption is text, unlike scalar projector/Cue
            // parameters. Retain the OSC type instead of discarding non-floats.
            let value = match msg.args.first() {
                Some(OscArg::Str(text)) => serde_json::Value::String(text.clone()),
                Some(OscArg::True) => serde_json::json!(true),
                Some(OscArg::False) => serde_json::json!(false),
                Some(arg) => match numeric_arg(arg) {
                    Some(number) => serde_json::json!(number),
                    None => continue,
                },
                None => continue,
            };
            out.push(OscFeedback {
                key: msg.address,
                value,
            });
        }
        Ok(out)
    }

    fn zone_index(&self, logical_id: u32) -> u32 {
        self.config
            .zone_map
            .get(&logical_id)
            .copied()
            .unwrap_or_else(|| logical_id.saturating_sub(1))
    }

    fn laser_zone_indices(&self, laser_id: u32) -> Vec<u32> {
        let logical = self
            .config
            .laser_zones
            .get(&laser_id)
            .cloned()
            .unwrap_or_else(|| vec![laser_id]);

        logical
            .into_iter()
            .filter(|zone| *zone > 0)
            .map(|zone| self.zone_index(zone))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    fn selected_zone_indices(&self, laser_ids: &[u32]) -> Vec<u32> {
        laser_ids
            .iter()
            .flat_map(|laser| self.laser_zone_indices(*laser))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    fn set_laser_zones(&mut self, laser: u32, zone_ids: &[u32]) {
        let zones = zone_ids
            .iter()
            .copied()
            .filter(|zone| *zone > 0)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        self.config.laser_zones.insert(laser, zones);
    }

    fn projector_index(&self, logical_id: u32) -> u32 {
        logical_id.saturating_sub(1)
    }

    fn send_osc(&self, address: impl Into<String>, args: Vec<OscArg>) -> Result<(), SendError> {
        self.osc
            .send(&OscMessage::new(address, args))
            .map_err(io_err)?;
        Ok(())
    }

    fn talk_command(&mut self, command: &str) -> Result<(), SendError> {
        // The bridge is allowed to start before BEYOND. Connect lazily on the first
        // Talk-dependent command, so Windows/BEYOND startup order does not matter.
        if self.talk.is_none() {
            self.enable_talk().map_err(io_err)?;
        }

        let result = self
            .talk
            .as_mut()
            .expect("Talk client was initialized above")
            .send(command);

        let replies = match result {
            Ok(replies) => replies,
            Err(e) => {
                // Drop the dead stream. Do not replay this command automatically:
                // the write may have reached BEYOND before the read failed, and
                // repeating a cue/FX command could execute it twice. The next
                // command reconnects cleanly.
                self.talk = None;
                return Err(io_err(e));
            }
        };

        if replies
            .iter()
            .any(|s| s.to_ascii_uppercase().contains("ERROR"))
        {
            return Err(SendError::Transport(format!(
                "BEYOND Talk rejected {command}: {replies:?}"
            )));
        }
        Ok(())
    }

    fn send_zone_live(&self, zone: u32, attr: &str, value: f32) -> Result<(), SendError> {
        self.send_osc(
            format!("/beyond/zone/{zone}/livecontrol/{attr}"),
            vec![OscArg::Float(value)],
        )
    }

    fn reset_zone_live_zone(&mut self, logical_zone: u32) -> Result<(), SendError> {
        let zone = self.zone_index(logical_zone);
        if let Some(talk) = self.talk.as_mut() {
            // PangoScript zone indexes are 1-based while the OSC zone path is zero-based.
            talk.send(&format!("ControlZone {}", zone + 1))
                .map_err(io_err)?;
            let replies = talk.send("ResetLiveControl").map_err(io_err)?;
            if replies
                .iter()
                .any(|s| s.to_ascii_uppercase().contains("ERROR"))
            {
                return Err(SendError::Transport(format!(
                    "BEYOND Talk rejected ResetLiveControl: {replies:?}"
                )));
            }
            return Ok(());
        }

        // Official Live Control defaults: Size=100, Position=0, Rotation=0, Zoom=100.
        for (attr, value) in [
            ("posx", 0.0),
            ("posy", 0.0),
            ("sizex", 100.0),
            ("sizey", 100.0),
            ("anglez", 0.0),
            ("zoom", 100.0),
        ] {
            self.send_zone_live(zone, attr, value)?;
        }
        Ok(())
    }

    fn set_live_attr_for_zone(&self, zone: u32, attr: &str, value: f32) -> Result<(), SendError> {
        let (name, v) = live_attr(attr, value)?;
        self.send_zone_live(zone, name, v)
    }

    fn set_master_attr(&self, key: &str, value: f32) -> Result<(), SendError> {
        if key == "speed" {
            return self.send_osc("/beyond/general/MasterSpeed", vec![OscArg::Float(value)]);
        }
        let (name, v) = live_attr(key, value)?;
        self.send_osc(
            format!("/beyond/master/livecontrol/{name}"),
            vec![OscArg::Float(v)],
        )
    }

    fn set_cue_live(&self, page: u32, slot: u32, key: &str, value: f32) -> Result<(), SendError> {
        let (name, v) = live_attr(key, value)?;
        self.send_osc(
            format!(
                "/beyond/cue/{}/{}/livecontrol/{name}",
                page.saturating_sub(1),
                slot.saturating_sub(1)
            ),
            vec![OscArg::Float(v)],
        )
    }

    fn set_zone_live(&self, logical_zone: u32, key: &str, value: f32) -> Result<(), SendError> {
        if key.eq_ignore_ascii_case("speed") {
            return Err(SendError::Transport(
                "BEYOND 5.6 public Zone Live Control has no playback-speed setter; use Master/Cue speed instead"
                    .into(),
            ));
        }
        self.set_live_attr_for_zone(self.zone_index(logical_zone), key, value)
    }

    fn set_zone_mesh(
        &mut self,
        logical_zone: u32,
        cols: u32,
        rows: u32,
        points: &[ZonePoint],
    ) -> Result<(), SendError> {
        let commands = zone_mesh_commands(self.zone_index(logical_zone) + 1, cols, rows, points)?;
        for command in commands {
            self.talk_command(&command)?;
        }
        Ok(())
    }

    fn set_zone_geometry(&self, logical_zone: u32, key: &str, value: f32) -> Result<(), SendError> {
        let zone = self.zone_index(logical_zone);
        self.send_osc("/beyond/zonesetup/zone", vec![OscArg::Float(zone as f32)])?;

        if key.eq_ignore_ascii_case("reset") {
            for (name, neutral) in zone_geometry_neutral_values() {
                self.send_osc(
                    format!("/beyond/zonesetup/{name}"),
                    vec![OscArg::Float(*neutral)],
                )?;
            }
            return Ok(());
        }

        let names: &[&str] = match key {
            "sizeX" | "xsize" => &["xsize"],
            "sizeY" | "ysize" => &["ysize"],
            "posX" | "xposition" => &["xposition"],
            "posY" | "yposition" => &["yposition"],
            "rotation" | "zrotation" => &["zrotation"],
            "linX" | "xlinearity" => &["xlinearity"],
            "linY" | "ylinearity" => &["ylinearity"],
            "symX" | "xsymmetry" => &["xsymmetry"],
            "symY" | "ysymmetry" => &["ysymmetry"],
            "symOffset" => &["xsymmetryoffset", "ysymmetryoffset"],
            "symOffsetX" | "xsymmetryoffset" => &["xsymmetryoffset"],
            "symOffsetY" | "ysymmetryoffset" => &["ysymmetryoffset"],
            "keystoneX" | "xkeystone" => &["xkeystone"],
            "keystoneY" | "ykeystone" => &["ykeystone"],
            "pincushion" => &["xpincussion", "ypincussion"],
            "pincushionX" | "xpincussion" => &["xpincussion"],
            "pincushionY" | "ypincussion" => &["ypincussion"],
            "pinOffset" => &["xpincussionoffset", "ypincussionoffset"],
            "pinOffsetX" | "xpincussionoffset" => &["xpincussionoffset"],
            "pinOffsetY" | "ypincussionoffset" => &["ypincussionoffset"],
            "bow" => &["xbow", "ybow"],
            "bowX" | "xbow" => &["xbow"],
            "bowY" | "ybow" => &["ybow"],
            "bowOffset" => &["xbowoffset", "ybowoffset"],
            "bowOffsetX" | "xbowoffset" => &["xbowoffset"],
            "bowOffsetY" | "ybowoffset" => &["ybowoffset"],
            "shear" => &["xshear", "yshear"],
            "shearX" | "xshear" => &["xshear"],
            "shearY" | "yshear" => &["yshear"],
            _ => {
                return Err(SendError::Transport(format!(
                    "unsupported BEYOND zone geometry key: {key}"
                )))
            }
        };

        let scaled = zone_geometry_value(key, value)?;
        for name in names {
            self.send_osc(
                format!("/beyond/zonesetup/{name}"),
                vec![OscArg::Float(scaled)],
            )?;
        }
        Ok(())
    }

    fn set_projector(&self, logical_id: u32, key: &str, value: f32) -> Result<(), SendError> {
        let id = self.projector_index(logical_id);
        let (name, v) = match key {
            "sizeX" | "sizex" => ("sizex", normalized_percent(value)),
            "sizeY" | "sizey" => ("sizey", normalized_percent(value)),
            "posX" | "posx" => ("posx", value.clamp(-1.0, 1.0) * 100.0),
            "posY" | "posy" => ("posy", value.clamp(-1.0, 1.0) * 100.0),
            "swapXY" | "swapxy" => ("swapxy", boolish(value)),
            "invX" | "invx" => ("invx", boolish(value)),
            "invY" | "invy" => ("invy", boolish(value)),
            "defaultSampleRate" => ("DefaultSampleRate", value),
            "colorShiftScalar" => ("ColorShift", value),
            "maxRed" => ("MaxRed", normalized_percent(value)),
            "maxGreen" => ("MaxGreen", normalized_percent(value)),
            "maxBlue" => ("MaxBlue", normalized_percent(value)),
            _ => {
                return Err(SendError::Transport(format!(
                    "unsupported public projector key: {key}"
                )))
            }
        };
        let address = if matches!(
            name,
            "DefaultSampleRate" | "ColorShift" | "MaxRed" | "MaxGreen" | "MaxBlue"
        ) {
            format!("/b/Projector/{id}/{name}")
        } else {
            format!("/beyond/projector/{id}/{name}")
        };
        self.send_osc(address, vec![OscArg::Float(v)])
    }
}

impl Backend for BeyondBackend {
    fn name(&self) -> &str {
        "BEYOND 5.6 OSC+Talk"
    }

    fn capability(&self, feature: Feature) -> Capability {
        use Capability::*;
        use Feature::*;
        match feature {
            ZoneGeometry => Supported,
            Selection | Position | Color | Cues | ZoneMesh | Projector | Safety | LiveMaster
            | LiveCue | LiveZone | QuickFx | Timeline | Workspace => WriteOnly,
            Timecode => ReadOnly,
            Presets | ShapeEditor | FxEditor | ColorCalibration | Bam => Unsupported,
        }
    }

    fn execute(&mut self, cmd: &Command) -> Result<Vec<Feedback>, SendError> {
        match cmd {
            Command::SelectLasers(ids) => {
                self.send_osc("/beyond/general/UnselectAllZones", vec![])?;
                for zone in self.selected_zone_indices(ids) {
                    self.send_osc(
                        format!("/beyond/zone/{zone}/select"),
                        vec![OscArg::Float(1.0)],
                    )?;
                }
                self.selection = ids.clone();
            }
            Command::SetPosition { ids, x, y } => {
                for zone in self.selected_zone_indices(ids) {
                    self.send_zone_live(zone, "posx", x.clamp(-1.0, 1.0) * 32767.0)?;
                    self.send_zone_live(zone, "posy", y.clamp(-1.0, 1.0) * 32767.0)?;
                }
            }
            Command::SetAttr { ids, attr, value } => {
                for zone in self.selected_zone_indices(ids) {
                    self.set_live_attr_for_zone(zone, attr, *value)?;
                }
            }
            Command::PlayCue { page, slot, action } => match action {
                CueAction::Toggle => self.talk_command(&format!("ToggleCue {page},{slot}"))?,
                // BEYOND 5.5 OSC /general/CueDown translated these numbers
                // as zero-based: {page=46,slot=1} actually started 47/2.
                // PangoScript Talk is explicitly one-based and matches the
                // native MoboLaser page/slot and the iPad grid.
                CueAction::FlashOn => self.talk_command(
                    &format!("CueDown {page},{slot}"))?,
                CueAction::FlashOff => self.talk_command(
                    &format!("CueUp {page},{slot}"))?,
                CueAction::Restart => self.talk_command(
                    &format!("RestartCue {page},{slot}"))?,
            },
            Command::StopCue { page, slot } => {
                self.talk_command(&format!("StopCueNow {page},{slot}"))?;
            }
            Command::StopAll => self.send_osc("/beyond/general/StopAllNow", vec![])?,
            Command::SetCueMode(mode) => self.send_osc(
                match mode {
                    CueMode::One => "/beyond/general/OneCue",
                    CueMode::Multi => "/beyond/general/MultiCue",
                },
                vec![],
            )?,
            Command::SetPage(page) => {
                self.send_osc("/beyond/general/SetPage", vec![OscArg::Int(*page as i32)])?
            }
            Command::NavigatePage(direction) => self.talk_command(match direction {
                PageDirection::Next => "SelectNextPageGrid1",
                PageDirection::Prev => "SelectPrevPageGrid1",
            })?,
            // BEYOND's second Workspace Grid is independent of Grid1.
            // Official PangoScript SetGrid2Page accepts a one-based page.
            Command::SetSecondaryPage(page) => {
                if *page == 0 {
                    return Err(SendError::Transport("Secondary page starts at one".into()));
                }
                self.talk_command(&format!("SetGrid2Page {page}"))?;
            }
            Command::SetGridClickMode(mode) => self.talk_command(match mode {
                GridClickMode::Toggle => "ClickToggle 1",
                GridClickMode::Restart => "ClickRestart 1",
                GridClickMode::Flash => "ClickFlash 1",
            })?,
            Command::ResyncBeat(value) => {
                if *value { self.send_osc("/beyond/general/BeatResync", vec![])?; }
            }
            Command::SetBpm(bpm) => {
                self.send_osc("/beyond/general/SetBpm", vec![OscArg::Float(*bpm)])?
            }
            Command::SetCueLiveControl {
                page,
                slot,
                key,
                value,
            } => self.set_cue_live(*page, *slot, key, *value)?,
            Command::SetZoneGeometry { zone, key, value } => {
                self.set_zone_geometry(*zone, key, *value)?;
            }
            Command::SetZoneLive { zone, key, value } => {
                self.set_zone_live(*zone, key, *value)?;
            }
            Command::SetZoneMesh {
                zone,
                cols,
                rows,
                points,
            } => {
                self.set_zone_mesh(*zone, *cols, *rows, points)?;
            }
            Command::SetZoneMeshPoint {
                zone,
                col,
                row,
                x,
                y,
            } => {
                let zone = self.zone_index(*zone) + 1;
                let x = x.clamp(-1.0, 1.0) * 32767.0;
                let y = y.clamp(-1.0, 1.0) * 32767.0;
                self.talk_command(&format!(
                    "SetZoneMeshPointPos {zone},{},{},{x},{y}",
                    col + 1,
                    row + 1
                ))?;
            }
            Command::SetZoneMute { zone, muted } => self.send_osc(
                format!("/beyond/zone/{}/mute", self.zone_index(*zone)),
                vec![OscArg::Float(if *muted { 1.0 } else { 0.0 })],
            )?,
            Command::SetLaserZones { laser, zone_ids } => {
                self.set_laser_zones(*laser, zone_ids);
            }
            Command::ResetZoneLive { ids } => {
                let logical_zones = ids
                    .iter()
                    .flat_map(|laser| {
                        self.config
                            .laser_zones
                            .get(laser)
                            .cloned()
                            .unwrap_or_else(|| vec![*laser])
                    })
                    .filter(|zone| *zone > 0)
                    .collect::<BTreeSet<_>>();
                for zone in logical_zones {
                    self.reset_zone_live_zone(zone)?;
                }
            }
            Command::SetLiveControl { key, value } => self.set_master_attr(key, *value)?,
            Command::SetProjector { id, key, value } => self.set_projector(*id, key, *value)?,
            Command::QuickFx { layer, slot, on } => {
                self.talk_command("ControlSelZones")?;
                if *on {
                    self.talk_command(&format!("SetFX {layer},{slot}"))?;
                } else {
                    self.talk_command(&format!("StopFxCell {layer},{slot}"))?;
                }
            }
            Command::Timeline(action) => match action {
                TimelineAction::Play => self.talk_command("TimelinePlay")?,
                TimelineAction::Stop => self.talk_command("TimelineStop")?,
                TimelineAction::SetPosition(seconds) => {
                    self.talk_command(&format!("TimelineSetPos {seconds}"))?
                }
                TimelineAction::EnableTimecode(on) => {
                    self.talk_command(&format!("TimelineEnableTC {}", if *on { 1 } else { 0 }))?
                }
                TimelineAction::QuickSave => self.talk_command("TimelineQuickSave")?,
            },
            Command::SetBlackout(on) => {
                if *on {
                    self.send_osc("/beyond/general/BlackOut", vec![])?;
                }
                // Pangolin defines BlackOut as a one-shot system-wide stop/reset,
                // not a latched boolean mode. Therefore false means "release the
                // Studio button state" and intentionally sends no inverse command.
            }
            Command::SetOutputEnabled(on) => self.send_osc(
                if *on {
                    "/beyond/general/EnableLaserOutput"
                } else {
                    "/beyond/general/DisableLaserOutput"
                },
                vec![],
            )?,
            Command::SetPause(on) => self.send_osc(
                "/beyond/general/MasterPause",
                vec![OscArg::Int(if *on { 1 } else { 0 })],
            )?,
            Command::OpenWorkspace { path } => self.send_osc(
                "/beyond/general/LoadWorkspace",
                vec![OscArg::Str(path.clone())],
            )?,
            Command::SaveWorkspace { .. } => {
                return Err(SendError::Unsupported(Feature::Workspace))
            }
        }
        Ok(Vec::new())
    }
}

fn zone_mesh_commands(
    beyond_zone_one_based: u32,
    cols: u32,
    rows: u32,
    points: &[ZonePoint],
) -> Result<Vec<String>, SendError> {
    if cols < 2 || rows < 2 {
        return Err(SendError::Transport(
            "Zone Mesh must be at least 2x2".into(),
        ));
    }
    let expected = cols
        .checked_mul(rows)
        .ok_or_else(|| SendError::Transport("Zone Mesh dimensions overflow".into()))?
        as usize;
    if points.len() != expected {
        return Err(SendError::Transport(format!(
            "Zone Mesh point count mismatch: {cols}x{rows} requires {expected}, got {}",
            points.len()
        )));
    }

    let mut commands = Vec::with_capacity(points.len());
    for row in 0..rows {
        for col in 0..cols {
            let point = points[(row * cols + col) as usize];
            let x = point.x.clamp(-1.0, 1.0) * 32767.0;
            let y = point.y.clamp(-1.0, 1.0) * 32767.0;
            commands.push(format!(
                "SetZoneMeshPointPos {beyond_zone_one_based},{},{},{x},{y}",
                col + 1,
                row + 1
            ));
        }
    }
    Ok(commands)
}

fn io_err(e: io::Error) -> SendError {
    SendError::Transport(e.to_string())
}

fn valid_object_property(property: &str) -> bool {
    let property = property.trim();
    !property.is_empty()
        && property
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'))
        && !property.starts_with('.')
        && !property.ends_with('.')
        && !property.contains("..")
}

fn valid_osc_address(address: &str) -> bool {
    address.starts_with('/')
        && address.len() > 1
        && address
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
}

fn object_to_b_address(property: &str) -> Result<String, SendError> {
    let property = property.trim();
    if !valid_object_property(property) {
        return Err(SendError::Transport(
            "invalid BEYOND object property for /b/ gateway".into(),
        ));
    }
    // Match the exact OSC address copied from BEYOND's Object Tree.
    // e.g. Projector.0.ColorShift -> /b/Projector/0/ColorShift.
    // OSC addresses are case-sensitive; lowercasing broke projector properties.
    Ok(format!("/b/{}", property.replace('.', "/")))
}

fn pango_string(value: &str) -> String {
    let escaped = value.replace('\\', r"\\").replace('"', r#"\""#);
    format!("\"{escaped}\"")
}

fn numeric_arg(arg: &OscArg) -> Option<f32> {
    match arg {
        OscArg::Float(v) => Some(*v),
        OscArg::Int(v) => Some(*v as f32),
        OscArg::True => Some(1.0),
        OscArg::False => Some(0.0),
        OscArg::Str(_) => None,
    }
}

fn boolish(v: f32) -> f32 {
    if v > 0.5 {
        1.0
    } else {
        0.0
    }
}

fn normalized_percent(v: f32) -> f32 {
    if (-1.0..=1.0).contains(&v) {
        v * 100.0
    } else {
        v.clamp(-100.0, 100.0)
    }
}

fn zone_geometry_neutral_values() -> &'static [(&'static str, f32)] {
    &[
        ("xsize", 100.0),
        ("ysize", 100.0),
        ("xposition", 0.0),
        ("yposition", 0.0),
        ("zrotation", 0.0),
        ("xlinearity", 0.0),
        ("ylinearity", 0.0),
        ("xsymmetry", 0.0),
        ("ysymmetry", 0.0),
        ("xsymmetryoffset", 0.0),
        ("ysymmetryoffset", 0.0),
        ("xkeystone", 0.0),
        ("ykeystone", 0.0),
        ("xpincussion", 0.0),
        ("ypincussion", 0.0),
        ("xpincussionoffset", 0.0),
        ("ypincussionoffset", 0.0),
        ("xbow", 0.0),
        ("ybow", 0.0),
        ("xbowoffset", 0.0),
        ("ybowoffset", 0.0),
        ("xshear", 0.0),
        ("yshear", 0.0),
    ]
}

fn zone_geometry_value(key: &str, value: f32) -> Result<f32, SendError> {
    let scaled = match key {
        // Studio stores UGC percentages as normalized values. Pangolin's own UGC
        // UI displays neutral Size as 100.000 and distortion/position axes in
        // percent-style units.
        "sizeX" | "xsize" | "sizeY" | "ysize" => value.clamp(0.0, 2.0) * 100.0,
        "posX" | "xposition" | "posY" | "yposition" | "linX" | "xlinearity" | "linY"
        | "ylinearity" | "symX" | "xsymmetry" | "symY" | "ysymmetry" | "symOffset"
        | "symOffsetX" | "xsymmetryoffset" | "symOffsetY" | "ysymmetryoffset" | "keystoneX"
        | "xkeystone" | "keystoneY" | "ykeystone" | "pincushion" | "pincushionX"
        | "xpincussion" | "pincushionY" | "ypincussion" | "pinOffset" | "pinOffsetX"
        | "xpincussionoffset" | "pinOffsetY" | "ypincussionoffset" | "bow" | "bowX" | "xbow"
        | "bowY" | "ybow" | "bowOffset" | "bowOffsetX" | "xbowoffset" | "bowOffsetY"
        | "ybowoffset" | "shear" | "shearX" | "xshear" | "shearY" | "yshear" => {
            value.clamp(-1.0, 1.0) * 100.0
        }
        "rotation" | "zrotation" => value.clamp(-180.0, 180.0),
        _ => {
            return Err(SendError::Transport(format!(
                "unsupported Studio zone geometry key: {key}"
            )))
        }
    };
    Ok(scaled)
}

fn live_attr(attr: &str, value: f32) -> Result<(&'static str, f32), SendError> {
    let mapped = match attr {
        "x" | "posX" | "posx" => ("posx", value.clamp(-1.0, 1.0) * 32767.0),
        "y" | "posY" | "posy" => ("posy", value.clamp(-1.0, 1.0) * 32767.0),
        "size" => ("size", normalized_percent(value)),
        "sizeX" | "sizex" => ("sizex", normalized_percent(value)),
        "sizeY" | "sizey" => ("sizey", normalized_percent(value)),
        "rotation" | "angleZ" | "anglez" => ("anglez", value.clamp(-2880.0, 2880.0)),
        "zoom" => ("zoom", value.clamp(0.0, 1.0) * 100.0),
        "r" | "red" => ("red", value.clamp(0.0, 1.0) * 255.0),
        "g" | "green" => ("green", value.clamp(0.0, 1.0) * 255.0),
        "b" | "blue" => ("blue", value.clamp(0.0, 1.0) * 255.0),
        "a" | "alpha" => ("alpha", value.clamp(0.0, 1.0) * 255.0),
        "brightness" => ("brightness", value.clamp(0.0, 1.0) * 100.0),
        "hue" | "colorSlider" | "colorslider" => ("colorslider", value.clamp(0.0, 1.0) * 255.0),
        "animation" | "animationSpeed" | "anispeed" => ("anispeed", value.clamp(0.0, 1.0) * 400.0),
        "visiblePoints" | "visiblepoints" => ("visiblepoints", value.clamp(0.0, 1.0) * 100.0),
        "scanRate" | "scanrate" => ("scanrate", value.clamp(10.0, 200.0)),
        "fx1" => ("fx1", value),
        "fx2" => ("fx2", value),
        "fx3" => ("fx3", value),
        "fx4" => ("fx4", value),
        "fx1action" => ("fx1action", value.clamp(0.0, 100.0)),
        "fx2action" => ("fx2action", value.clamp(0.0, 100.0)),
        "fx3action" => ("fx3action", value.clamp(0.0, 100.0)),
        "fx4action" => ("fx4action", value.clamp(0.0, 100.0)),
        _ => {
            return Err(SendError::Transport(format!(
                "unsupported BEYOND Live Control attribute: {attr}"
            )))
        }
    };
    Ok(mapped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osc::decode_message;
    use std::net::UdpSocket;
    use std::time::Duration;

    #[test]
    fn native_projector_calibration_commands_encode_verified_object_tree_paths() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let mut cfg = BeyondConfig::default();
        cfg.host = "127.0.0.1".into();
        cfg.osc_port = rx.local_addr().unwrap().port();
        cfg.local_osc_port = 0;
        let mut backend = BeyondBackend::connect(cfg).unwrap();
        for key in ["defaultSampleRate", "maxRed", "maxGreen", "maxBlue"] {
            backend
                .send(&Command::SetProjector {
                    id: 2,
                    key: key.into(),
                    value: if key == "defaultSampleRate" {
                        30_000.0
                    } else {
                        0.5
                    },
                })
                .unwrap();
        }
        let expected = [
            ("/b/Projector/1/DefaultSampleRate", 30_000.0),
            ("/b/Projector/1/MaxRed", 50.0),
            ("/b/Projector/1/MaxGreen", 50.0),
            ("/b/Projector/1/MaxBlue", 50.0),
        ];
        for (path, value) in expected {
            let mut buf = [0u8; 256];
            let (len, _) = rx.recv_from(&mut buf).unwrap();
            let msg = decode_message(&buf[..len]).unwrap();
            assert_eq!(msg.address, path);
            assert_eq!(msg.args, vec![OscArg::Float(value)]);
        }
    }

    #[test]
    fn native_object_path_keeps_case_from_projector_tree() {
        assert_eq!(
            object_to_b_address("Projector.0.DefaultSampleRate").unwrap(),
            "/b/Projector/0/DefaultSampleRate"
        );
        assert_eq!(
            object_to_b_address("Projector.1.MaxRed").unwrap(),
            "/b/Projector/1/MaxRed"
        );
    }

    #[test]
    fn normalized_values_map_to_beyond_units() {
        assert_eq!(live_attr("brightness", 0.8).unwrap(), ("brightness", 80.0));
        assert_eq!(live_attr("red", 1.0).unwrap(), ("red", 255.0));
        let (_, size_x) = live_attr("sizeX", 0.6).unwrap();
        assert!((size_x - 60.0).abs() < 0.001);
    }

    #[test]
    fn laser_position_fans_out_to_all_routed_zones() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let mut cfg = BeyondConfig::default();
        cfg.host = "127.0.0.1".into();
        cfg.osc_port = rx.local_addr().unwrap().port();
        cfg.local_osc_port = 0;

        let mut backend = BeyondBackend::connect(cfg).unwrap();
        backend
            .send(&Command::SetLaserZones {
                laser: 1,
                zone_ids: vec![1, 3],
            })
            .unwrap();
        backend
            .send(&Command::SetPosition {
                ids: vec![1],
                x: 0.25,
                y: -0.5,
            })
            .unwrap();

        let mut messages = Vec::new();
        for _ in 0..4 {
            let mut buf = [0u8; 256];
            let (n, _) = rx.recv_from(&mut buf).unwrap();
            messages.push(decode_message(&buf[..n]).unwrap());
        }
        messages.sort_by(|a, b| a.address.cmp(&b.address));

        let addresses = messages
            .iter()
            .map(|m| m.address.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            addresses,
            vec![
                "/beyond/zone/0/livecontrol/posx",
                "/beyond/zone/0/livecontrol/posy",
                "/beyond/zone/2/livecontrol/posx",
                "/beyond/zone/2/livecontrol/posy",
            ]
        );

        for msg in messages {
            let value = match msg.args.as_slice() {
                [OscArg::Float(v)] => *v,
                other => panic!("unexpected OSC args: {other:?}"),
            };
            if msg.address.ends_with("posx") {
                assert!((value - 8191.75).abs() < 0.01);
            } else {
                assert!((value + 16383.5).abs() < 0.01);
            }
        }
    }

    #[test]
    fn shared_zone_selection_is_deduplicated() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let mut cfg = BeyondConfig::default();
        cfg.host = "127.0.0.1".into();
        cfg.osc_port = rx.local_addr().unwrap().port();
        cfg.local_osc_port = 0;
        cfg.laser_zones.insert(1, vec![1, 2]);
        cfg.laser_zones.insert(2, vec![2, 3]);

        let mut backend = BeyondBackend::connect(cfg).unwrap();
        backend.send(&Command::SelectLasers(vec![1, 2])).unwrap();

        let mut messages = Vec::new();
        for _ in 0..4 {
            let mut buf = [0u8; 256];
            let (n, _) = rx.recv_from(&mut buf).unwrap();
            messages.push(decode_message(&buf[..n]).unwrap());
        }

        assert_eq!(messages[0].address, "/beyond/general/UnselectAllZones");
        let mut selected = messages[1..]
            .iter()
            .map(|m| m.address.as_str())
            .collect::<Vec<_>>();
        selected.sort_unstable();
        assert_eq!(
            selected,
            vec![
                "/beyond/zone/0/select",
                "/beyond/zone/1/select",
                "/beyond/zone/2/select",
            ]
        );
    }

    #[test]
    fn routing_change_redirects_following_live_control() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let mut cfg = BeyondConfig::default();
        cfg.host = "127.0.0.1".into();
        cfg.osc_port = rx.local_addr().unwrap().port();
        cfg.local_osc_port = 0;

        let mut backend = BeyondBackend::connect(cfg).unwrap();
        backend
            .send(&Command::SetLaserZones {
                laser: 7,
                zone_ids: vec![4],
            })
            .unwrap();
        backend
            .send(&Command::SetAttr {
                ids: vec![7],
                attr: "brightness".into(),
                value: 0.4,
            })
            .unwrap();

        let mut buf = [0u8; 256];
        let (n, _) = rx.recv_from(&mut buf).unwrap();
        let first = decode_message(&buf[..n]).unwrap();
        assert_eq!(first.address, "/beyond/zone/3/livecontrol/brightness");

        backend
            .send(&Command::SetLaserZones {
                laser: 7,
                zone_ids: vec![2],
            })
            .unwrap();
        backend
            .send(&Command::SetAttr {
                ids: vec![7],
                attr: "brightness".into(),
                value: 0.7,
            })
            .unwrap();

        let (n, _) = rx.recv_from(&mut buf).unwrap();
        let second = decode_message(&buf[..n]).unwrap();
        assert_eq!(second.address, "/beyond/zone/1/livecontrol/brightness");
    }

    #[test]
    fn zone_mesh_bulk_formats_existing_grid_points_in_row_major_order() {
        let points = vec![
            ZonePoint { x: -1.0, y: -1.0 },
            ZonePoint { x: 1.0, y: -1.0 },
            ZonePoint { x: -1.0, y: 1.0 },
            ZonePoint { x: 1.0, y: 1.0 },
        ];
        let commands = zone_mesh_commands(3, 2, 2, &points).unwrap();
        assert_eq!(commands.len(), 4);
        assert_eq!(commands[0], "SetZoneMeshPointPos 3,1,1,-32767,-32767");
        assert_eq!(commands[3], "SetZoneMeshPointPos 3,2,2,32767,32767");
    }

    #[test]
    fn zone_mesh_bulk_rejects_dimension_mismatch() {
        let err = zone_mesh_commands(1, 3, 3, &[ZonePoint { x: 0.0, y: 0.0 }; 4]).unwrap_err();
        assert!(matches!(err, SendError::Transport(_)));
    }

    #[test]
    fn studio_zone_geometry_units_convert_to_beyond_ugc_units() {
        assert_eq!(zone_geometry_value("sizeX", 1.0).unwrap(), 100.0);
        assert_eq!(zone_geometry_value("sizeY", 0.5).unwrap(), 50.0);
        assert_eq!(zone_geometry_value("posX", -0.25).unwrap(), -25.0);
        assert_eq!(zone_geometry_value("keystoneY", 0.4).unwrap(), 40.0);
        assert_eq!(zone_geometry_value("rotation", 90.0).unwrap(), 90.0);
    }

    #[test]
    fn zone_geometry_reset_matches_cloud_default_geometry_only() {
        let values = zone_geometry_neutral_values();
        assert_eq!(values.len(), 23);
        assert!(values.contains(&("xsize", 100.0)));
        assert!(values.contains(&("ysize", 100.0)));
        assert!(values.contains(&("xposition", 0.0)));
        assert!(values.contains(&("yshear", 0.0)));
        assert!(!values.iter().any(|(name, _)| name.contains("mesh")));
        assert!(!values.iter().any(|(name, _)| name.contains("bam")));
    }

    #[test]
    fn direct_zone_live_uses_zone_address_and_rejects_fake_speed_mapping() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let mut cfg = BeyondConfig::default();
        cfg.host = "127.0.0.1".into();
        cfg.osc_port = rx.local_addr().unwrap().port();
        cfg.local_osc_port = 0;

        let mut backend = BeyondBackend::connect(cfg).unwrap();
        backend
            .send(&Command::SetZoneLive {
                zone: 2,
                key: "brightness".into(),
                value: 0.8,
            })
            .unwrap();

        let mut buf = [0u8; 256];
        let (n, _) = rx.recv_from(&mut buf).unwrap();
        let msg = decode_message(&buf[..n]).unwrap();
        assert_eq!(msg.address, "/beyond/zone/1/livecontrol/brightness");
        assert_eq!(msg.args, vec![OscArg::Float(80.0)]);

        let error = backend
            .send(&Command::SetZoneLive {
                zone: 2,
                key: "speed".into(),
                value: 1.2,
            })
            .unwrap_err();
        assert!(matches!(error, SendError::Transport(_)));
    }

    #[test]
    fn blackout_false_is_a_noop_because_beyond_blackout_is_one_shot() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let mut cfg = BeyondConfig::default();
        cfg.host = "127.0.0.1".into();
        cfg.osc_port = rx.local_addr().unwrap().port();
        cfg.local_osc_port = 0;

        let mut backend = BeyondBackend::connect(cfg).unwrap();
        backend.send(&Command::SetBlackout(false)).unwrap();

        let mut buf = [0u8; 64];
        assert!(rx.recv_from(&mut buf).is_err());

        backend.send(&Command::SetBlackout(true)).unwrap();
        let (n, _) = rx.recv_from(&mut buf).unwrap();
        let msg = decode_message(&buf[..n]).unwrap();
        assert_eq!(msg.address, "/beyond/general/BlackOut");
    }

    #[test]
    fn backend_sends_master_pause() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let mut cfg = BeyondConfig::default();
        cfg.host = "127.0.0.1".into();
        cfg.osc_port = rx.local_addr().unwrap().port();
        cfg.local_osc_port = 0;

        let mut backend = BeyondBackend::connect(cfg).unwrap();
        backend.send(&Command::SetPause(true)).unwrap();

        let mut buf = [0u8; 256];
        let (n, _) = rx.recv_from(&mut buf).unwrap();
        let msg = decode_message(&buf[..n]).unwrap();
        assert_eq!(msg.address, "/beyond/general/MasterPause");
        assert_eq!(msg.args, vec![OscArg::Int(1)]);
    }
}
