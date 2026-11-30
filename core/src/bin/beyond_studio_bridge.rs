use beyond_studio_core::{
    Backend, BeyondBackend, BeyondConfig, Capability, Command, Feature, Feedback,
};
use serde::{Deserialize, Serialize};
use std::{
    env, io,
    net::{TcpListener, TcpStream},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};
use tungstenite::{accept, Error as WsError, Message, WebSocket};

const PROTOCOL: &str = "beyond-studio/v1";

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum ClientPacket {
    Hello {
        #[serde(default)]
        client: Option<String>,
    },
    Command {
        #[serde(default)]
        request_id: Option<String>,
        command: Command,
    },
    SetObject {
        #[serde(default)]
        request_id: Option<String>,
        property: String,
        value: f32,
    },
    Subscribe {
        #[serde(default)]
        request_id: Option<String>,
        address: String,
        property: String,
    },
    ResetFeedback {
        #[serde(default)]
        request_id: Option<String>,
    },
    QueryTimecode {
        request_id: String,
    },
    QueryCue {
        request_id: String,
        page: u32,
        slot: u32,
        kind: CueQueryKind,
    },
    QueryObject {
        request_id: String,
        property: String,
    },
    Capabilities {
        #[serde(default)]
        request_id: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum CueQueryKind {
    Playing,
    Empty,
    CaptionColor,
}

#[derive(Debug, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum ServerPacket {
    Hello {
        protocol: &'static str,
        backend: String,
        beyond_host: String,
        talk: bool,
        capabilities: Vec<CapabilityItem>,
    },
    Ack {
        protocol: &'static str,
        request_id: Option<String>,
    },
    Error {
        protocol: &'static str,
        request_id: Option<String>,
        error: String,
    },
    Feedback {
        protocol: &'static str,
        items: Vec<Feedback>,
    },
    Capabilities {
        protocol: &'static str,
        request_id: Option<String>,
        capabilities: Vec<CapabilityItem>,
    },
}

#[derive(Clone, Debug, Serialize)]
struct CapabilityItem {
    feature: Feature,
    capability: Capability,
}

type SharedBackend = Arc<Mutex<BeyondBackend>>;
type Subscribers = Arc<Mutex<Vec<mpsc::Sender<String>>>>;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let beyond_host = env::var("BEYOND_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let bridge_port = env_u16("BEYOND_BRIDGE_PORT", 8766);
    let config = BeyondConfig {
        host: beyond_host.clone(),
        osc_port: env_u16("BEYOND_OSC_PORT", 8000),
        local_osc_port: env_u16("BEYOND_FEEDBACK_PORT", 9000),
        talk_tcp_port: env_u16("BEYOND_TALK_PORT", 16063),
        ..BeyondConfig::default()
    };

    let mut backend = BeyondBackend::connect(config)?;
    let talk_mode = env::var("BEYOND_TALK").unwrap_or_else(|_| "auto".into());
    let talk_enabled = if matches!(talk_mode.as_str(), "0" | "off" | "false") {
        false
    } else {
        match backend.enable_talk() {
            Ok(()) => true,
            Err(e) => {
                eprintln!(
                    "BEYOND Talk unavailable at {}:{} ({e}); OSC controls remain available",
                    beyond_host,
                    env_u16("BEYOND_TALK_PORT", 16063)
                );
                false
            }
        }
    };

    let backend = Arc::new(Mutex::new(backend));
    let subscribers: Subscribers = Arc::new(Mutex::new(Vec::new()));
    spawn_feedback_pump(backend.clone(), subscribers.clone());

    let listener = TcpListener::bind(("0.0.0.0", bridge_port))?;
    println!(
        "BEYOND Studio bridge ws://0.0.0.0:{bridge_port} -> {} (OSC {}, feedback {}, Talk {} {})",
        beyond_host,
        env_u16("BEYOND_OSC_PORT", 8000),
        env_u16("BEYOND_FEEDBACK_PORT", 9000),
        env_u16("BEYOND_TALK_PORT", 16063),
        if talk_enabled { "connected" } else { "offline" }
    );

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let backend = backend.clone();
                let subscribers = subscribers.clone();
                let host = beyond_host.clone();
                thread::spawn(move || {
                    if let Err(e) = serve_client(stream, backend, subscribers, host) {
                        eprintln!("bridge client ended: {e}");
                    }
                });
            }
            Err(e) => eprintln!("bridge accept failed: {e}"),
        }
    }
    Ok(())
}

fn serve_client(
    stream: TcpStream,
    backend: SharedBackend,
    subscribers: Subscribers,
    beyond_host: String,
) -> Result<(), Box<dyn std::error::Error>> {
    stream.set_nodelay(true)?;
    let mut ws = accept(stream)?;
    ws.get_mut()
        .set_read_timeout(Some(Duration::from_millis(40)))?;

    let (tx, rx) = mpsc::channel::<String>();
    subscribers.lock().unwrap().push(tx);
    send_packet(&mut ws, &hello_packet(&backend, beyond_host.clone()))?;

    loop {
        while let Ok(out) = rx.try_recv() {
            ws.send(Message::Text(out.into()))?;
        }

        match ws.read() {
            Ok(Message::Text(text)) => {
                if let Some(packet) = handle_packet(&text, &backend, &beyond_host) {
                    send_packet(&mut ws, &packet)?;
                }
            }
            Ok(Message::Ping(data)) => ws.send(Message::Pong(data))?,
            Ok(Message::Close(_)) => {
                let _ = ws.close(None);
                break;
            }
            Ok(_) => {}
            Err(WsError::Io(e))
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(WsError::ConnectionClosed | WsError::AlreadyClosed) => break,
            Err(e) => return Err(Box::new(e)),
        }
    }
    Ok(())
}

fn handle_packet(raw: &str, backend: &SharedBackend, beyond_host: &str) -> Option<ServerPacket> {
    let value: serde_json::Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(e) => return Some(error_packet(None, format!("invalid JSON: {e}"))),
    };

    if let Some(protocol) = value.get("protocol").and_then(|v| v.as_str()) {
        if protocol != PROTOCOL {
            let request_id = value
                .get("request_id")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned);
            return Some(error_packet(
                request_id,
                format!("unsupported protocol {protocol}"),
            ));
        }
    }

    let packet: ClientPacket = match serde_json::from_value(value) {
        Ok(p) => p,
        Err(e) => return Some(error_packet(None, format!("invalid packet: {e}"))),
    };

    match packet {
        ClientPacket::Hello { client } => {
            if let Some(client) = client {
                eprintln!("client hello: {client}");
            }
            Some(hello_packet(backend, beyond_host.to_owned()))
        }
        ClientPacket::Command {
            request_id,
            command,
        } => match backend.lock().unwrap().send(&command) {
            Ok(_) => Some(ServerPacket::Ack {
                protocol: PROTOCOL,
                request_id,
            }),
            Err(e) => Some(error_packet(request_id, format!("{e:?}"))),
        },
        ClientPacket::SetObject {
            request_id,
            property,
            value,
        } => match backend.lock().unwrap().set_object_f32(&property, value) {
            Ok(()) => Some(ServerPacket::Ack {
                protocol: PROTOCOL,
                request_id,
            }),
            Err(e) => Some(error_packet(request_id, format!("{e:?}"))),
        },
        ClientPacket::Subscribe {
            request_id,
            address,
            property,
        } => {
            match backend
                .lock()
                .unwrap()
                .register_feedback(&address, &property)
            {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id,
                }),
                Err(e) => Some(error_packet(request_id, format!("{e:?}"))),
            }
        }
        ClientPacket::ResetFeedback { request_id } => {
            match backend.lock().unwrap().reset_feedback() {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id,
                }),
                Err(e) => Some(error_packet(request_id, format!("{e:?}"))),
            }
        }
        ClientPacket::QueryTimecode { request_id } => {
            let address = query_address(&request_id);
            match backend.lock().unwrap().query_timecode(&address) {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), format!("{e:?}"))),
            }
        }
        ClientPacket::QueryCue {
            request_id,
            page,
            slot,
            kind,
        } => {
            let address = query_address(&request_id);
            let result = {
                let mut backend = backend.lock().unwrap();
                match kind {
                    CueQueryKind::Playing => backend.query_cue_playing(&address, page, slot),
                    CueQueryKind::Empty => backend.query_cue_empty(&address, page, slot),
                    CueQueryKind::CaptionColor => {
                        backend.query_cue_caption_color(&address, page, slot)
                    }
                }
            };
            match result {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), format!("{e:?}"))),
            }
        }
        ClientPacket::QueryObject {
            request_id,
            property,
        } => {
            let address = query_address(&request_id);
            match backend.lock().unwrap().query_object(&address, &property) {
                Ok(()) => Some(ServerPacket::Ack {
                    protocol: PROTOCOL,
                    request_id: Some(request_id),
                }),
                Err(e) => Some(error_packet(Some(request_id), format!("{e:?}"))),
            }
        }
        ClientPacket::Capabilities { request_id } => Some(ServerPacket::Capabilities {
            protocol: PROTOCOL,
            request_id,
            capabilities: capabilities(&backend.lock().unwrap()),
        }),
    }
}

fn spawn_feedback_pump(backend: SharedBackend, subscribers: Subscribers) {
    thread::spawn(move || loop {
        let feedback = backend
            .lock()
            .unwrap()
            .poll_osc_feedback()
            .unwrap_or_default();
        if !feedback.is_empty() {
            let payload = serde_json::to_string(&ServerPacket::Feedback {
                protocol: PROTOCOL,
                items: feedback,
            })
            .unwrap();
            subscribers
                .lock()
                .unwrap()
                .retain(|tx| tx.send(payload.clone()).is_ok());
        }
        thread::sleep(Duration::from_millis(15));
    });
}

fn hello_packet(backend: &SharedBackend, beyond_host: String) -> ServerPacket {
    let backend = backend.lock().unwrap();
    ServerPacket::Hello {
        protocol: PROTOCOL,
        backend: backend.name().to_owned(),
        beyond_host,
        talk: backend.talk_enabled(),
        capabilities: capabilities(&backend),
    }
}

fn capabilities(backend: &BeyondBackend) -> Vec<CapabilityItem> {
    const FEATURES: &[Feature] = &[
        Feature::Selection,
        Feature::Position,
        Feature::Color,
        Feature::Presets,
        Feature::Cues,
        Feature::ShapeEditor,
        Feature::FxEditor,
        Feature::ZoneGeometry,
        Feature::ZoneMesh,
        Feature::Projector,
        Feature::ColorCalibration,
        Feature::Safety,
        Feature::Bam,
        Feature::LiveMaster,
        Feature::LiveCue,
        Feature::LiveZone,
        Feature::QuickFx,
        Feature::Timeline,
        Feature::Timecode,
        Feature::Workspace,
    ];
    FEATURES
        .iter()
        .copied()
        .map(|feature| CapabilityItem {
            feature,
            capability: backend.capability(feature),
        })
        .collect()
}

fn send_packet(
    ws: &mut WebSocket<TcpStream>,
    packet: &ServerPacket,
) -> Result<(), Box<dyn std::error::Error>> {
    ws.send(Message::Text(serde_json::to_string(packet)?.into()))?;
    Ok(())
}

fn error_packet(request_id: Option<String>, error: String) -> ServerPacket {
    ServerPacket::Error {
        protocol: PROTOCOL,
        request_id,
        error,
    }
}

fn query_address(request_id: &str) -> String {
    let safe: String = request_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(96)
        .collect();
    format!("/beyond-studio/query/{safe}")
}

fn env_u16(name: &str, default: u16) -> u16 {
    env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
