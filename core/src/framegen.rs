use crate::sdk::{ScanRate, SdkImagePoint, MAX_FRAME_POINTS};
use serde::{Deserialize, Serialize};
use std::{f32::consts::PI, fmt};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShapeKind {
    Line,
    Point,
    Circle,
    Arc,
    Rect,
    Polygon,
    Star,
    Wave,
    Spiral,
    Text,
    Path,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShapeObj {
    pub id: u32,
    pub kind: ShapeKind,
    pub x: f32,
    pub y: f32,
    pub sx: f32,
    pub sy: f32,
    pub rot: f32,
    pub color: String,
    #[serde(default)]
    pub group: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameSettings {
    pub blank_points: u32,
    pub corner_points: u32,
    pub visible_points: u32,
    pub density: f32,
    pub scan_rate: u32,
}

#[derive(Clone, Debug)]
pub struct FrameBuild {
    pub points: Vec<SdkImagePoint>,
    pub scan_rate: ScanRate,
    pub visible_points: usize,
    pub blank_points: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FrameError {
    InvalidColor(String),
    UnsupportedShape(ShapeKind),
    EmptyFrame,
    TooManyPoints(usize),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::InvalidColor(c) => write!(f, "invalid #RRGGBB color: {c}"),
            FrameError::UnsupportedShape(k) => write!(f, "shape is not implemented yet: {k:?}"),
            FrameError::EmptyFrame => write!(f, "frame contains no drawable shapes"),
            FrameError::TooManyPoints(n) => write!(
                f,
                "generated frame has {n} points; BEYOND SDK maximum is {MAX_FRAME_POINTS}"
            ),
        }
    }
}

impl std::error::Error for FrameError {}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct P2 {
    x: f32,
    y: f32,
}

#[derive(Clone, Debug)]
struct Drawable {
    path: Vec<P2>,
    color: (u8, u8, u8),
    angular: bool,
    point: bool,
}

pub fn build_frame(
    shapes: &[ShapeObj],
    settings: &FrameSettings,
) -> Result<FrameBuild, FrameError> {
    let mut drawables = Vec::new();
    for shape in shapes {
        if matches!(shape.kind, ShapeKind::Text) {
            return Err(FrameError::UnsupportedShape(ShapeKind::Text));
        }
        let color = parse_hex_color(&shape.color)?;
        let (path, angular, point) = primitive(shape.kind);
        if path.is_empty() {
            continue;
        }
        let transformed = path
            .into_iter()
            .map(|p| transform(p, shape))
            .collect::<Vec<_>>();
        drawables.push(Drawable {
            path: transformed,
            color,
            angular,
            point,
        });
    }

    if drawables.is_empty() {
        return Err(FrameError::EmptyFrame);
    }

    let blank_each = settings.blank_points.min(256) as usize;
    let corner_each = settings.corner_points.min(128) as usize;
    let density = settings.density.clamp(0.0, 1.0);
    let requested_visible = settings.visible_points.max(drawables.len() as u32) as usize;
    // Density adjusts point concentration without making the separate visible-points
    // control meaningless. 0 = half density, 1 = full requested density.
    let requested_visible = ((requested_visible as f32) * (0.5 + 0.5 * density)).round() as usize;

    let lengths: Vec<f32> = drawables.iter().map(|d| path_length(&d.path)).collect();
    let minimums: Vec<usize> = drawables.iter().map(minimum_samples).collect();
    let minimum_visible: usize = minimums.iter().sum();

    let travel_budget = blank_each.saturating_mul(drawables.len() + 1);
    let corner_slots: usize = drawables
        .iter()
        .map(|d| {
            if d.angular {
                d.path.len().saturating_sub(2)
            } else {
                0
            }
        })
        .sum();
    let corner_budget = corner_each.saturating_mul(corner_slots);
    let overhead = travel_budget.saturating_add(corner_budget);

    if overhead.saturating_add(minimum_visible) > MAX_FRAME_POINTS {
        return Err(FrameError::TooManyPoints(
            overhead.saturating_add(minimum_visible),
        ));
    }

    let max_visible = MAX_FRAME_POINTS - overhead;
    let visible_budget = requested_visible.max(minimum_visible).min(max_visible);

    // Give every shape enough samples to preserve its topology first, then distribute
    // the remaining visible-point budget by path length.
    let mut allocations = minimums;
    let mut remaining = visible_budget.saturating_sub(minimum_visible);
    if remaining > 0 {
        let total_length: f32 = lengths.iter().sum();
        let weights: Vec<f32> = if total_length > f32::EPSILON {
            lengths.iter().map(|v| *v / total_length).collect()
        } else {
            vec![1.0 / drawables.len() as f32; drawables.len()]
        };

        let mut fractions = Vec::with_capacity(drawables.len());
        let initial_remaining = remaining;
        for (i, weight) in weights.iter().copied().enumerate() {
            let exact = initial_remaining as f32 * weight;
            let whole = exact.floor() as usize;
            allocations[i] += whole;
            remaining = remaining.saturating_sub(whole);
            fractions.push((i, exact - whole as f32));
        }
        fractions.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (i, _) in fractions.into_iter().cycle().take(remaining) {
            allocations[i] += 1;
        }
    }

    let mut points = Vec::with_capacity((visible_budget + overhead).min(MAX_FRAME_POINTS));
    let mut visible_count = 0usize;
    let mut blank_count = 0usize;
    let mut previous_end: Option<P2> = None;

    for (index, drawable) in drawables.iter().enumerate() {
        let first = drawable.path[0];

        if let Some(prev) = previous_end {
            append_blank_travel(&mut points, prev, first, blank_each);
            blank_count += blank_each;
        } else {
            append_blank_hold(&mut points, first, blank_each);
            blank_count += blank_each;
        }

        let samples: Vec<(P2, bool)> = if drawable.point {
            vec![(first, false); allocations[index].max(1)]
        } else if drawable.angular {
            resample_angular_polyline(&drawable.path, allocations[index])
        } else {
            resample_polyline(&drawable.path, allocations[index].max(2))
                .into_iter()
                .map(|p| (p, false))
                .collect()
        };

        for (p, corner) in samples.iter().copied() {
            let (r, g, b) = drawable.color;
            points.push(SdkImagePoint::normalized(p.x, p.y, 0.0, r, g, b));
            visible_count += 1;

            if corner && corner_each > 0 {
                for _ in 0..corner_each {
                    points.push(SdkImagePoint::normalized(p.x, p.y, 0.0, r, g, b));
                    visible_count += 1;
                }
            }
        }

        previous_end = samples
            .last()
            .map(|(p, _)| *p)
            .or_else(|| drawable.path.last().copied());
    }

    if let Some(last) = previous_end {
        append_blank_hold(&mut points, last, blank_each);
        blank_count += blank_each;
    }

    debug_assert!(points.len() <= MAX_FRAME_POINTS);

    Ok(FrameBuild {
        points,
        scan_rate: ScanRate::PointsPerSecond(settings.scan_rate.max(1)),
        visible_points: visible_count,
        blank_points: blank_count,
    })
}

fn primitive(kind: ShapeKind) -> (Vec<P2>, bool, bool) {
    const N: usize = 64;
    let mut p = Vec::new();
    match kind {
        ShapeKind::Line => {
            p.push(P2 { x: -1.0, y: 0.0 });
            p.push(P2 { x: 1.0, y: 0.0 });
            (p, false, false)
        }
        ShapeKind::Point => {
            p.push(P2::default());
            (p, false, true)
        }
        ShapeKind::Circle => {
            for i in 0..=N {
                let a = i as f32 / N as f32 * 2.0 * PI;
                p.push(P2 {
                    x: a.cos(),
                    y: a.sin(),
                });
            }
            (p, false, false)
        }
        ShapeKind::Arc => {
            for i in 0..=N {
                let a = i as f32 / N as f32 * 1.4 * PI;
                p.push(P2 {
                    x: a.cos(),
                    y: a.sin(),
                });
            }
            (p, false, false)
        }
        ShapeKind::Rect => (
            vec![
                P2 { x: -1.0, y: -1.0 },
                P2 { x: 1.0, y: -1.0 },
                P2 { x: 1.0, y: 1.0 },
                P2 { x: -1.0, y: 1.0 },
                P2 { x: -1.0, y: -1.0 },
            ],
            true,
            false,
        ),
        ShapeKind::Polygon => {
            for i in 0..=6 {
                let a = i as f32 / 6.0 * 2.0 * PI;
                p.push(P2 {
                    x: a.cos(),
                    y: a.sin(),
                });
            }
            (p, true, false)
        }
        ShapeKind::Star => {
            for i in 0..=10 {
                let r = if i % 2 == 1 { 0.42 } else { 1.0 };
                let a = i as f32 / 10.0 * 2.0 * PI + PI / 2.0;
                p.push(P2 {
                    x: r * a.cos(),
                    y: r * a.sin(),
                });
            }
            (p, true, false)
        }
        ShapeKind::Wave => {
            for i in 0..=N {
                let t = i as f32 / N as f32;
                p.push(P2 {
                    x: -1.0 + 2.0 * t,
                    y: 0.5 * (t * 4.0 * PI).sin(),
                });
            }
            (p, false, false)
        }
        ShapeKind::Spiral => {
            for i in 0..=N * 2 {
                let t = i as f32 / (N * 2) as f32;
                p.push(P2 {
                    x: t * (t * 6.0 * PI).cos(),
                    y: t * (t * 6.0 * PI).sin(),
                });
            }
            (p, false, false)
        }
        ShapeKind::Path => (
            vec![
                P2 { x: -1.0, y: -0.6 },
                P2 { x: -0.3, y: 0.8 },
                P2 { x: 0.2, y: -0.2 },
                P2 { x: 1.0, y: 0.6 },
            ],
            true,
            false,
        ),
        ShapeKind::Text => (Vec::new(), false, false),
    }
}

fn transform(p: P2, shape: &ShapeObj) -> P2 {
    let x = p.x * shape.sx;
    let y = p.y * shape.sy;
    let r = shape.rot.to_radians();
    P2 {
        x: shape.x + x * r.cos() - y * r.sin(),
        y: shape.y + x * r.sin() + y * r.cos(),
    }
}

fn minimum_samples(drawable: &Drawable) -> usize {
    if drawable.point {
        1
    } else if drawable.angular {
        drawable.path.len().max(2)
    } else {
        2
    }
}

fn resample_angular_polyline(path: &[P2], count: usize) -> Vec<(P2, bool)> {
    if path.len() <= 1 {
        return path
            .first()
            .copied()
            .map(|p| vec![(p, false)])
            .unwrap_or_default();
    }

    let count = count.max(path.len());
    let segments = path.len() - 1;
    let extra_total = count - path.len();
    let lengths = path
        .windows(2)
        .map(|w| distance(w[0], w[1]))
        .collect::<Vec<_>>();
    let total_length: f32 = lengths.iter().sum();

    let mut extras = vec![0usize; segments];
    if extra_total > 0 {
        let weights: Vec<f32> = if total_length > f32::EPSILON {
            lengths.iter().map(|v| *v / total_length).collect()
        } else {
            vec![1.0 / segments as f32; segments]
        };

        let mut left = extra_total;
        let mut fractions = Vec::with_capacity(segments);
        for (i, weight) in weights.iter().copied().enumerate() {
            let exact = extra_total as f32 * weight;
            let whole = exact.floor() as usize;
            extras[i] = whole;
            left = left.saturating_sub(whole);
            fractions.push((i, exact - whole as f32));
        }
        fractions.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (i, _) in fractions.into_iter().cycle().take(left) {
            extras[i] += 1;
        }
    }

    let mut out = Vec::with_capacity(count);
    out.push((path[0], false));
    for segment in 0..segments {
        let from = path[segment];
        let to = path[segment + 1];
        let interior = extras[segment];
        for j in 1..=interior {
            let t = j as f32 / (interior + 1) as f32;
            out.push((lerp(from, to, t), false));
        }

        // Only original geometry vertices receive corner dwell. The final point is
        // not marked because there is no outgoing segment inside this shape.
        let is_original_corner = segment + 1 < path.len() - 1;
        out.push((to, is_original_corner));
    }
    out
}

fn path_length(path: &[P2]) -> f32 {
    path.windows(2).map(|w| distance(w[0], w[1])).sum::<f32>()
}

fn resample_polyline(path: &[P2], count: usize) -> Vec<P2> {
    if path.len() <= 1 || count <= 1 {
        return path.first().copied().into_iter().collect();
    }
    let lengths = path
        .windows(2)
        .map(|w| distance(w[0], w[1]))
        .collect::<Vec<_>>();
    let total = lengths.iter().sum::<f32>();
    if total <= f32::EPSILON {
        return vec![path[0]; count];
    }

    let mut out = Vec::with_capacity(count);
    let mut segment = 0usize;
    let mut segment_start_distance = 0.0f32;
    for i in 0..count {
        let target = if count == 1 {
            0.0
        } else {
            total * i as f32 / (count - 1) as f32
        };
        while segment + 1 < lengths.len() && segment_start_distance + lengths[segment] < target {
            segment_start_distance += lengths[segment];
            segment += 1;
        }
        let len = lengths[segment].max(f32::EPSILON);
        let t = ((target - segment_start_distance) / len).clamp(0.0, 1.0);
        out.push(lerp(path[segment], path[segment + 1], t));
    }
    out
}

fn append_blank_hold(points: &mut Vec<SdkImagePoint>, at: P2, count: usize) {
    for _ in 0..count {
        points.push(SdkImagePoint::normalized(at.x, at.y, 0.0, 0, 0, 0));
    }
}

fn append_blank_travel(points: &mut Vec<SdkImagePoint>, from: P2, to: P2, count: usize) {
    if count == 0 {
        return;
    }
    for i in 1..=count {
        let t = i as f32 / count as f32;
        let p = lerp(from, to, t);
        points.push(SdkImagePoint::normalized(p.x, p.y, 0.0, 0, 0, 0));
    }
}

fn distance(a: P2, b: P2) -> f32 {
    ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
}

fn lerp(a: P2, b: P2, t: f32) -> P2 {
    P2 {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    }
}

fn parse_hex_color(s: &str) -> Result<(u8, u8, u8), FrameError> {
    let raw = s.strip_prefix('#').unwrap_or(s);
    if raw.len() != 6 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(FrameError::InvalidColor(s.to_owned()));
    }
    let r = u8::from_str_radix(&raw[0..2], 16).map_err(|_| FrameError::InvalidColor(s.into()))?;
    let g = u8::from_str_radix(&raw[2..4], 16).map_err(|_| FrameError::InvalidColor(s.into()))?;
    let b = u8::from_str_radix(&raw[4..6], 16).map_err(|_| FrameError::InvalidColor(s.into()))?;
    Ok((r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> FrameSettings {
        FrameSettings {
            blank_points: 4,
            corner_points: 2,
            visible_points: 100,
            density: 1.0,
            scan_rate: 30_000,
        }
    }

    fn shape(kind: ShapeKind) -> ShapeObj {
        ShapeObj {
            id: 1,
            kind,
            x: 0.0,
            y: 0.0,
            sx: 0.5,
            sy: 0.25,
            rot: 0.0,
            color: "#112233".into(),
            group: None,
        }
    }

    fn coords(p: &SdkImagePoint) -> (f32, f32, u32) {
        let x = p.x;
        let y = p.y;
        let color = p.color;
        (x, y, color)
    }

    #[test]
    fn line_transform_and_color_match_ui_model() {
        let mut s = shape(ShapeKind::Line);
        s.x = 0.25;
        s.y = -0.5;
        s.rot = 90.0;
        let built = build_frame(&[s], &settings()).unwrap();
        let visible = built
            .points
            .iter()
            .filter(|p| {
                let color = p.color;
                color != 0
            })
            .collect::<Vec<_>>();
        let (x0, y0, c0) = coords(visible[0]);
        let (x1, y1, _) = coords(visible[visible.len() - 1]);
        assert!((x0 / 32767.0 - 0.25).abs() < 0.001);
        assert!((y0 / 32767.0 - -1.0).abs() < 0.001);
        assert!((x1 / 32767.0 - 0.25).abs() < 0.001);
        assert!((y1 / 32767.0 - 0.0).abs() < 0.001);
        assert_eq!(c0, 0x0033_2211);
    }

    #[test]
    fn circle_is_closed() {
        let built = build_frame(&[shape(ShapeKind::Circle)], &settings()).unwrap();
        let visible = built
            .points
            .iter()
            .filter(|p| {
                let color = p.color;
                color != 0
            })
            .collect::<Vec<_>>();
        let a = coords(visible[0]);
        let b = coords(visible[visible.len() - 1]);
        assert!((a.0 - b.0).abs() < 1.0);
        assert!((a.1 - b.1).abs() < 1.0);
    }

    #[test]
    fn blank_travel_points_are_black() {
        let a = shape(ShapeKind::Line);
        let mut b = shape(ShapeKind::Line);
        b.id = 2;
        b.x = 0.8;
        let built = build_frame(&[a, b], &settings()).unwrap();
        assert!(built.blank_points >= 12);
        assert!(built.points.iter().any(|p| {
            let color = p.color;
            color == 0
        }));
    }

    #[test]
    fn text_is_explicitly_unsupported_until_model_has_text_payload() {
        assert_eq!(
            build_frame(&[shape(ShapeKind::Text)], &settings()).unwrap_err(),
            FrameError::UnsupportedShape(ShapeKind::Text)
        );
    }

    #[test]
    fn generated_frame_never_exceeds_sdk_limit() {
        let shapes = (0..32)
            .map(|i| {
                let mut s = shape(ShapeKind::Star);
                s.id = i;
                s.x = (i as f32 / 31.0) * 1.8 - 0.9;
                s
            })
            .collect::<Vec<_>>();
        let mut f = settings();
        f.visible_points = 20_000;
        f.blank_points = 40;
        f.corner_points = 20;
        let built = build_frame(&shapes, &f).unwrap();
        assert!(built.points.len() <= MAX_FRAME_POINTS);
    }

    #[test]
    fn serde_matches_cloud_shape_model() {
        let json = r##"{"id":1,"kind":"wave","x":0.1,"y":-0.2,"sx":0.4,"sy":0.5,"rot":30,"color":"#ffffff"}"##;
        let shape: ShapeObj = serde_json::from_str(json).unwrap();
        assert_eq!(shape.kind, ShapeKind::Wave);
        assert_eq!(shape.group, None);

        let frame: FrameSettings = serde_json::from_str(
            r#"{"blankPoints":8,"cornerPoints":4,"visiblePoints":600,"density":0.6,"scanRate":30000}"#,
        )
        .unwrap();
        assert_eq!(frame.scan_rate, 30_000);
    }
}
