use crate::Command;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RgbLevels {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectorPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_y: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos_x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos_y: Option<f32>,
    #[serde(rename = "swapXY", default, skip_serializing_if = "Option::is_none")]
    pub swap_xy: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inv_x: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inv_y: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_rate: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_levels: Option<RgbLevels>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_shift: Option<RgbLevels>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProjectorPatchError {
    StateOnly(&'static str),
    Unsupported(&'static str),
    MissingFb4Endpoint,
}

impl fmt::Display for ProjectorPatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StateOnly(field) => write!(
                f,
                "projector field {field} is Studio state/identity, not a verified BEYOND 5.6 hardware setter"
            ),
            Self::Unsupported(field) => write!(
                f,
                "projector field {field} has no verified BEYOND 5.6/FB4 setter matching Studio semantics"
            ),
            Self::MissingFb4Endpoint => write!(
                f,
                "projector colorLevels requires a real FB4 host/IP plus serial; Projector model currently has no host"
            ),
        }
    }
}

impl std::error::Error for ProjectorPatchError {}

pub fn projector_patch_commands(
    id: u32,
    patch: &ProjectorPatch,
) -> Result<Vec<Command>, ProjectorPatchError> {
    if patch.name.is_some() {
        return Err(ProjectorPatchError::StateOnly("name"));
    }
    if patch.serial.is_some() {
        return Err(ProjectorPatchError::StateOnly("serial"));
    }
    if patch.online.is_some() {
        return Err(ProjectorPatchError::StateOnly("online"));
    }
    if patch.enabled.is_some() {
        return Err(ProjectorPatchError::Unsupported("enabled"));
    }
    if patch.scan_rate.is_some() {
        return Err(ProjectorPatchError::Unsupported("scanRate"));
    }
    if patch.color_shift.is_some() {
        return Err(ProjectorPatchError::Unsupported("colorShift"));
    }
    if patch.color_levels.is_some() {
        return Err(ProjectorPatchError::MissingFb4Endpoint);
    }

    let mut out = Vec::new();
    for (key, value) in [
        ("sizeX", patch.size_x),
        ("sizeY", patch.size_y),
        ("posX", patch.pos_x),
        ("posY", patch.pos_y),
    ] {
        if let Some(value) = value {
            out.push(Command::SetProjector {
                id,
                key: key.into(),
                value,
            });
        }
    }

    for (key, value) in [
        ("swapXY", patch.swap_xy),
        ("invX", patch.inv_x),
        ("invY", patch.inv_y),
    ] {
        if let Some(value) = value {
            out.push(Command::SetProjector {
                id,
                key: key.into(),
                value: if value { 1.0 } else { 0.0 },
            });
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_matches_cloud_partial_projector_patch() {
        let patch: ProjectorPatch =
            serde_json::from_str(r#"{"sizeX":0.8,"posY":-0.25,"swapXY":true}"#).unwrap();
        let commands = projector_patch_commands(3, &patch).unwrap();
        assert_eq!(commands.len(), 3);
        assert!(matches!(
            &commands[0],
            Command::SetProjector { id: 3, key, value }
                if key == "sizeX" && (*value - 0.8).abs() < 1e-6
        ));
    }

    #[test]
    fn scan_rate_is_not_silently_mapped_to_zone_scanrate() {
        let patch = ProjectorPatch {
            scan_rate: Some(30_000),
            ..Default::default()
        };
        assert_eq!(
            projector_patch_commands(1, &patch).unwrap_err(),
            ProjectorPatchError::Unsupported("scanRate")
        );
    }

    #[test]
    fn per_channel_color_shift_is_rejected() {
        let patch = ProjectorPatch {
            color_shift: Some(RgbLevels {
                r: 0.1,
                g: 0.2,
                b: 0.3,
            }),
            ..Default::default()
        };
        assert_eq!(
            projector_patch_commands(1, &patch).unwrap_err(),
            ProjectorPatchError::Unsupported("colorShift")
        );
    }

    #[test]
    fn color_levels_require_explicit_fb4_endpoint() {
        let patch = ProjectorPatch {
            color_levels: Some(RgbLevels {
                r: 1.0,
                g: 0.5,
                b: 0.25,
            }),
            ..Default::default()
        };
        assert_eq!(
            projector_patch_commands(1, &patch).unwrap_err(),
            ProjectorPatchError::MissingFb4Endpoint
        );
    }
}
