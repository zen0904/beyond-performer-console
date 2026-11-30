use crate::sdk::SdkImagePoint;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyMask {
    pub id: u32,
    pub name: String,
    pub enabled: bool,
    pub rect: [f32; 4],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyGeometry {
    pub safe_area: [f32; 4],
    #[serde(default)]
    pub masks: Vec<SafetyMask>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SafetyError {
    InvalidSafeArea([f32; 4]),
    InvalidMask { id: u32, rect: [f32; 4] },
}

impl fmt::Display for SafetyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SafetyError::InvalidSafeArea(rect) => {
                write!(
                    f,
                    "invalid safe area [{}, {}, {}, {}]",
                    rect[0], rect[1], rect[2], rect[3]
                )
            }
            SafetyError::InvalidMask { id, rect } => write!(
                f,
                "invalid safety mask {id}: [{}, {}, {}, {}]",
                rect[0], rect[1], rect[2], rect[3]
            ),
        }
    }
}

impl std::error::Error for SafetyError {}

impl SafetyGeometry {
    pub fn validate(&self) -> Result<(), SafetyError> {
        if !valid_rect(self.safe_area) {
            return Err(SafetyError::InvalidSafeArea(self.safe_area));
        }
        for mask in &self.masks {
            if !valid_rect(mask.rect) {
                return Err(SafetyError::InvalidMask {
                    id: mask.id,
                    rect: mask.rect,
                });
            }
        }
        Ok(())
    }
}

/// Final software safety gate before a frame enters BEYOND.
///
/// Points outside safe_area or inside an enabled mask are blanked by setting RGB to zero.
/// Coordinates and already-blank points remain untouched, so this layer can only reduce output.
pub fn apply_safety_geometry(
    points: &mut [SdkImagePoint],
    safety: &SafetyGeometry,
) -> Result<usize, SafetyError> {
    safety.validate()?;

    let mut newly_blanked = 0usize;
    for point in points {
        let color = point.color;
        if color == 0 {
            continue;
        }

        let x = point.x / 32767.0;
        let y = point.y / 32767.0;
        let outside_safe = !inside(x, y, safety.safe_area);
        let masked = safety
            .masks
            .iter()
            .any(|mask| mask.enabled && inside(x, y, mask.rect));

        if outside_safe || masked {
            point.color = 0;
            newly_blanked += 1;
        }
    }

    Ok(newly_blanked)
}

fn valid_rect(rect: [f32; 4]) -> bool {
    rect.iter().all(|v| v.is_finite())
        && rect[0] <= rect[2]
        && rect[1] <= rect[3]
        && rect.iter().all(|v| (-1.0..=1.0).contains(v))
}

fn inside(x: f32, y: f32, rect: [f32; 4]) -> bool {
    x >= rect[0] && x <= rect[2] && y >= rect[1] && y <= rect[3]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f32, y: f32, rgb: (u8, u8, u8)) -> SdkImagePoint {
        SdkImagePoint::normalized(x, y, 0.0, rgb.0, rgb.1, rgb.2)
    }

    #[test]
    fn serde_accepts_existing_cloud_safety_object_and_ignores_other_fields() {
        let safety: SafetyGeometry = serde_json::from_str(
            r#"{
                "outputEnabled":false,
                "blackout":false,
                "bam":true,
                "audienceScanning":false,
                "safeArea":[-0.95,-0.6,0.95,0.95],
                "masks":[{"id":1,"name":"Truss","enabled":true,"rect":[-1,0.75,1,1]}]
            }"#,
        )
        .unwrap();

        assert_eq!(safety.safe_area, [-0.95, -0.6, 0.95, 0.95]);
        assert_eq!(safety.masks.len(), 1);
    }

    #[test]
    fn outside_safe_area_and_inside_mask_are_blanked() {
        let safety = SafetyGeometry {
            safe_area: [-0.8, -0.8, 0.8, 0.8],
            masks: vec![SafetyMask {
                id: 1,
                name: "Center block".into(),
                enabled: true,
                rect: [-0.2, -0.2, 0.2, 0.2],
            }],
        };
        let mut points = vec![
            point(0.9, 0.0, (255, 255, 255)),
            point(0.0, 0.0, (255, 255, 255)),
            point(0.5, 0.5, (255, 255, 255)),
        ];

        assert_eq!(apply_safety_geometry(&mut points, &safety).unwrap(), 2);
        let colors = points.iter().map(|p| p.color).collect::<Vec<_>>();
        assert_eq!(colors[0], 0);
        assert_eq!(colors[1], 0);
        assert_ne!(colors[2], 0);
    }

    #[test]
    fn disabled_mask_does_nothing_and_blank_stays_blank() {
        let safety = SafetyGeometry {
            safe_area: [-1.0, -1.0, 1.0, 1.0],
            masks: vec![SafetyMask {
                id: 1,
                name: "Off".into(),
                enabled: false,
                rect: [-1.0, -1.0, 1.0, 1.0],
            }],
        };
        let mut points = vec![point(0.0, 0.0, (100, 50, 25)), point(0.0, 0.0, (0, 0, 0))];
        let before = points[0].color;

        assert_eq!(apply_safety_geometry(&mut points, &safety).unwrap(), 0);
        let c0 = points[0].color;
        let c1 = points[1].color;
        assert_eq!(c0, before);
        assert_eq!(c1, 0);
    }

    #[test]
    fn malformed_rect_is_rejected() {
        let safety = SafetyGeometry {
            safe_area: [0.5, -1.0, -0.5, 1.0],
            masks: vec![],
        };
        assert!(matches!(
            safety.validate(),
            Err(SafetyError::InvalidSafeArea(_))
        ));
    }
}
