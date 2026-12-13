use std::{
    fmt,
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    sync::Arc,
};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{DeserializeOwned, IgnoredAny, MapAccess, Visitor},
};
use serde_json::Value;

use crate::envelope::{EdgeCode, Envelope, Failure};

/// Who sent a call: an opaque id the transport assigns (under Tauri, the webview label).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SenderId(Arc<str>);

impl SenderId {
    /// Wraps a transport's sender id.
    pub fn new(id: impl Into<Arc<str>>) -> Self {
        Self(id.into())
    }

    /// The id as a string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SenderId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a handler learns about its call besides the arguments.
#[derive(Debug, Clone)]
pub struct Call {
    /// Who sent it.
    pub sender: SenderId,
}

/// Who may call a method, as in `@usespice/rpc`: anyone (with the reason written down), or senders that pass
/// `test`. A refused call replies `edge/untrusted-sender` with `denial`; its arguments are never decoded and
/// its handler never runs. A `test` that panics refuses: trust fails closed.
#[derive(Clone)]
pub enum Trust {
    /// Anyone may call.
    Open {
        /// Why that is safe, for readers of the code.
        why: &'static str,
    },
    /// Only senders that pass `test` may call.
    Require {
        /// Admits a sender.
        test: Arc<dyn Fn(&SenderId) -> bool + Send + Sync>,
        /// The detail a refused sender gets.
        denial: &'static str,
    },
}

impl Trust {
    /// [`Trust::Open`].
    pub fn open(why: &'static str) -> Self {
        Self::Open { why }
    }

    /// [`Trust::Require`].
    pub fn require(
        test: impl Fn(&SenderId) -> bool + Send + Sync + 'static,
        denial: &'static str,
    ) -> Self {
        Self::Require {
            test: Arc::new(test),
            denial,
        }
    }

    /// The denial for `sender`, or `None` when it may call.
    pub(crate) fn denial(&self, sender: &SenderId) -> Option<&'static str> {
        match self {
            Self::Open { .. } => None,
            Self::Require { test, denial } => {
                let admitted = catch_unwind(AssertUnwindSafe(|| test(sender))).unwrap_or(false);
                (!admitted).then_some(*denial)
            }
        }
    }
}

impl fmt::Debug for Trust {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open { why } => f.debug_struct("Open").field("why", why).finish(),
            Self::Require { denial, .. } => {
                f.debug_struct("Require").field("denial", denial).finish()
            }
        }
    }
}

/// How a handler fails.
#[derive(Debug, thiserror::Error)]
pub enum EdgeError {
    /// `@usespice/rpc`'s `fail(code, detail)`: the client gets exactly this code and detail.
    #[error("{code}: {detail}")]
    Fail {
        /// The failure code, e.g. `notes/locked`.
        code: String,
        /// What went wrong.
        detail: String,
    },
    /// Anything else. The client gets `edge/handler-failed` with the error chain as detail.
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl EdgeError {
    /// [`EdgeError::Fail`].
    pub fn fail(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::Fail {
            code: code.into(),
            detail: detail.into(),
        }
    }
}

/// The arguments of a method without any: an object (extra fields dropped). Anything else is
/// `edge/invalid-args`, as `@usespice/rpc` validates `.noArgs` as an empty object.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct NoArgs {}

impl<'de> Deserialize<'de> for NoArgs {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectOnly;

        impl<'de> Visitor<'de> for ObjectOnly {
            type Value = NoArgs;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<NoArgs, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(NoArgs {})
            }
        }

        deserializer.deserialize_map(ObjectOnly)
    }
}

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;
pub(crate) type Run = Arc<dyn Fn(Value, Call) -> BoxFuture<Envelope> + Send + Sync>;

pub(crate) struct Method {
    pub(crate) name: &'static str,
    pub(crate) trust: Trust,
    pub(crate) run: Run,
}

/// The served side of one edge: its name and methods. Events need no declaration here; their payload types
/// implement [`crate::Event`].
///
/// ```
/// use spice_edge::{Edge, EdgeError, NoArgs, Trust};
///
/// let notes = Edge::new("notes", Trust::open("only this app's windows reach the core"))
///     .method("count", |_: NoArgs, _call| async { Ok::<_, EdgeError>(3) });
/// ```
pub struct Edge {
    pub(crate) name: &'static str,
    pub(crate) trust: Trust,
    pub(crate) methods: Vec<Method>,
}

impl Edge {
    /// An edge whose methods use `trust` unless they say otherwise ([`Edge::guarded`]).
    pub fn new(name: &'static str, trust: Trust) -> Self {
        Self {
            name,
            trust,
            methods: Vec::new(),
        }
    }

    /// Serves `name` with `handler`, under the edge's trust policy. Arguments are decoded into `A` with serde
    /// (undeclared fields dropped); a decode error replies `edge/invalid-args` with
    /// `<method>: args<path>: <issue>`.
    pub fn method<A, R, F, Fut>(self, name: &'static str, handler: F) -> Self
    where
        A: DeserializeOwned + Send + 'static,
        R: Serialize + 'static,
        F: Fn(A, Call) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, EdgeError>> + Send + 'static,
    {
        let trust = self.trust.clone();
        self.guarded(name, trust, handler)
    }

    /// Like [`Edge::method`], with its own trust policy.
    pub fn guarded<A, R, F, Fut>(mut self, name: &'static str, trust: Trust, handler: F) -> Self
    where
        A: DeserializeOwned + Send + 'static,
        R: Serialize + 'static,
        F: Fn(A, Call) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, EdgeError>> + Send + 'static,
    {
        let handler = Arc::new(handler);
        let run: Run = Arc::new(move |payload, call| {
            let handler = Arc::clone(&handler);
            Box::pin(async move {
                let args = match decode::<A>(name, payload) {
                    Ok(args) => args,
                    Err(failure) => return Envelope::Failed(failure),
                };
                match handler(args, call).await {
                    Ok(reply) => match serde_json::to_value(reply) {
                        Ok(value) => Envelope::Ok(value),
                        Err(error) => Envelope::Failed(Failure::edge(
                            EdgeCode::HandlerFailed,
                            format!("{name}: the reply did not serialize: {error}"),
                        )),
                    },
                    Err(EdgeError::Fail { code, detail }) => {
                        Envelope::Failed(Failure { code, detail })
                    }
                    Err(EdgeError::Internal(error)) => Envelope::Failed(Failure::edge(
                        EdgeCode::HandlerFailed,
                        format!("{error:#}"),
                    )),
                }
            })
        });
        self.methods.push(Method { name, trust, run });
        self
    }
}

// The path is written like `@usespice/rpc` writes it: `.field` and `[index]`.
fn decode<A: DeserializeOwned>(method: &str, payload: Value) -> Result<A, Failure> {
    serde_path_to_error::deserialize(payload).map_err(|error| {
        let path = if error.path().iter().next().is_none() {
            String::new()
        } else {
            format!(".{}", error.path())
        };
        Failure::edge(
            EdgeCode::InvalidArgs,
            format!("{method}: args{path}: {}", error.into_inner()),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Deserialize)]
    struct Nested {
        #[allow(dead_code)]
        items: Vec<u32>,
    }

    #[test]
    fn invalid_args_name_the_method_and_path() {
        let failure = decode::<Nested>("rows", json!({"items": [1, "two"]})).err();
        assert_eq!(
            failure,
            Some(Failure::edge(
                EdgeCode::InvalidArgs,
                "rows: args.items[1]: invalid type: string \"two\", expected u32"
            ))
        );
    }

    #[test]
    fn no_args_accepts_any_object_and_nothing_else() {
        assert!(decode::<NoArgs>("ping", json!({})).is_ok());
        assert!(decode::<NoArgs>("ping", json!({"extra": 1})).is_ok());
        for bad in [json!(null), json!([]), json!("x")] {
            assert!(decode::<NoArgs>("ping", bad).is_err());
        }
    }

    #[test]
    #[allow(clippy::panic)]
    fn a_panicking_trust_test_refuses() {
        let trust = Trust::require(|_| panic!("broken policy"), "no");
        assert_eq!(trust.denial(&SenderId::new("main")), Some("no"));
    }
}
