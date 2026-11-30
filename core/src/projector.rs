use crate::Command;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Native BEYOND 5.5 Object Tree, System -> Object Tree -> Projector -> ARRAY -> index.
/// Verified read-only on real BEYOND 5.5 build 2030, two disconnected projectors.
/// Units are BEYOND-native: sample rates in points/second, RGB levels 0..100,
/// geometry positions/sizes in BEYOND units, ColorShift is ONE scalar.
pub const READABLE_PROJECTOR_SCALARS: &[&str] = &[
    "ColorShift",
    "Connected",
    "DefaultSampleRate",
    "IdleCenterOffsetX",
    "IdleCenterOffsetY",
    "InvertX",
    "InvertY",
    "MaxBlue",
    "MaxGreen",
    "MaxRed",
    "MaxSampleRate",
    "MinBlue",
    "MinGreen",
    "MinRed",
    "MinimumPoints",
    "PositionX",
    "PositionY",
    "PostRotation",
    "PreRotation",
    "Serial",
    "SizeX",
    "SizeY",
    "SwapXY",
];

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
    /// BEYOND's native ColorShift is a single scalar (not per-channel RGB).
    /// Use this to control the actual Projector Object Tree value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_shift_scalar: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProjectorPatchError {
    StateOnly(&'static str),
    Unsupported(&'static str),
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
    if patch.color_shift.is_some() {
        return Err(ProjectorPatchError::Unsupported("colorShift"));
    }

    let mut out = Vec::new();
    if let Some(shift) = patch.color_shift_scalar {
        out.push(Command::SetProjector {
            id,
            key: "colorShiftScalar".into(),
            value: shift,
        });
    }

    // DefaultSampleRate is the native projector PPS value. Its configured
    // MaxSampleRate is a separate scanner limiter and must not be overwritten.
    if let Some(pps) = patch.scan_rate {
        out.push(Command::SetProjector {
            id,
            key: "defaultSampleRate".into(),
            value: pps as f32,
        });
    }

    // The Studio's normalized RGB maximum sliders match the Object Tree's
    // MaxRed/MaxGreen/MaxBlue (0..100 BEYOND units). FB3 and FB4 both expose
    // these through BEYOND; FB4's separate OSC master colors are not needed.
    if let Some(levels) = patch.color_levels {
        for (key, value) in [
            ("maxRed", levels.r),
            ("maxGreen", levels.g),
            ("maxBlue", levels.b),
        ] {
            out.push(Command::SetProjector {
                id,
                key: key.into(),
                value,
            });
        }
    }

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
    fn scan_rate_maps_to_default_sample_rate_not_zone_multiplier() {
        let patch = ProjectorPatch {
            scan_rate: Some(30_000),
            ..Default::default()
        };
        let commands = projector_patch_commands(1, &patch).unwrap();
        assert_eq!(commands.len(), 1);
        assert!(matches!(
            &commands[0],
            Command::SetProjector { id: 1, key, value }
                if key == "defaultSampleRate" && *value == 30_000.0
        ));
    }

    #[test]
    fn scalar_color_shift_is_supported_as_distinct_native_field() {
        let patch: ProjectorPatch = serde_json::from_str(r#"{"colorShiftScalar":4.0}"#).unwrap();
        let commands = projector_patch_commands(2, &patch).unwrap();
        assert_eq!(commands.len(), 1);
        assert!(matches!(
            &commands[0],
            Command::SetProjector { id: 2, key, value }
                if key == "colorShiftScalar" && *value == 4.0
        ));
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
    fn rgb_levels_map_to_be_yond_native_maximums() {
        let patch = ProjectorPatch {
            color_levels: Some(RgbLevels {
                r: 1.0,
                g: 0.5,
                b: 0.25,
            }),
            ..Default::default()
        };
        let commands = projector_patch_commands(2, &patch).unwrap();
        assert_eq!(commands.len(), 3);
        for (cmd, (name, value)) in
            commands
                .iter()
                .zip([("maxRed", 1.0), ("maxGreen", 0.5), ("maxBlue", 0.25)])
        {
            assert!(matches!(
                cmd,
                Command::SetProjector { id: 2, key, value: v }
                    if key == name && (*v - value).abs() < 1e-6
            ));
        }
    }
}
