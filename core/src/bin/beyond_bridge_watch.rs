//! Ties the Studio bridge to BEYOND's lifetime.
//! Runs hidden in the user's desktop session (started at logon). When BEYOND.exe
//! appears it starts beyond_studio_bridge.exe from the same folder; when BEYOND
//! exits it stops the bridge. If the bridge dies while BEYOND runs, it is restarted.
//! WATCH_IMAGE overrides the watched image name (used for testing).
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::fs::OpenOptions;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn count_image(image: &str) -> usize {
    let filter = format!("IMAGENAME eq {image}");
    let out = hidden(Command::new("tasklist").args(["/FI", &filter, "/NH", "/FO", "CSV"])).output();
    let needle = format!("\"{}\"", image.to_ascii_lowercase());
    out.map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().matches(&needle).count())
        .unwrap_or(0)
}

fn log_line(dir: &Path, msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join("watch.log")) {
        let _ = writeln!(f, "{msg}");
    }
}

fn spawn_bridge(dir: &Path) -> Option<Child> {
    let out = OpenOptions::new().create(true).append(true).open(dir.join("bridge.out.log")).ok()?;
    let err = OpenOptions::new().create(true).append(true).open(dir.join("bridge.err.log")).ok()?;
    hidden(Command::new(dir.join("beyond_studio_bridge.exe")).current_dir(dir).stdin(Stdio::null()).stdout(out).stderr(err))
        .spawn()
        .ok()
}

fn stop(child: &mut Option<Child>) {
    if let Some(mut c) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn main() {
    let exe = std::env::current_exe().expect("current exe");
    let dir = exe.parent().expect("exe folder").to_path_buf();
    // Single instance: another watcher already running -> leave.
    let me = exe.file_name().and_then(|n| n.to_str()).unwrap_or("beyond_bridge_watch.exe").to_string();
    if count_image(&me) > 1 {
        return;
    }
    let image = std::env::var("WATCH_IMAGE").unwrap_or_else(|_| "BEYOND.exe".into());
    log_line(&dir, &format!("watch start, image={image}"));
    let mut child: Option<Child> = None;
    let mut seen = 0u32;
    loop {
        if let Some(c) = child.as_mut() {
            if let Ok(Some(status)) = c.try_wait() {
                log_line(&dir, &format!("bridge exited: {status}"));
                child = None;
            }
        }
        if count_image(&image) > 0 {
            seen = seen.saturating_add(1);
            // Give BEYOND a moment to create its windows before the bridge attaches.
            if child.is_none() && seen >= 2 {
                child = spawn_bridge(&dir);
                log_line(&dir, if child.is_some() { "BEYOND up -> bridge started" } else { "bridge start FAILED" });
            }
        } else {
            seen = 0;
            if child.is_some() {
                stop(&mut child);
                log_line(&dir, "BEYOND gone -> bridge stopped");
            }
        }
        thread::sleep(Duration::from_secs(2));
    }
}
