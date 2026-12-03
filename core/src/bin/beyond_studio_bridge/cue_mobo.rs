use crate::cue_native::NativeCueImage;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    io,
    net::TcpStream,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tungstenite::{connect, stream::MaybeTlsStream, Error, Message, WebSocket};

type MoboSocket = WebSocket<MaybeTlsStream<TcpStream>>;
static MOBO_SESSION: OnceLock<Mutex<Option<MoboSocket>>> = OnceLock::new();
// The full Cue animation uses its own persistent MoboLaser socket, so 48
// thumbnail requests never stall Studio calibration or the regular Cue preview.
static MOBO_ANIM_SESSION: OnceLock<Mutex<Option<MoboSocket>>> = OnceLock::new();
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCueAnimatedImage {
    pub slot: u32,
    pub png_base64: String,
    pub hash: String,
}

// Stable 64-bit FNV-1a. Hashes are advisory client cache keys; BEYOND renders
// all requested frames, but unchanged images never need to be re-decoded by
// Safari or sent across the network again.
fn native_png_hash(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}



pub(crate) fn encode_base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(chunk.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        out.push(ABC[((n >> 18) & 63) as usize] as char);
        out.push(ABC[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            ABC[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ABC[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCueInfo {
    pub slot: u32,
    pub name: String,
    pub comment: String,
    pub empty: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCuePlayer {
    pub page: u32,
    pub slot: u32,
}

#[derive(Debug)]
pub struct LiveCuePage {
    pub page_count: u32,
    pub pages: Vec<String>,
    pub cues: Vec<NativeCueInfo>,
    pub thumbnails: Vec<NativeCueImage>,
    pub cue_mode: Option<String>,
    pub active_workspace_path: Option<String>,
    pub active_players: Option<Vec<NativeCuePlayer>>,
}

fn request(
    ws: &mut tungstenite::WebSocket<MaybeTlsStream<TcpStream>>,
    packet: Value,
) -> Result<(), String> {
    ws.send(Message::Text(packet.to_string().into()))
        .map_err(|e| format!("MoboLaser request: {e}"))
}

pub fn read_page(page: u32, host: &str) -> Result<LiveCuePage, String> {
    // A dedicated native socket per requested page prevents obsolete page
    // fetches from holding MOBO_SESSION's global mutex while the performer
    // has already pressed Page Up again. Other Cue editor Frame reads keep
    // their original, independent persistent socket.
    let mut session = connect_native(host)?;
    fetch_page(&mut session, page)
}

/// The BEYOND 5.5 native MoboLaser protocol exposes UGC and the four
/// original mesh corner points. Unlike Zone Live Control, this is calibration
/// state, with the original coordinate signs supplied by BEYOND.
#[derive(Debug)]
pub struct NativeZoneCalibration {
    pub ugc: Value,
    pub mesh: Value,
}

const NATIVE_UGC_KEYS: [&str; 23] = [
    "sizeX", "sizeY", "positionX", "positionY", "rotationZ",
    "linearityX", "linearityY", "keystoneX", "keystoneY",
    "pincussionX", "pincussionY", "pincussionOffsetX", "pincussionOffsetY",
    "bowX", "bowY", "bowOffsetX", "bowOffsetY", "shearX", "shearY",
    "symmetryX", "symmetryY", "symmetryOffsetX", "symmetryOffsetY",
];

pub fn read_zone_calibration(zone: u32, host: &str) -> Result<NativeZoneCalibration, String> {
    if zone == 0 {
        return Err("Native Zone IDs start at one".into());
    }
    // Each request is short-lived and independent of the Cue thumbnails.
    let mut ws = connect_native(host)?;
    fetch_zone_calibration(&mut ws, zone - 1)
}

/// BEYOND's native MoboLaser UGC accepts sparse updates; omitted calibration
/// fields retain their original values. Never send the 'test' laser flag.
pub fn write_zone_ugc_scalar(
    zone: u32, field: &str, value: f64, host: &str,
) -> Result<NativeZoneCalibration, String> {
    if zone == 0 || !NATIVE_UGC_KEYS.contains(&field) || !value.is_finite() {
        return Err("Invalid native BEYOND UGC field or value".into());
    }
    let index = zone - 1;
    let mut patch = serde_json::Map::new();
    patch.insert("index".into(), json!(index));
    patch.insert(field.to_owned(), json!(value));
    let mut ws = connect_native(host)?;
    request(&mut ws, json!({"Cmd":"ugc","ugc":patch}))?;
    // Same connection enforces write-then-read ordering through BEYOND.
    let actual = fetch_zone_calibration(&mut ws, index)?;
    let received = actual.ugc[field].as_f64()
        .ok_or("BEYOND did not return edited native UGC field")?;
    if (received - value).abs() > 0.05 {
        return Err(format!(
            "BEYOND native UGC did not apply {field}={value}, actual={received}"
        ));
    }
    Ok(actual)
}

/// Sparse original Mesh corner edit, using BEYOND's own AutoRecalc handling.
    /// BEYOND may reposition interior nodes when AutoRecalc is enabled. The
    /// caller must refresh the complete live native Mesh after this operation.
pub fn write_zone_mesh_corner(
    zone: u32, field: &str, value: f64, host: &str,
) -> Result<NativeZoneCalibration, String> {
    const CORNERS: [&str; 8] = ["ax","ay","bx","by","cx","cy","dx","dy"];
    if zone == 0 || !CORNERS.contains(&field) || !value.is_finite() {
        return Err("Invalid BEYOND native Mesh corner or value".into());
    }
    let index = zone - 1;
    let mut patch = serde_json::Map::new();
    patch.insert("index".into(), json!(index));
    patch.insert(field.to_owned(), json!(value));
    let mut ws = connect_native(host)?;
    request(&mut ws, json!({"Cmd":"mesh","mesh":patch}))?;
    let actual = fetch_zone_calibration(&mut ws, index)?;
    let native = actual.mesh[field].as_f64()
        .ok_or("BEYOND did not return original Mesh corner")?;
    if (native - value).abs() > 0.05 {
        return Err(format!(
            "BEYOND native Mesh did not apply {field}={value}, actual={native}"
        ));
    }
    Ok(actual)
}

fn fetch_zone_calibration(ws: &mut MoboSocket, index: u32)
    -> Result<NativeZoneCalibration, String>
{
    request(ws, json!({"Cmd":"ugc","ugc":{"index":index}}))?;
    request(ws, json!({"Cmd":"mesh","mesh":{"index":index}}))?;
    let started = Instant::now();
    let mut ugc = None;
    let mut mesh = None;
    while started.elapsed() < Duration::from_secs(4) {
        match ws.read() {
            Ok(Message::Text(raw)) => {
                let Ok(packet) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                match packet["topic"].as_str() {
                    Some("ugc") if packet["ugc"]["index"].as_u64() == Some(index as u64) =>
                        ugc = Some(packet["ugc"].clone()),
                    Some("mesh") if packet["mesh"]["index"].as_u64() == Some(index as u64) =>
                        mesh = Some(packet["mesh"].clone()),
                    Some("error") => {
                        return Err(format!("BEYOND native calibration: {}",
                            packet["text"].as_str().unwrap_or("unknown error")));
                    }
                    _ => {}
                }
                if ugc.is_some() && mesh.is_some() { break; }
            }
            Ok(Message::Ping(data)) => {
                ws.send(Message::Pong(data)).map_err(|e| e.to_string())?;
            }
            Ok(Message::Close(_)) => return Err("BEYOND closed calibration stream".into()),
            Err(Error::Io(ref e)) if matches!(e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {},
            Err(e) => return Err(format!("BEYOND MoboLaser calibration: {e}")),
            _ => {},
        }
    }
    Ok(NativeZoneCalibration {
        ugc: ugc.ok_or("BEYOND did not return native UGC")?,
        mesh: mesh.ok_or("BEYOND did not return native Mesh corners")?,
    })
}

fn connect_native(host: &str) -> Result<MoboSocket, String> {
    let (mut ws, _) = connect(format!("ws://{host}:8085/"))
        .map_err(|e| format!("BEYOND native MoboLaser 8085: {e}"))?;
    if let MaybeTlsStream::Plain(stream) = ws.get_mut() {
        stream
            .set_read_timeout(Some(Duration::from_millis(1200)))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(Duration::from_millis(1200)))
            .map_err(|e| e.to_string())?;
        stream.set_nodelay(true).map_err(|e| e.to_string())?;
    }
    Ok(ws)
}

fn fetch_page(ws: &mut MoboSocket, page: u32) -> Result<LiveCuePage, String> {
    if page == 0 {
        return Err("BEYOND page starts at 1".into());
    }
    let page_index = page - 1;
    request(ws, json!({"Cmd":"wsinfo"}))?;
    request(ws, json!({"Cmd":"pageinfo","index":page_index}))?;
    request(ws, json!({"Cmd":"grid1mode"}))?;
    request(ws, json!({"Cmd":"appstatus"}))?;
    request(ws, json!({"Cmd":"cueplayers"}))?;

    let started = Instant::now();
    let mut pages: Option<Vec<String>> = None;
    let mut cues: Option<Vec<NativeCueInfo>> = None;
    let mut expected = 0usize;
    let mut images = std::collections::BTreeMap::<u32, NativeCueImage>::new();
    let mut requested = false;
    let mut cue_mode: Option<String> = None;
    let mut active_workspace_path: Option<String> = None;
    let mut active_players: Option<Vec<NativeCuePlayer>> = None;
    while started.elapsed() < Duration::from_secs(6) {
        match ws.read() {
            Ok(Message::Text(raw)) => {
                let Ok(packet) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                if packet["topic"] == "error" {
                    return Err(format!(
                        "BEYOND native Cue: {}",
                        packet["text"].as_str().unwrap_or("unknown error")
                    ));
                }
                if packet["topic"] == "cueplayers" {
                    if let Some(entries) = packet["active"].as_array() {
                        active_players = Some(
                            entries
                                .iter()
                                .filter_map(|player| {
                                    Some(NativeCuePlayer {
                                        page: player["page"].as_u64()? as u32 + 1,
                                        slot: player["cue"].as_u64()? as u32 + 1,
                                    })
                                })
                                .collect(),
                        );
                    }
                    continue;
                }
                if packet["topic"] == "status" {
                    active_workspace_path = packet["app"]["wsfile"].as_str().map(str::to_owned);
                    continue;
                }
                if packet["topic"] == "grid1mode" {
                    // Verified on BEYOND 5.5: cueRule 0 = One Cue,
                    // cueRule 2 = Multi Cue. Other rules remain untouched.
                    cue_mode = match packet["state"]["cueRule"].as_u64() {
                        Some(0) => Some("single".to_owned()),
                        Some(2) => Some("multi".to_owned()),
                        _ => None,
                    };
                    continue;
                }
                if packet["topic"] != "cmd" {
                    continue;
                }
                let info = &packet["info"];
                if let Some(entries) = info["allPages"].as_array() {
                    pages = Some(
                        entries
                            .iter()
                            .enumerate()
                            .map(|(i, e)| {
                                e["name"]
                                    .as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| format!("Page {}", i + 1))
                            })
                            .collect(),
                    );
                }
                if let Some(entries) = info["cue"].as_array() {
                    if info["info"]["pageIndex"].as_u64() != Some(page_index as u64) {
                        continue;
                    }
                    let list = entries
                        .iter()
                        .enumerate()
                        .map(|(i, c)| NativeCueInfo {
                            slot: i as u32 + 1,
                            name: c["name"].as_str().unwrap_or("").to_owned(),
                            comment: c["comment"].as_str().unwrap_or("").to_owned(),
                            empty: c["empty"].as_bool().unwrap_or(true),
                        })
                        .collect::<Vec<_>>();
                    if !requested {
                        // Live Grid1 renders 48 slots and Layer4's fixed Grid2
                        // renders 64. Cue metadata may contain 256 slots, but
                        // thumbnails for hidden slots waste native renderer
                        // time on every Page Up/Down.
                        for entry in &list {
                            if entry.empty || entry.slot > 64 {
                                continue;
                            }
                            request(
                                ws,
                                json!({
                                    "Cmd":"cuethumb", "size":64,
                                    "page":page_index, "cue":entry.slot-1,
                                    "time":0, "backcolor":"$000000"
                                }),
                            )?;
                            expected += 1;
                        }
                        requested = true;
                    }
                    cues = Some(list);
                }
            }
            Ok(Message::Binary(bytes)) => {
                let bytes = bytes.as_ref();
                if bytes.len() < 48
                    || u32::from_le_bytes(bytes[0..4].try_into().unwrap()) != 0x1776_6554
                    || u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize != bytes.len()
                    || &bytes[40..48] != b"\x89PNG\r\n\x1a\n"
                {
                    continue;
                }
                let id = u32::from_le_bytes(bytes[32..36].try_into().unwrap());
                if id & 0xffff != page_index {
                    continue;
                }
                let slot = (id >> 16) + 1;
                images.insert(
                    slot,
                    NativeCueImage {
                        slot,
                        png_base64: encode_base64(&bytes[40..]),
                    },
                );
            }
            Ok(Message::Ping(data)) => {
                ws.send(Message::Pong(data)).map_err(|e| e.to_string())?;
            }
            Ok(Message::Close(_)) => return Err("BEYOND MoboLaser closed live Cue stream".into()),
            Ok(_) => {}
            Err(Error::Io(ref e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) => {}
            Err(e) => return Err(format!("BEYOND MoboLaser Cue stream: {e}")),
        }
        // The renderer's actual thumbnails and PageInfo are the only
        // mandatory page-switch inputs. Grid mode/workspace status/cueplayers
        // are auxiliary and can be missing on some BEYOND versions, causing
        // an otherwise complete page to sit here for the full 6s timeout.
        if pages.is_some()
            && cues.is_some()
            && requested
            && images.len() == expected
        {
            break;
        }
    }
    let cues = cues.ok_or("BEYOND MoboLaser did not return PageInfo")?;
    let pages = pages.ok_or("BEYOND MoboLaser did not return WsInfo")?;
    if images.len() != expected {
        return Err(format!(
            "BEYOND MoboLaser returned {}/{} native Cue thumbnails",
            images.len(),
            expected
        ));
    }
    Ok(LiveCuePage {
        page_count: pages.len() as u32,
        pages,
        cues,
        thumbnails: images.into_values().collect(),
        cue_mode,
        active_workspace_path,
        active_players,
    })
}

/// Forward MoboLaser's native Cue-player change events over the bridge's
/// existing subscriber broadcast. This is push feedback, independent of the
/// periodic thumbnail snapshot requests.
pub fn listen_cueplayers<F>(host: &str, mut forward: F) -> Result<(), String>
where
    F: FnMut(Vec<NativeCuePlayer>),
{
    let mut ws = connect_native(host)?;
    request(&mut ws, json!({"Cmd":"cueplayers"}))?;
    loop {
        match ws.read() {
            Ok(Message::Text(raw)) => {
                let Ok(packet) = serde_json::from_str::<Value>(&raw) else {
                    continue;
                };
                if packet["topic"] != "cueplayers" {
                    continue;
                }
                let Some(players) = packet["active"].as_array() else {
                    continue;
                };
                forward(
                    players
                        .iter()
                        .filter_map(|player| {
                            Some(NativeCuePlayer {
                                page: player["page"].as_u64()? as u32 + 1,
                                slot: player["cue"].as_u64()? as u32 + 1,
                            })
                        })
                        .collect(),
                );
            }
            Ok(Message::Ping(bytes)) => {
                ws.send(Message::Pong(bytes)).map_err(|e| e.to_string())?;
            }
            Ok(Message::Close(_)) => return Err("MoboLaser cue player socket closed".into()),
            Err(Error::Io(e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) => {}
            Err(e) => return Err(format!("MoboLaser Cue players: {e}")),
            _ => {}
        }
    }
}

/// Render every populated Cue in a single native MoboLaser batch. Unlike
/// individual HTTP/WS requests, one request burst returns the entire Grid
/// together, preserving responsiveness of the separate control connection.
pub fn read_animated_page(
    page: u32, slots: &[u32], time_ms: u32, preview_slot: Option<u32>,
    positions: &std::collections::HashMap<u32, u32>,
    known_hashes: &std::collections::HashMap<u32, String>, host: &str,
) -> Result<Vec<NativeCueAnimatedImage>, String> {
    if page == 0 || slots.iter().any(|&slot| slot == 0 || slot > 256) {
        return Err("Native animation Cue page/slot is not 1-based".into());
    }
    if slots.is_empty() {
        return Ok(Vec::new());
    }
    let lock = MOBO_ANIM_SESSION.get_or_init(|| Mutex::new(None));
    let mut session = lock.lock().map_err(|e| e.to_string())?;
    if session.is_none() {
        *session = Some(connect_native(host)?);
    }
    let result = fetch_animated_page(
        session.as_mut().unwrap(), page, slots, time_ms, preview_slot, positions,
        known_hashes,
    );
    if result.is_err() {
        *session = None;
    }
    result
}

fn fetch_animated_page(
    ws: &mut MoboSocket, page: u32, slots: &[u32], time_ms: u32,
    _preview_slot: Option<u32>, positions: &std::collections::HashMap<u32, u32>,
    known_hashes: &std::collections::HashMap<u32, String>,
) -> Result<Vec<NativeCueAnimatedImage>, String> {
    use std::collections::{BTreeMap, BTreeSet};
    let expected: BTreeSet<u32> = slots.iter().copied().collect();
    let page_index = page - 1;
    // In BEYOND 5.5, all cuethumb calls on a MoboLaser connection can be
    // sent in one burst; one binary packet follows for every requested Cue.
    for &slot in &expected {
        request(ws, json!({
            // The top monitor is only ~83 CSS px tall. BEYOND paints the
            // same 1-pixel laser stroke at both 64px and 256px; downscaling
            // 256->83 makes animated strokes ~4x dimmer than the initial
            // 64px Cue thumbnail. Render the entire live hardware grid at
            // native 64px, including the top monitor. The fullscreen Cue
            // inspector still requests its own 256px image separately.
            "Cmd":"cuethumb", "size":64,
            "page":page_index, "cue":slot-1,
            "time":positions.get(&slot).copied().unwrap_or(time_ms),
            "backcolor":"$000000"
        }))?;
    }
    let mut images = BTreeMap::<u32, NativeCueAnimatedImage>::new();
    let mut received = BTreeSet::<u32>::new();
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(3) && received.len() < expected.len() {
        match ws.read() {
            Ok(Message::Binary(bytes)) => {
                let bytes = bytes.as_ref();
                if bytes.len() < 48
                    || u32::from_le_bytes(bytes[0..4].try_into().unwrap()) != 0x1776_6554
                    || u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize != bytes.len()
                    || &bytes[40..48] != b"\x89PNG\r\n\x1a\n"
                {
                    continue;
                }
                let id = u32::from_le_bytes(bytes[32..36].try_into().unwrap());
                let slot = (id >> 16) + 1;
                if id & 0xffff != page_index || !expected.contains(&slot) {
                    continue;
                }
                received.insert(slot);
                let png = &bytes[40..];
                let hash = native_png_hash(png);
                if known_hashes.get(&slot).is_some_and(|prev| prev == &hash) {
                    continue;
                }
                images.insert(slot, NativeCueAnimatedImage {
                    slot, png_base64: encode_base64(png), hash,
                });
            }
            Ok(Message::Text(raw)) => {
                if let Ok(packet) = serde_json::from_str::<Value>(&raw) {
                    if packet["topic"] == "error" {
                        return Err(format!("BEYOND Cue animation: {}", packet["text"]
                            .as_str().unwrap_or("native animation unavailable")));
                    }
                }
            }
            Ok(Message::Ping(bytes)) => {
                ws.send(Message::Pong(bytes)).map_err(|e| e.to_string())?;
            }
            Ok(Message::Close(_)) => return Err("BEYOND Cue animation socket closed".into()),
            Err(Error::Io(ref error)) if matches!(
                error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ) => {}
            Err(error) => return Err(format!("BEYOND Cue animation: {error}")),
            _ => {}
        }
    }
    if received.len() != expected.len() {
        return Err(format!("BEYOND Cue animation returned {}/{} frames",
            received.len(), expected.len()));
    }
    Ok(images.into_values().collect())
}

/// Render one native BEYOND Cue frame at a chosen timeline position.
pub fn read_cue_frame(page: u32, slot: u32, time_ms: u32, host: &str) -> Result<String, String> {
    if page == 0 || slot == 0 || slot > 256 {
        return Err("Cue page/slot must be 1-based (slot 1..256)".into());
    }
    let lock = MOBO_SESSION.get_or_init(|| Mutex::new(None));
    let mut session = lock.lock().map_err(|e| e.to_string())?;
    if session.is_none() {
        *session = Some(connect_native(host)?);
    }
    let result = fetch_cue_frame(session.as_mut().unwrap(), page, slot, time_ms);
    if result.is_err() {
        *session = None;
    }
    result
}

fn fetch_cue_frame(
    ws: &mut MoboSocket,
    page: u32,
    slot: u32,
    time_ms: u32,
) -> Result<String, String> {
    request(
        ws,
        json!({
            "Cmd":"cuethumb",
            "size":256,
            "page":page - 1,
            "cue":slot - 1,
            "time":time_ms,
            "backcolor":"$000000"
        }),
    )?;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(3) {
        match ws.read() {
            Ok(Message::Binary(data)) => {
                let bytes = data.as_ref();
                if bytes.len() < 48
                    || u32::from_le_bytes(bytes[0..4].try_into().unwrap()) != 0x1776_6554
                    || u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize != bytes.len()
                    || &bytes[40..48] != b"\x89PNG\r\n\x1a\n"
                {
                    continue;
                }
                let id = u32::from_le_bytes(bytes[32..36].try_into().unwrap());
                if id & 0xffff == page - 1 && id >> 16 == slot - 1 {
                    return Ok(encode_base64(&bytes[40..]));
                }
            }
            Ok(Message::Text(raw)) => {
                if let Ok(packet) = serde_json::from_str::<Value>(&raw) {
                    if packet["topic"] == "error" {
                        return Err(packet["text"]
                            .as_str()
                            .unwrap_or("native Cue frame error")
                            .into());
                    }
                }
            }
            Ok(Message::Ping(bytes)) => {
                ws.send(Message::Pong(bytes)).map_err(|e| e.to_string())?;
            }
            Ok(Message::Close(_)) => return Err("MoboLaser native Frame socket closed".into()),
            Err(Error::Io(e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) => {}
            Err(e) => return Err(format!("MoboLaser native Frame: {e}")),
            _ => {}
        }
    }
    Err("BEYOND did not return the requested Cue frame".into())
}

/// Light snapshot of every Cue grid page: page name + per cell (name, empty).
/// Used to prove a native Cue import touched only its target cell.
pub type PageSnapshot = Vec<(String, Vec<(String, bool)>)>;

pub fn snapshot_pages(host: &str) -> Result<PageSnapshot, String> {
    let mut ws = connect_native(host)?;
    request(&mut ws, json!({"Cmd":"wsinfo"}))?;
    let started = Instant::now();
    let mut count: Option<usize> = None;
    let mut out: Vec<Option<(String, Vec<(String, bool)>)>> = Vec::new();
    while started.elapsed() < Duration::from_secs(20) {
        let raw = match ws.read() {
            Ok(Message::Text(raw)) => raw,
            Ok(_) => continue,
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(e) => return Err(format!("BEYOND page snapshot: {e}")),
        };
        let Ok(packet) = serde_json::from_str::<Value>(&raw) else { continue };
        if packet["topic"] != "cmd" { continue; }
        let info = &packet["info"];
        if count.is_none() {
            if let Some(all) = info["allPages"].as_array() {
                count = Some(all.len());
                out = vec![None; all.len()];
                for i in 0..all.len() {
                    request(&mut ws, json!({"Cmd":"pageinfo","index":i}))?;
                }
                continue;
            }
        }
        if let (Some(idx), Some(cues)) = (info["info"]["pageIndex"].as_u64(), info["cue"].as_array()) {
            let idx = idx as usize;
            if idx < out.len() {
                let name = info["info"]["pageName"].as_str().unwrap_or("").to_owned();
                let cells = cues.iter().map(|c| (
                    c["name"].as_str().unwrap_or("").to_owned(),
                    c["empty"].as_bool().unwrap_or(false),
                )).collect();
                out[idx] = Some((name, cells));
            }
            if count.is_some() && out.iter().all(Option::is_some) {
                return Ok(out.into_iter().map(Option::unwrap).collect());
            }
        }
    }
    Err("BEYOND page snapshot timed out".into())
}
