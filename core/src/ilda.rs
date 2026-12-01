//! ILDA IDTF format 5: 2D signed coordinates and per-point true RGB.
//! Used as the BEYOND-native Cue import intermediary, not a laser driver.
use crate::sdk::SdkImagePoint;

fn header(format: u8, count: u16, index: u16, total: u16, name: &str) -> [u8; 32] {
    let mut bytes = [0u8; 32];
    bytes[0..4].copy_from_slice(b"ILDA");
    bytes[7] = format;
    for (i, ch) in name.bytes().filter(u8::is_ascii).take(8).enumerate() {
        bytes[8 + i] = ch;
    }
    bytes[16..24].copy_from_slice(b"ZENSTUDI");
    bytes[24..26].copy_from_slice(&count.to_be_bytes());
    bytes[26..28].copy_from_slice(&index.to_be_bytes());
    bytes[28..30].copy_from_slice(&total.to_be_bytes());
    bytes
}

/// Emit frames without changing BEYOND's Projection Zones or applying
/// projector correction/BAM a second time. FPS is chosen on the target Cue.
pub fn encode_truecolor_2d(
    frames: &[Vec<SdkImagePoint>],
    name: &str,
) -> Result<Vec<u8>, String> {
    let total = u16::try_from(frames.len())
        .map_err(|_| "ILDA frame count exceeds the 16-bit standard".to_string())?;
    if total == 0 {
        return Err("ILDA animation has no frames".into());
    }
    let mut output = Vec::new();
    for (i, frame) in frames.iter().enumerate() {
        let count = u16::try_from(frame.len())
            .map_err(|_| "ILDA point count exceeds 65535".to_string())?;
        if count == 0 {
            return Err(format!("ILDA Frame {} is empty", i + 1));
        }
        output.extend_from_slice(&header(5, count, i as u16, total, name));
        for (j, point) in frame.iter().enumerate() {
            let x = point.x.round().clamp(-32768.0, 32767.0) as i16;
            let y = point.y.round().clamp(-32768.0, 32767.0) as i16;
            let blanked = point.color & 0x00ff_ffff == 0;
            output.extend_from_slice(&x.to_be_bytes());
            output.extend_from_slice(&y.to_be_bytes());
            output.push(
                if blanked { 0x40 } else { 0 } |
                if j + 1 == frame.len() { 0x80 } else { 0 },
            );
            // ILDA true color order is B, G, R (not ordinary RGB).
            output.push((point.color >> 16) as u8);
            output.push((point.color >> 8) as u8);
            output.push(point.color as u8);
        }
    }
    // IDTF end-of-file marker: a zero-record header.
    output.extend_from_slice(&header(5, 0, 0, 0, ""));
    Ok(output)
}
