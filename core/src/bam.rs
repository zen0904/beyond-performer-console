use crate::sdk::SdkImagePoint;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BamMap {
    pub cols: u32,
    pub rows: u32,
    pub cells: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BamError {
    InvalidDimensions,
    WrongCellCount { expected: usize, actual: usize },
}

impl fmt::Display for BamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BamError::InvalidDimensions => write!(f, "BAM requires at least 1x1 cells"),
            BamError::WrongCellCount { expected, actual } => write!(
                f,
                "BAM cell count mismatch: expected {expected}, got {actual}"
            ),
        }
    }
}

impl std::error::Error for BamError {}

impl BamMap {
    pub fn validate(&self) -> Result<(), BamError> {
        if self.cols == 0 || self.rows == 0 {
            return Err(BamError::InvalidDimensions);
        }
        let expected = self.cols as usize * self.rows as usize;
        if self.cells.len() != expected {
            return Err(BamError::WrongCellCount {
                expected,
                actual: self.cells.len(),
            });
        }
        Ok(())
    }

    /// Sample BAM attenuation at normalized laser coordinates (-1..1).
    ///
    /// Row zero is the top of the editor, so positive laser Y maps toward row zero.
    /// Values are clamped to 0..1 and bilinearly interpolated.
    pub fn sample(&self, x: f32, y: f32) -> Result<f32, BamError> {
        self.validate()?;
        if self.cols == 1 && self.rows == 1 {
            return Ok(self.cells[0].clamp(0.0, 1.0));
        }

        let u = ((x.clamp(-1.0, 1.0) + 1.0) * 0.5) * (self.cols.saturating_sub(1) as f32);
        let v = ((1.0 - y.clamp(-1.0, 1.0)) * 0.5) * (self.rows.saturating_sub(1) as f32);

        let x0 = u.floor() as u32;
        let y0 = v.floor() as u32;
        let x1 = (x0 + 1).min(self.cols - 1);
        let y1 = (y0 + 1).min(self.rows - 1);
        let tx = u - x0 as f32;
        let ty = v - y0 as f32;

        let c00 = self.cell(x0, y0);
        let c10 = self.cell(x1, y0);
        let c01 = self.cell(x0, y1);
        let c11 = self.cell(x1, y1);

        let top = lerp(c00, c10, tx);
        let bottom = lerp(c01, c11, tx);
        Ok(lerp(top, bottom, ty).clamp(0.0, 1.0))
    }

    fn cell(&self, x: u32, y: u32) -> f32 {
        self.cells[(y * self.cols + x) as usize].clamp(0.0, 1.0)
    }
}

/// Apply a Beam Attenuation Map in-place.
///
/// This can only reduce RGB output. It never moves points and never turns a blank point on.
/// BEYOND's own downstream zone BAM still applies after this when using a Zone SDK Image.
pub fn apply_bam(points: &mut [SdkImagePoint], bam: &BamMap) -> Result<(), BamError> {
    bam.validate()?;

    for p in points {
        let color = p.color;
        if color == 0 {
            continue;
        }

        let x = p.x / 32767.0;
        let y = p.y / 32767.0;
        let gain = bam.sample(x, y)?;

        let r = (color & 0xff) as u8;
        let g = ((color >> 8) & 0xff) as u8;
        let b = ((color >> 16) & 0xff) as u8;

        let r = (r as f32 * gain).round().clamp(0.0, 255.0) as u8;
        let g = (g as f32 * gain).round().clamp(0.0, 255.0) as u8;
        let b = (b as f32 * gain).round().clamp(0.0, 255.0) as u8;
        p.color = (r as u32) | ((g as u32) << 8) | ((b as u32) << 16);
    }

    Ok(())
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sdk::SdkImagePoint;

    #[test]
    fn serde_matches_cloud_zone_bam_model() {
        let map: BamMap =
            serde_json::from_str(r#"{"cols":2,"rows":2,"cells":[1,0.5,0.25,0]}"#).unwrap();
        assert_eq!(map.cols, 2);
        assert_eq!(map.cells.len(), 4);
    }

    #[test]
    fn top_left_and_bottom_right_match_editor_grid() {
        let map = BamMap {
            cols: 2,
            rows: 2,
            cells: vec![1.0, 0.5, 0.25, 0.0],
        };
        assert!((map.sample(-1.0, 1.0).unwrap() - 1.0).abs() < 1e-6);
        assert!(map.sample(1.0, -1.0).unwrap().abs() < 1e-6);
    }

    #[test]
    fn center_bilinear_interpolation_is_average() {
        let map = BamMap {
            cols: 2,
            rows: 2,
            cells: vec![1.0, 0.0, 0.0, 1.0],
        };
        assert!((map.sample(0.0, 0.0).unwrap() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn bam_only_attenuates_color_and_keeps_blank_points_blank() {
        let map = BamMap {
            cols: 1,
            rows: 1,
            cells: vec![0.5],
        };
        let mut points = vec![
            SdkImagePoint::normalized(0.0, 0.0, 0.0, 200, 100, 50),
            SdkImagePoint::normalized(0.0, 0.0, 0.0, 0, 0, 0),
        ];
        apply_bam(&mut points, &map).unwrap();

        let c0 = points[0].color;
        let c1 = points[1].color;
        assert_eq!(c0 & 0xff, 100);
        assert_eq!((c0 >> 8) & 0xff, 50);
        assert_eq!((c0 >> 16) & 0xff, 25);
        assert_eq!(c1, 0);
    }

    #[test]
    fn malformed_map_is_rejected() {
        let map = BamMap {
            cols: 3,
            rows: 2,
            cells: vec![1.0; 5],
        };
        assert!(matches!(
            map.validate(),
            Err(BamError::WrongCellCount {
                expected: 6,
                actual: 5
            })
        ));
    }
}
