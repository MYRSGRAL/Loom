use super::*;

pub const UNAVAILABLE: &str = "Telegram isn't running, or AI tools are off. Open Telegram, turn on Allow AI Tools in Settings > General > Connect AI Tools, and try again.";

#[derive(Debug, PartialEq)]
pub struct Failure {
    pub code: String,
    pub message: String,
}

impl Failure {
    pub fn new(code: &str, message: &str) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
    pub fn unavailable() -> Self {
        Self::new("unavailable", UNAVAILABLE)
    }
}

pub trait Transport {
    fn exchange(&mut self, request: Request<'_>) -> Result<Value, Failure>;
}

pub struct Request<'a> {
    pub method: &'a str,
    pub fields: &'a Parameters,
    pub token: Option<&'a str>,
}

impl Request<'_> {
    pub fn timeout_seconds(&self) -> u64 {
        if matches!(self.method, "pair" | "open_folder") {
            120
        } else {
            60
        }
    }
    pub fn frame(&self, id: &str) -> Result<Vec<u8>, Failure> {
        let params = Record::from_pairs(
            self.fields
                .iter()
                .map(|(k, v)| (k.as_str().into(), Value::string(v))),
        );
        let mut request = object([
            ("v", Value::Int(1)),
            ("id", Value::string(id)),
            ("method", Value::string(self.method)),
            ("params", Value::Record(params)),
        ]);
        if let Some(token) = self.token
            && let Value::Record(r) = &mut request
        {
            r.set("token", Value::string(token));
        }
        let mut bytes = encode(&request).into_bytes();
        if bytes.len() > FRAME_LIMIT {
            return Err(Failure::new("too_large", "Frame exceeds 8 MiB."));
        }
        bytes.push(b'\n');
        Ok(bytes)
    }
}

pub fn reply(id: &str, frame: &[u8]) -> Result<Value, Failure> {
    let bytes = frame.strip_suffix(b"\n").unwrap_or(frame);
    if bytes.len() > FRAME_LIMIT {
        return Err(Failure::new("too_large", "Frame exceeds 8 MiB."));
    }
    if bytes.contains(&b'\n') {
        return Err(Failure::new(
            "invalid_frame",
            "Send one request per connection.",
        ));
    }
    let value = json::read(bytes, 1 << 20, 64, false).ok_or_else(Failure::unavailable)?;
    let same = value.string("id") == Some(id);
    if value.integer("v") != Some(1)
        || !value.contains("id")
        || (!same && !matches!(value.field("id"), Value::Null))
    {
        return Err(Failure::unavailable());
    }
    let error = value.field("error");
    if arguments::string_map(error) {
        return Err(Failure::new(
            error.string("code").unwrap_or("error"),
            error.string("message").unwrap_or("Bridge request failed."),
        ));
    }
    if !same || !matches!(value.field("ok"), Value::Bool(true)) || !value.contains("result") {
        return Err(Failure::unavailable());
    }
    Ok(value.field("result").clone())
}

pub struct Client<T> {
    transport: T,
    tokens: Parameters,
    paused: bool,
}

impl<T: Transport> Client<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            tokens: Parameters::new(),
            paused: false,
        }
    }
    pub fn call(&mut self, name: &str, method: &str, fields: &Parameters) -> Result<Value, String> {
        if let Some(token) = self.tokens.get(name) {
            match self.transport.exchange(Request {
                method,
                fields,
                token: Some(token),
            }) {
                Err(e) if e.code == "unauthorized" && !self.paused => {
                    self.tokens.remove(name);
                }
                result => return result.map_err(|e| e.message),
            }
        }
        if self.paused {
            return Err(format!("Run loom dev pair --name \"{name}\" first."));
        }
        if !arguments::client_name(name) {
            return Err("Invalid arguments for pair.".into());
        }
        let pair = Parameters::from([("name".to_owned(), name.to_owned())]);
        let value = self
            .transport
            .exchange(Request {
                method: "pair",
                fields: &pair,
                token: None,
            })
            .map_err(|e| {
                if matches!(e.code.as_str(), "denied" | "timeout" | "cooldown") {
                    self.paused = true;
                    format!("{} Run loom dev pair --name \"{name}\".", e.message)
                } else {
                    e.message
                }
            })?;
        let Some(token) = value.string("token").filter(|s| {
            s.len() == 44
                && loom_wire_bytes::decode_base64(s.as_bytes()).is_some_and(|b| b.len() == 32)
                && arguments::string_map(&value)
        }) else {
            return Err("The pairing response contains no valid token.".into());
        };
        self.tokens.insert(name.into(), token.into());
        self.transport
            .exchange(Request {
                method,
                fields,
                token: Some(token),
            })
            .map_err(|e| e.message)
    }
}
