use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The failure codes Spice's edge layer produces. Apps add their own codes as plain strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeCode {
    /// Client side: the transport rejected and the probe could not tell why.
    TransportFailed,
    /// The handler failed with something other than its own `fail(code, detail)`.
    HandlerFailed,
    /// The probe says the edge does not serve the method.
    UnknownMethod,
    /// A `require` trust policy refused the sender.
    UntrustedSender,
    /// The arguments did not decode.
    InvalidArgs,
    /// TS validators only: a validator threw or returned a malformed result.
    ValidatorFailed,
}

impl EdgeCode {
    /// The wire code, e.g. `edge/invalid-args`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TransportFailed => "edge/transport-failed",
            Self::HandlerFailed => "edge/handler-failed",
            Self::UnknownMethod => "edge/unknown-method",
            Self::UntrustedSender => "edge/untrusted-sender",
            Self::InvalidArgs => "edge/invalid-args",
            Self::ValidatorFailed => "edge/validator-failed",
        }
    }
}

/// A failed call's code and human-readable detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// `edge/...` or an app code such as `notes/locked`.
    pub code: String,
    /// What went wrong, for people.
    pub detail: String,
}

impl Failure {
    /// A failure with any code.
    pub fn new(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: detail.into(),
        }
    }

    /// A failure with one of Spice's own codes.
    pub fn edge(code: EdgeCode, detail: impl Into<String>) -> Self {
        Self::new(code.as_str(), detail)
    }
}

/// `{ok: true, value} | {ok: false, failure: {code, detail}}`: what every served method replies.
#[derive(Debug, Clone, PartialEq)]
pub enum Envelope {
    /// The handler's reply value.
    Ok(Value),
    /// Why the call failed.
    Failed(Failure),
}

impl From<Envelope> for Value {
    // Built by hand so a large reply value is moved into the map, not copied by `to_value`.
    fn from(envelope: Envelope) -> Self {
        let mut map = Map::with_capacity(2);
        match envelope {
            Envelope::Ok(value) => {
                map.insert("ok".to_owned(), Value::Bool(true));
                map.insert("value".to_owned(), value);
            }
            Envelope::Failed(Failure { code, detail }) => {
                let mut failure = Map::with_capacity(2);
                failure.insert("code".to_owned(), Value::String(code));
                failure.insert("detail".to_owned(), Value::String(detail));
                map.insert("ok".to_owned(), Value::Bool(false));
                map.insert("failure".to_owned(), Value::Object(failure));
            }
        }
        Value::Object(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn envelopes_match_spice_shapes() {
        assert_eq!(
            Value::from(Envelope::Ok(Value::Null)),
            json!({"ok": true, "value": null})
        );
        assert_eq!(
            Value::from(Envelope::Failed(Failure::edge(
                EdgeCode::InvalidArgs,
                "x: args: bad"
            ))),
            json!({"ok": false, "failure": {"code": "edge/invalid-args", "detail": "x: args: bad"}})
        );
    }
}
