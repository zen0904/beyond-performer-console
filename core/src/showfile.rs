use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const SHOW_FORMAT: &str = "zen-laser-show";
pub const SHOW_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowFile {
    pub format: String,
    pub version: u32,
    pub saved_at_unix_ms: u128,
    pub state: Value,
}

impl ShowFile {
    pub fn new(state: Value) -> Self {
        Self {
            format: SHOW_FORMAT.into(),
            version: SHOW_VERSION,
            saved_at_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            state,
        }
    }

    pub fn validate(&self) -> io::Result<()> {
        if self.format != SHOW_FORMAT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("not a {SHOW_FORMAT} file"),
            ));
        }
        if self.version != SHOW_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "unsupported show version {}; supported version is {}",
                    self.version, SHOW_VERSION
                ),
            ));
        }
        Ok(())
    }
}

pub fn save_show(path: impl AsRef<Path>, state: Value) -> io::Result<ShowFile> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let show = ShowFile::new(state);
    let bytes = serde_json::to_vec_pretty(&show)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    // Same-directory temporary file keeps the final rename on one filesystem.
    let tmp = temporary_path(path);
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }

    if let Err(e) = replace_file(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }

    Ok(show)
}

pub fn load_show(path: impl AsRef<Path>) -> io::Result<ShowFile> {
    let bytes = fs::read(path)?;
    let show: ShowFile = serde_json::from_slice(&bytes)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    show.validate()?;
    Ok(show)
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|v| v.to_os_string())
        .unwrap_or_else(|| "show".into());
    name.push(format!(".{}.tmp", std::process::id()));
    path.with_file_name(name)
}

fn replace_file(tmp: &Path, path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        // std::fs::rename cannot replace an existing file on Windows.
        if path.exists() {
            fs::remove_file(path)?;
        }
    }
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "beyond-studio-show-{}-{}-{name}.zenlaser",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn show_round_trip_preserves_unknown_ui_state() {
        let path = test_path("roundtrip");
        let state = json!({
            "workspace": {"name":"Busking 01","dirty":true},
            "lasers":[{"id":1,"name":"L1"}],
            "futureField":{"cloudCanAddThisLater":[1,2,3]}
        });

        save_show(&path, state.clone()).unwrap();
        let loaded = load_show(&path).unwrap();
        assert_eq!(loaded.state, state);
        assert_eq!(loaded.format, SHOW_FORMAT);
        assert_eq!(loaded.version, SHOW_VERSION);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn save_replaces_existing_show() {
        let path = test_path("replace");
        save_show(&path, json!({"v":1})).unwrap();
        save_show(&path, json!({"v":2})).unwrap();
        assert_eq!(load_show(&path).unwrap().state, json!({"v":2}));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn rejects_foreign_format() {
        let path = test_path("foreign");
        fs::write(
            &path,
            serde_json::to_vec(&json!({
                "format":"not-ours",
                "version":1,
                "savedAtUnixMs":0,
                "state":{}
            }))
            .unwrap(),
        )
        .unwrap();

        assert_eq!(
            load_show(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let _ = fs::remove_file(path);
    }
}
