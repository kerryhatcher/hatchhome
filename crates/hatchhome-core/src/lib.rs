use serde::{Deserialize, Serialize};
use std::{env, path::PathBuf};

/// Prefer the packaged service's socket when it is available.
#[must_use]
pub fn client_socket() -> PathBuf {
    if let Some(runtime) = env::var_os("XDG_RUNTIME_DIR") {
        let path = PathBuf::from(runtime).join("hatchhome/controller.sock");
        if env::var_os("FLATPAK_ID").is_some() || path.exists() {
            return path;
        }
    }
    PathBuf::from("/tmp/hatchhome.sock")
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Request {
    Status,
    Devices,
    Set {
        target: String,
        on: Option<bool>,
        brightness: Option<u8>,
        color: Option<String>,
    },
    Pair {
        seconds: u8,
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    pub data: serde_json::Value,
}

impl Response {
    pub fn error(message: impl std::fmt::Display) -> Self {
        Self {
            ok: false,
            data: serde_json::json!({"error": message.to_string()}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Request, Response};

    #[test]
    fn request_protocol_round_trip() {
        let request = Request::Set {
            target: "Office Main".to_owned(),
            on: Some(true),
            brightness: Some(100),
            color: Some("white".to_owned()),
        };
        let json = serde_json::to_string(&request).unwrap();
        let decoded: Request = serde_json::from_str(&json).unwrap();
        assert!(
            matches!(decoded, Request::Set { target, brightness: Some(100), .. } if target == "Office Main")
        );
    }

    #[test]
    fn error_response_round_trip() {
        let json = serde_json::to_string(&Response::error("offline")).unwrap();
        let decoded: Response = serde_json::from_str(&json).unwrap();
        assert!(!decoded.ok);
        assert_eq!(decoded.data["error"], "offline");
    }
}
