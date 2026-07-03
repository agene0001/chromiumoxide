use std::borrow::Cow;
use std::fmt;
use std::fmt::Debug;
use std::ops::Deref;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

pub type MethodId = Cow<'static, str>;

/// A Request sent by the client, identified by the `id`
#[derive(Serialize, Debug)]
pub struct MethodCall {
    /// Identifier for this method call
    ///
    /// [`MethodCall`] id's must be unique for every session
    pub id: CallId,
    /// The method identifier
    pub method: MethodId,
    /// The CDP session id of any
    #[serde(rename = "sessionId", skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The already serialized payload of the request
    ///
    /// Storing the params as [`RawValue`] means serializing the whole call to
    /// the wire format is a plain copy of this buffer instead of the walk of
    /// an intermediate `serde_json::Value` tree
    pub params: Box<RawValue>,
}

/// Identifier for a request send to the chromium server
///
/// All requests (`MethodCall`) must contain a unique identifier.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CallId(usize);

impl fmt::Display for CallId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CallId({})", self.0)
    }
}

impl CallId {
    /// Create a new id
    pub fn new(id: usize) -> Self {
        CallId(id)
    }
}

/// Trait that all the request types have to implement.
pub trait Command: serde::ser::Serialize + Method {
    /// The type of the response this request triggers on the chromium server
    type Response: serde::de::DeserializeOwned + fmt::Debug;

    /// deserialize the response from json
    fn response_from_value(response: serde_json::Value) -> serde_json::Result<Self::Response> {
        serde_json::from_value(response)
    }

    /// deserialize the response directly from the raw json payload, without
    /// an intermediate `serde_json::Value`
    fn response_from_raw(response: &RawValue) -> serde_json::Result<Self::Response> {
        serde_json::from_str(response.get())
    }
}

/// A generic, successful,  response of a request where the `result` has been
/// serialized into the `Command::Response` type.
pub struct CommandResponse<T>
where
    T: fmt::Debug,
{
    pub id: CallId,
    pub result: T,
    pub method: MethodId,
}

/// Represents the successfully deserialization of an incoming response.
///
/// A response can either contain the result (`Command::Response`) are an error
/// `Error`.
pub type CommandResult<T> = Result<CommandResponse<T>, Error>;

impl<T: fmt::Debug> Deref for CommandResponse<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.result
    }
}

/// A received `Event` from the websocket where the `params` is deserialized as
/// json
#[derive(Deserialize, Debug, PartialEq, Eq, Clone)]
pub struct CdpJsonEventMessage {
    /// Name of the method
    pub method: MethodId,
    /// The session this event is meant for.
    pub session_id: Option<String>,
    /// Json payload of the event
    pub params: serde_json::Value,
}

impl Method for CdpJsonEventMessage {
    fn identifier(&self) -> MethodId {
        self.method.clone()
    }
}

impl EventMessage for CdpJsonEventMessage {
    fn session_id(&self) -> Option<&str> {
        self.params.get("sessionId").and_then(|x| x.as_str())
    }
}

/// A trait that mark
pub trait EventMessage: Method + DeserializeOwned + Debug {
    /// The identifier of the session this event was meant for.
    fn session_id(&self) -> Option<&str>;
}

/// `Method`s are message types that contain the field `method =
/// Self::identifier()` in their json body.
pub trait Method {
    /// The whole string identifier for this method like: `DOM.removeNode`
    fn identifier(&self) -> MethodId;

    /// The name of the domain this method belongs to: `DOM`
    fn domain_name(&self) -> MethodId {
        self.split().0
    }

    /// The standalone identifier of the method inside the domain: `removeNode`
    fn method_name(&self) -> MethodId {
        self.split().1
    }

    /// Tuple of (`domain_name`, `method_name`) : (`DOM`, `removeNode`)
    fn split(&self) -> (MethodId, MethodId) {
        match self.identifier() {
            Cow::Borrowed(id) => {
                let mut iter = id.split('.');
                (iter.next().unwrap().into(), iter.next().unwrap().into())
            }
            Cow::Owned(id) => {
                let mut iter = id.split('.');
                (
                    Cow::Owned(iter.next().unwrap().into()),
                    Cow::Owned(iter.next().unwrap().into()),
                )
            }
        }
    }
}

/// A trait that identifies a method on type level
pub trait MethodType {
    /// The identifier for this event's `method` field
    fn method_id() -> MethodId
    where
        Self: Sized;
}

/// A Wrapper for json serialized requests
#[derive(Deserialize, Debug, Clone)]
pub struct Request {
    /// The identifier for the type of this request.
    pub method: MethodId,
    /// The session this request targets
    #[serde(rename = "sessionId", skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The serialized `Command` payload
    pub params: Box<RawValue>,
}

impl Request {
    pub fn new(method: MethodId, params: Box<RawValue>) -> Self {
        Self {
            method,
            params,
            session_id: None,
        }
    }

    pub fn with_session(
        method: MethodId,
        params: Box<RawValue>,
        session_id: impl Into<String>,
    ) -> Self {
        Self {
            method,
            params,
            session_id: Some(session_id.into()),
        }
    }
}

/// A response to a [`MethodCall`] from the chromium instance
#[derive(Debug, Clone)]
pub struct Response {
    /// Numeric identifier for the exact request
    pub id: CallId,
    /// The raw json payload of the response, deserialized into the concrete
    /// response type by the caller that knows the expected shape
    pub result: Option<Box<RawValue>>,
    /// The Reason why the [`MethodCall`] failed.
    pub error: Option<Error>,
}

/// An incoming message read from the web socket can either be a response to a
/// previously submitted `Request`, identified by an identifier `id`, or an
/// `Event` emitted by the server.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum Message<T = CdpJsonEventMessage> {
    /// A response for a request
    Response(Response),
    /// An emitted event from the server
    Event(T),
}

// A hand-written `Deserialize` impl instead of `#[serde(untagged)]`: untagged
// enums buffer the whole message into an intermediate tree and then try each
// variant against that buffer, which effectively parses every incoming
// message twice (and events, the common case, additionally pay for a failed
// `Response` attempt first). This impl streams instead: it dispatches on the
// first discriminating key - `id` means response, `method` means event -
// buffering only the (in practice zero) keys seen before the discriminant.
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Message<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::de::Deserializer<'de>,
    {
        use serde::de::{
            DeserializeSeed, Error as DeError, IgnoredAny, IntoDeserializer, MapAccess, Visitor,
        };
        use std::marker::PhantomData;

        /// The keys a message is discriminated by
        enum DiscriminantField {
            /// `id`, only present in responses
            Id,
            /// `method`, only present in events
            Method,
            /// anything else
            Other(String),
        }

        impl<'de> Deserialize<'de> for DiscriminantField {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: serde::de::Deserializer<'de>,
            {
                struct FieldVisitor;
                impl Visitor<'_> for FieldVisitor {
                    type Value = DiscriminantField;

                    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                        formatter.write_str("a message field identifier")
                    }

                    fn visit_str<E: DeError>(self, value: &str) -> Result<Self::Value, E> {
                        Ok(match value {
                            "id" => DiscriminantField::Id,
                            "method" => DiscriminantField::Method,
                            other => DiscriminantField::Other(other.to_string()),
                        })
                    }
                }
                deserializer.deserialize_identifier(FieldVisitor)
            }
        }

        /// Replays the map entries buffered before the discriminant was found
        /// (usually none), then the `method` key whose value is still in the
        /// live map, then hands through to the remaining live entries.
        struct PrefixedMapAccess<A> {
            prefix: std::vec::IntoIter<(String, serde_json::Value)>,
            /// the buffered value for a key that was already served
            current_value: Option<serde_json::Value>,
            /// serve this key next, with its value read from `inner`
            live_key: Option<&'static str>,
            inner: A,
        }

        impl<'de, A: MapAccess<'de>> MapAccess<'de> for PrefixedMapAccess<A> {
            type Error = A::Error;

            fn next_key_seed<K>(&mut self, seed: K) -> Result<Option<K::Value>, Self::Error>
            where
                K: DeserializeSeed<'de>,
            {
                if let Some((key, value)) = self.prefix.next() {
                    self.current_value = Some(value);
                    return seed.deserialize(key.into_deserializer()).map(Some);
                }
                if let Some(key) = self.live_key.take() {
                    return seed.deserialize(key.into_deserializer()).map(Some);
                }
                self.inner.next_key_seed(seed)
            }

            fn next_value_seed<V>(&mut self, seed: V) -> Result<V::Value, Self::Error>
            where
                V: DeserializeSeed<'de>,
            {
                if let Some(value) = self.current_value.take() {
                    return seed.deserialize(value).map_err(DeError::custom);
                }
                self.inner.next_value_seed(seed)
            }
        }

        struct MessageVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for MessageVisitor<T> {
            type Value = Message<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a CDP response or event object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut prefix: Vec<(String, serde_json::Value)> = Vec::new();
                loop {
                    match map.next_key::<DiscriminantField>()? {
                        Some(DiscriminantField::Id) => {
                            // a response: read the remaining fields in place
                            let mut id: CallId = map.next_value()?;
                            let mut result: Option<Box<RawValue>> = None;
                            let mut error: Option<Error> = None;
                            for (key, value) in prefix {
                                match key.as_str() {
                                    "result" => {
                                        result = Some(
                                            serde_json::value::to_raw_value(&value)
                                                .map_err(DeError::custom)?,
                                        )
                                    }
                                    "error" => {
                                        error = Some(
                                            serde_json::from_value(value)
                                                .map_err(DeError::custom)?,
                                        )
                                    }
                                    _ => {}
                                }
                            }
                            while let Some(key) = map.next_key::<DiscriminantField>()? {
                                match key {
                                    DiscriminantField::Id => id = map.next_value()?,
                                    DiscriminantField::Other(other) => match other.as_str() {
                                        "result" => result = Some(map.next_value()?),
                                        "error" => error = Some(map.next_value()?),
                                        _ => {
                                            map.next_value::<IgnoredAny>()?;
                                        }
                                    },
                                    DiscriminantField::Method => {
                                        map.next_value::<IgnoredAny>()?;
                                    }
                                }
                            }
                            return Ok(Message::Response(Response { id, result, error }));
                        }
                        Some(DiscriminantField::Method) => {
                            // an event: replay any buffered entries and the
                            // `method` key into the event's own deserializer
                            let event = T::deserialize(
                                serde::de::value::MapAccessDeserializer::new(PrefixedMapAccess {
                                    prefix: prefix.into_iter(),
                                    current_value: None,
                                    live_key: Some("method"),
                                    inner: map,
                                }),
                            )?;
                            return Ok(Message::Event(event));
                        }
                        Some(DiscriminantField::Other(key)) => {
                            // not discriminating; buffer it until we know
                            // which variant this message is
                            prefix.push((key, map.next_value()?));
                        }
                        None => {
                            return Err(DeError::custom(
                                "message contains neither an `id` nor a `method` field",
                            ));
                        }
                    }
                }
            }
        }

        deserializer.deserialize_map(MessageVisitor(PhantomData))
    }
}

/// A response can either contain the `Command::Response` type in the `result`
/// field of the payload or an `Error` in the `error` field if the request
/// resulted in an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseError {
    pub id: CallId,
    /// Error code
    pub code: usize,
    /// Error Message
    pub message: String,
}

/// Represents the error type emitted by the chromium server for failed
/// requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Error {
    /// Error code
    pub code: i64,
    /// Error Message
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Error {}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

/// Represents a binary type as defined in the CDP protocol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binary(String);

impl AsRef<str> for Binary {
    fn as_ref(&self) -> &str {
        self.0.as_str()
    }
}

impl AsRef<[u8]> for Binary {
    fn as_ref(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl From<Binary> for String {
    fn from(b: Binary) -> String {
        b.0
    }
}

impl From<String> for Binary {
    fn from(expr: String) -> Self {
        Self(expr)
    }
}

/// Options that control how a click action is performed.
#[derive(Clone, Debug)]
pub struct ClickOptions {
    /// Number of times the click action should be executed.
    ///
    /// A value of `1` represents a single click.
    pub click_count: i64,
}

impl Default for ClickOptions {
    /// Creates a [`ClickOptions`] instance with default values.
    ///
    /// Default values:
    /// - `click_count`: `1`
    fn default() -> Self {
        Self { click_count: 1 }
    }
}

impl ClickOptions {
    /// Creates a new [`ClickOptions`] using default values.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a builder for constructing [`ClickOptions`].
    pub fn builder() -> ClickOptionsBuilder {
        ClickOptionsBuilder::default()
    }
}

/// Builder for [`ClickOptions`].
#[derive(Clone, Debug)]
pub struct ClickOptionsBuilder {
    click_count: i64,
}

impl Default for ClickOptionsBuilder {
    /// Creates a [`ClickOptionsBuilder`] with default values.
    ///
    /// Default values:
    /// - `click_count`: `1`
    fn default() -> Self {
        Self { click_count: 1 }
    }
}

impl ClickOptionsBuilder {
    /// Creates a new [`ClickOptionsBuilder`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets how many times the click action should be executed.
    pub fn click_count(mut self, count: impl Into<i64>) -> Self {
        self.click_count = count.into();
        self
    }

    /// Builds the [`ClickOptions`] instance.
    pub fn build(self) -> ClickOptions {
        ClickOptions {
            click_count: self.click_count,
        }
    }
}
