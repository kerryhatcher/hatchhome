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

/// A request plus optional trace context, as sent over the socket.
///
/// The request fields stay at the top level and `traceparent` is optional in
/// both directions, so old and new clients and services keep working together.
#[derive(Debug, Serialize, Deserialize)]
pub struct Envelope {
    #[serde(flatten)]
    pub request: Request,
    /// W3C trace context of the caller's span.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traceparent: Option<String>,
}

impl Request {
    /// A short, fixed name for telemetry attributes.
    #[must_use]
    pub fn action(&self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Devices => "devices",
            Self::Set { .. } => "set",
            Self::Pair { .. } => "pair",
        }
    }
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
    use super::{Envelope, Request, Response};

    #[test]
    fn envelope_accepts_requests_without_trace_context() {
        let envelope: Envelope = serde_json::from_str(r#"{"action":"pair","seconds":5}"#).unwrap();
        assert!(matches!(envelope.request, Request::Pair { seconds: 5 }));
        assert!(envelope.traceparent.is_none());
    }

    #[test]
    fn envelope_stays_readable_by_an_older_service() {
        let json = serde_json::to_string(&Envelope {
            request: Request::Status,
            traceparent: Some("00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01".into()),
        })
        .unwrap();
        // An older service parses `Request` directly and ignores the extra field.
        assert!(matches!(
            serde_json::from_str::<Request>(&json).unwrap(),
            Request::Status
        ));
    }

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
