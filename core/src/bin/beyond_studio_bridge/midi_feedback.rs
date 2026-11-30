//! Receive BEYOND's existing BPC-OUT loopMIDI port without starting a
//! second bridge or requiring any additional Windows software.
use std::{
    mem::size_of,
    sync::{mpsc, Arc, Mutex},
    thread,
};

const MIM_DATA: u32 = 0x03c3;
const CALLBACK_FUNCTION: u32 = 0x0003_0000;
const PORT_NAME: &str = "BPC-OUT";

#[repr(C)]
#[derive(Clone, Copy)]
struct MidiInCapsW {
    manufacturer: u16,
    product: u16,
    version: u32,
    name: [u16; 32],
    support: u32,
}

#[link(name = "winmm")]
unsafe extern "system" {
    fn midiInGetNumDevs() -> u32;
    fn midiInGetDevCapsW(id: usize, caps: *mut MidiInCapsW, bytes: u32) -> u32;
    fn midiInOpen(handle: *mut usize, id: u32, callback: usize, instance: usize, flags: u32)
        -> u32;
    fn midiInStart(handle: usize) -> u32;
    fn midiInStop(handle: usize) -> u32;
    fn midiInReset(handle: usize) -> u32;
    fn midiInClose(handle: usize) -> u32;
}

unsafe extern "system" fn receive_midi(
    _handle: usize,
    message: u32,
    instance: usize,
    data: usize,
    _timestamp: usize,
) {
    if message != MIM_DATA || instance == 0 {
        return;
    }
    let status = (data & 0xff) as u8;
    if !(0x80..0xf0).contains(&status) {
        return;
    }
    // The callback only borrows this sender while the WinMM handle is open.
    let tx = unsafe { &*(instance as *const mpsc::Sender<[u8; 3]>) };
    let _ = tx.send([
        status,
        ((data >> 8) & 0x7f) as u8,
        ((data >> 16) & 0x7f) as u8,
    ]);
}

fn open_port() -> Result<usize, String> {
    let total = unsafe { midiInGetNumDevs() };
    for id in 0..total {
        let mut caps = MidiInCapsW {
            manufacturer: 0,
            product: 0,
            version: 0,
            name: [0; 32],
            support: 0,
        };
        let code =
            unsafe { midiInGetDevCapsW(id as usize, &mut caps, size_of::<MidiInCapsW>() as u32) };
        if code != 0 {
            continue;
        }
        let len = caps
            .name
            .iter()
            .position(|x| *x == 0)
            .unwrap_or(caps.name.len());
        let name = String::from_utf16_lossy(&caps.name[..len]);
        if name == PORT_NAME {
            return Ok(id as usize);
        }
    }
    Err(format!(
        "{PORT_NAME} was not found among {total} MIDI inputs"
    ))
}

pub fn spawn(subscribers: Arc<Mutex<Vec<mpsc::Sender<String>>>>) {
    thread::spawn(move || {
        let id = match open_port() {
            Ok(id) => id,
            Err(message) => {
                eprintln!("MIDI feedback: {message}");
                return;
            }
        };
        let (tx, rx) = mpsc::channel::<[u8; 3]>();
        let sender = Box::new(tx);
        let instance = (&*sender as *const mpsc::Sender<[u8; 3]>) as usize;
        let mut handle = 0usize;
        let code = unsafe {
            midiInOpen(
                &mut handle,
                id as u32,
                receive_midi as *const () as usize,
                instance,
                CALLBACK_FUNCTION,
            )
        };
        if code != 0 {
            eprintln!("MIDI feedback: opening {PORT_NAME} failed (WinMM {code})");
            return;
        }
        let code = unsafe { midiInStart(handle) };
        if code != 0 {
            eprintln!("MIDI feedback: starting {PORT_NAME} failed (WinMM {code})");
            unsafe {
                midiInReset(handle);
                midiInClose(handle);
            }
            return;
        }
        eprintln!("MIDI feedback: listening to {PORT_NAME}, index {id}");
        for midi in rx {
            let payload = serde_json::json!({
                "protocol": "beyond-studio/v1",
                "type": "midi",
                "midi": midi
            })
            .to_string();
            subscribers
                .lock()
                .unwrap()
                .retain(|client| client.send(payload.clone()).is_ok());
        }
        unsafe {
            midiInStop(handle);
            midiInReset(handle);
            midiInClose(handle);
        }
        drop(sender);
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn midi_port_name_is_existing_loopmidi_port() {
        assert_eq!(super::PORT_NAME, "BPC-OUT");
    }
}
