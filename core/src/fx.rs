use crate::sdk::{SdkImagePoint, MAX_FRAME_POINTS};
use serde::{Deserialize, Serialize};
use std::{f32::consts::PI, fmt};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FxCategory {
    Geometry,
    Color,
    Animation,
    Clone,
    Position,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FxNode {
    pub id: u32,
    #[serde(rename = "type")]
    pub effect_type: String,
    pub category: FxCategory,
    pub enabled: bool,
    pub amount: f32,
    pub speed: f32,
    pub phase: f32,
    pub offset: f32,
    pub direction: i8,
    pub repeat: u32,
    pub beat_sync: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FxError {
    Unsupported(String),
    TooManyPoints(usize),
}

impl fmt::Display for FxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FxError::Unsupported(name) => write!(f, "unsupported effect: {name}"),
            FxError::TooManyPoints(n) => write!(
                f,
                "effect chain generated {n} points; BEYOND SDK maximum is {MAX_FRAME_POINTS}"
            ),
        }
    }
}

impl std::error::Error for FxError {}

pub fn apply_fx(
    input: &[SdkImagePoint],
    chain: &[FxNode],
    time_seconds: f32,
    bpm: f32,
) -> Result<Vec<SdkImagePoint>, FxError> {
    let mut points = input.to_vec();

    for node in chain.iter().filter(|n| n.enabled) {
        let amount = node.amount.clamp(0.0, 1.0);
        let phase = fx_phase(node, time_seconds, bpm);
        let wave = (phase * 2.0 * PI).sin();

        match node.effect_type.as_str() {
            "Rotate" => {
                let angle = amount * 2.0 * PI * phase * direction(node);
                transform_xy(&mut points, |x, y| rotate(x, y, angle));
            }
            "Scale" => {
                let factor = (1.0 + amount * 0.75 * wave).max(0.05);
                transform_xy(&mut points, |x, y| (x * factor, y * factor));
            }
            "Skew" => {
                let shear = amount * 0.9 * wave;
                transform_xy(&mut points, |x, y| (x + y * shear, y));
            }
            "Wave" => {
                let travel = phase * direction(node);
                transform_xy(&mut points, |x, y| {
                    (x, y + amount * 0.3 * ((x * 2.0 + travel) * 2.0 * PI).sin())
                });
            }
            "Bounce" => {
                let yoff = amount * 0.45 * ((phase * 2.0 * PI).sin().abs() - 0.5);
                transform_xy(&mut points, |x, y| (x, y + yoff));
            }
            "Strobe" => {
                let duty = (1.0 - amount * 0.9).clamp(0.05, 1.0);
                if phase.fract() > duty {
                    for p in &mut points {
                        p.color = 0;
                    }
                }
            }
            // Point/Line FX act on the real scan points within each visible
            // path, never on the blanked travel between paths.
            "Point Chase" => {
                if amount > 0.0 {
                    let head = if direction(node) > 0.0 {
                        phase
                    } else {
                        1.0 - phase
                    };
                    let half_width = (0.18 * (1.0 - amount) + 0.018).max(0.018);
                    map_visible_runs(&mut points, |p, u| {
                        let position = (u * node.repeat.max(1) as f32).rem_euclid(1.0);
                        let distance = (position - head).abs();
                        if distance.min(1.0 - distance) > half_width {
                            p.color = 0;
                        }
                    });
                }
            }
            "Point Pulse" => {
                map_visible_runs(&mut points, |p, u| {
                    let value = 0.5
                        + 0.5
                            * ((u * node.repeat.max(1) as f32 - phase * direction(node))
                                * 2.0
                                * PI)
                                .sin();
                    scale_visible_point(p, 1.0 - amount * (1.0 - value));
                });
            }
            "Line Trace" => {
                if amount > 0.0 {
                    let head = if direction(node) > 0.0 {
                        phase
                    } else {
                        1.0 - phase
                    };
                    map_visible_runs(&mut points, |p, u| {
                        let visible = if direction(node) > 0.0 {
                            u <= (1.0 - amount) + amount * head
                        } else {
                            u >= amount * head
                        };
                        if !visible {
                            p.color = 0;
                        }
                    });
                }
            }
            "Line Dash" => {
                if amount > 0.0 {
                    let duty = (1.0 - amount * 0.9).clamp(0.1, 1.0);
                    map_visible_runs(&mut points, |p, u| {
                        let cursor = (u * node.repeat.max(1) as f32 - phase * direction(node))
                            .rem_euclid(1.0);
                        if cursor > duty {
                            p.color = 0;
                        }
                    });
                }
            }
            "Color Gradient" => {
                map_visible_runs(&mut points, |p, u| {
                    if amount > 0.0 {
                        let shift = (u * direction(node) + phase) * amount;
                        let (r, g, b) = unpack_color(p.color);
                        p.color = pack_color(hue_shift(r, g, b, shift));
                    }
                });
            }
            "Color Chase" => {
                map_visible_runs(&mut points, |p, u| {
                    let cursor =
                        (u * node.repeat.max(1) as f32 - phase * direction(node)).rem_euclid(1.0);
                    let distance = cursor.min(1.0 - cursor);
                    let pulse = (1.0 - distance * 5.0).max(0.0);
                    let original = p.color;
                    let (r, g, b) = unpack_color(original);
                    p.color = pack_color(hue_shift(r, g, b, phase * amount));
                    scale_visible_point(p, (1.0 - amount) + amount * pulse);
                });
            }
            "Color Cycle" => {
                let shift = phase * amount * direction(node);
                map_visible_color(&mut points, |r, g, b, _| hue_shift(r, g, b, shift));
            }
            "Rainbow" => {
                let len = points.len().max(1) as f32;
                map_visible_color(&mut points, |r, g, b, i| {
                    let (_, s, v) = rgb_to_hsv(r, g, b);
                    hsv_to_rgb((phase + i as f32 / len).fract(), s.max(0.8), v)
                });
            }
            "Fade" => {
                let gain = (1.0 - amount * (0.5 - 0.5 * wave)).clamp(0.0, 1.0);
                map_visible_color(&mut points, |r, g, b, _| {
                    (
                        (r as f32 * gain).round() as u8,
                        (g as f32 * gain).round() as u8,
                        (b as f32 * gain).round() as u8,
                    )
                });
            }
            "Clone" => {
                points = clone_points(&points, node.repeat.max(1), amount, false)?;
            }
            "Mirror Clone" => {
                points = clone_points(&points, node.repeat.max(2), amount, true)?;
            }
            "Move X" => {
                let xoff = amount * 0.6 * wave * direction(node);
                transform_xy(&mut points, |x, y| (x + xoff, y));
            }
            "Move Y" => {
                let yoff = amount * 0.6 * wave * direction(node);
                transform_xy(&mut points, |x, y| (x, y + yoff));
            }
            "Circle Path" => {
                let a = phase * 2.0 * PI * direction(node);
                let radius = amount * 0.55;
                let (dx, dy) = (a.cos() * radius, a.sin() * radius);
                transform_xy(&mut points, |x, y| (x + dx, y + dy));
            }
            other => return Err(FxError::Unsupported(other.to_owned())),
        }
    }

    if points.len() > MAX_FRAME_POINTS {
        return Err(FxError::TooManyPoints(points.len()));
    }
    Ok(points)
}

fn fx_phase(node: &FxNode, time_seconds: f32, bpm: f32) -> f32 {
    let rate = if node.beat_sync {
        node.speed.max(0.0) * bpm.max(1.0) / 60.0
    } else {
        node.speed.max(0.0)
    };
    (node.phase + node.offset + time_seconds.max(0.0) * rate).rem_euclid(1.0)
}

fn direction(node: &FxNode) -> f32 {
    if node.direction < 0 {
        -1.0
    } else {
        1.0
    }
}

fn transform_xy(points: &mut [SdkImagePoint], mut f: impl FnMut(f32, f32) -> (f32, f32)) {
    for p in points {
        let x = p.x / 32767.0;
        let y = p.y / 32767.0;
        let (x, y) = f(x, y);
        p.x = x.clamp(-1.0, 1.0) * 32767.0;
        p.y = y.clamp(-1.0, 1.0) * 32767.0;
    }
}

fn rotate(x: f32, y: f32, a: f32) -> (f32, f32) {
    (x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos())
}

fn clone_points(
    points: &[SdkImagePoint],
    repeat: u32,
    amount: f32,
    mirror: bool,
) -> Result<Vec<SdkImagePoint>, FxError> {
    let repeat = repeat.clamp(1, 16) as usize;
    let total = points.len().saturating_mul(repeat);
    if total > MAX_FRAME_POINTS {
        return Err(FxError::TooManyPoints(total));
    }

    let mut out = Vec::with_capacity(total);
    for k in 0..repeat {
        let angle = if repeat <= 1 {
            0.0
        } else {
            k as f32 / repeat as f32 * 2.0 * PI
        };
        let scale = (1.0 - k as f32 * 0.12 * amount).max(0.15);
        for source in points.iter().copied() {
            let mut p = source;
            let mut x = p.x / 32767.0;
            let mut y = p.y / 32767.0;
            if mirror && k % 2 == 1 {
                x = -x;
            }
            (x, y) = rotate(x * scale, y * scale, angle);
            p.x = x.clamp(-1.0, 1.0) * 32767.0;
            p.y = y.clamp(-1.0, 1.0) * 32767.0;
            out.push(p);
        }
    }
    Ok(out)
}

// Each contiguous lit run is a separate laser path. Compute the path bounds
// before editing it, so a trace/dash can blank points without collapsing the
// rest of that same path into a new run.
fn map_visible_runs(points: &mut [SdkImagePoint], mut f: impl FnMut(&mut SdkImagePoint, f32)) {
    let mut start = 0;
    while start < points.len() {
        while start < points.len() && points[start].color == 0 {
            start += 1;
        }
        let mut end = start;
        while end < points.len() && points[end].color != 0 {
            end += 1;
        }
        if end == start {
            break;
        }
        let denominator = (end - start - 1).max(1) as f32;
        for (index, p) in points[start..end].iter_mut().enumerate() {
            f(p, index as f32 / denominator);
        }
        start = end;
    }
}

fn unpack_color(color: u32) -> (u8, u8, u8) {
    (color as u8, (color >> 8) as u8, (color >> 16) as u8)
}

fn pack_color((r, g, b): (u8, u8, u8)) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn scale_visible_point(p: &mut SdkImagePoint, gain: f32) {
    if p.color == 0 {
        return;
    }
    let (r, g, b) = unpack_color(p.color);
    let c = |v: u8| (v as f32 * gain.clamp(0.0, 1.0)).round() as u8;
    p.color = pack_color((c(r), c(g), c(b)));
}

fn map_visible_color(
    points: &mut [SdkImagePoint],
    mut f: impl FnMut(u8, u8, u8, usize) -> (u8, u8, u8),
) {
    for (i, p) in points.iter_mut().enumerate() {
        let color = p.color;
        if color == 0 {
            continue;
        }
        let r = (color & 0xff) as u8;
        let g = ((color >> 8) & 0xff) as u8;
        let b = ((color >> 16) & 0xff) as u8;
        let (r, g, b) = f(r, g, b, i);
        p.color = (r as u32) | ((g as u32) << 8) | ((b as u32) << 16);
    }
}

fn hue_shift(r: u8, g: u8, b: u8, shift: f32) -> (u8, u8, u8) {
    let (h, s, v) = rgb_to_hsv(r, g, b);
    hsv_to_rgb((h + shift).rem_euclid(1.0), s, v)
}

fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let r = r as f32 / 255.0;
    let g = g as f32 / 255.0;
    let b = b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;

    let h = if delta <= f32::EPSILON {
        0.0
    } else if max == r {
        ((g - b) / delta).rem_euclid(6.0) / 6.0
    } else if max == g {
        (((b - r) / delta) + 2.0) / 6.0
    } else {
        (((r - g) / delta) + 4.0) / 6.0
    };
    let s = if max <= f32::EPSILON {
        0.0
    } else {
        delta / max
    };
    (h.rem_euclid(1.0), s, max)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor() as i32;
    let f = h - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    (
        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(effect_type: &str) -> FxNode {
        FxNode {
            id: 1,
            effect_type: effect_type.into(),
            category: FxCategory::Geometry,
            enabled: true,
            amount: 1.0,
            speed: 0.0,
            phase: 0.25,
            offset: 0.0,
            direction: 1,
            repeat: 2,
            beat_sync: false,
        }
    }

    fn point(x: f32, y: f32, r: u8, g: u8, b: u8) -> SdkImagePoint {
        SdkImagePoint::normalized(x, y, 0.0, r, g, b)
    }

    fn xy(p: SdkImagePoint) -> (f32, f32) {
        (p.x / 32767.0, p.y / 32767.0)
    }

    #[test]
    fn serde_matches_cloud_fx_model() {
        let fx: FxNode = serde_json::from_str(
            r#"{"id":1,"type":"Rotate","category":"geometry","enabled":true,"amount":0.5,"speed":0.5,"phase":0,"offset":0,"direction":1,"repeat":1,"beatSync":false}"#,
        )
        .unwrap();
        assert_eq!(fx.effect_type, "Rotate");
        assert_eq!(fx.category, FxCategory::Geometry);
    }

    #[test]
    fn rotate_changes_coordinates() {
        let mut n = node("Rotate");
        n.phase = 0.25;
        n.amount = 1.0;
        let out = apply_fx(&[point(1.0, 0.0, 255, 255, 255)], &[n], 0.0, 120.0).unwrap();
        let (x, y) = xy(out[0]);
        assert!(x.abs() < 0.001);
        assert!((y - 1.0).abs() < 0.001);
    }

    #[test]
    fn skew_is_real_point_shear_not_fake_rotation() {
        let mut n = node("Skew");
        n.phase = 0.25;
        let out = apply_fx(&[point(0.0, 0.5, 255, 255, 255)], &[n], 0.0, 120.0).unwrap();
        let (x, y) = xy(out[0]);
        assert!((x - 0.45).abs() < 0.01);
        assert!((y - 0.5).abs() < 0.001);
    }

    #[test]
    fn clone_preserves_blank_points_and_checks_sdk_limit() {
        let black = point(0.0, 0.0, 0, 0, 0);
        let white = point(0.5, 0.0, 255, 255, 255);
        let n = node("Clone");
        let out = apply_fx(&[black, white], &[n], 0.0, 120.0).unwrap();
        assert_eq!(out.len(), 4);
        let c0 = out[0].color;
        let c2 = out[2].color;
        assert_eq!(c0, 0);
        assert_eq!(c2, 0);

        let huge = vec![white; MAX_FRAME_POINTS / 2 + 1];
        assert!(matches!(
            apply_fx(&huge, &[node("Clone")], 0.0, 120.0),
            Err(FxError::TooManyPoints(_))
        ));
    }

    #[test]
    fn color_cycle_changes_hue_without_unblanking_black() {
        let mut n = node("Color Cycle");
        n.amount = 1.0;
        n.phase = 1.0 / 3.0;
        let black = point(0.0, 0.0, 0, 0, 0);
        let red = point(0.0, 0.0, 255, 0, 0);
        let out = apply_fx(&[black, red], &[n], 0.0, 120.0).unwrap();
        let black_color = out[0].color;
        let shifted = out[1].color;
        assert_eq!(black_color, 0);
        assert_eq!(shifted & 0xff, 0);
        assert!(((shifted >> 8) & 0xff) > 250);
    }

    #[test]
    fn beat_sync_uses_bpm() {
        let mut n = node("Move X");
        n.speed = 1.0;
        n.phase = 0.0;
        n.beat_sync = true;
        n.amount = 0.5;
        let out = apply_fx(&[point(0.0, 0.0, 255, 255, 255)], &[n], 0.125, 120.0).unwrap();
        let (x, _) = xy(out[0]);
        assert!((x - 0.3).abs() < 0.01);
    }
}
