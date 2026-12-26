mod arguments;
use crate::{
    Record, Value, json,
    protocol::{Fields, encode, object},
};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Write},
};

pub type Parameters = BTreeMap<String, String>;
pub const FRAME_LIMIT: usize = 8 << 20;
type Error = (i64, String);

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.field(key).as_list().unwrap_or_default()
}

fn schema(data: &Value, name: &str, description: &Value) -> Value {
    let args = data.field("arguments").field(name);
    let fields = data.field("fields");
    let mut props = Record::empty();
    for key in list(args, "required")
        .iter()
        .chain(list(args, "optional"))
        .filter_map(Value::as_str)
    {
        let field = match (name, key) {
            ("task", "variants") => "candidates",
            ("ast", "edits") => "ast",
            _ => key,
        };
        let value = if name.starts_with("skin_") && key == "source" {
            object([
                ("type", Value::string("string")),
                (
                    "description",
                    Value::string(if name == "skin_import" {
                        "UTF-8 .tgskin JSON"
                    } else {
                        "Complete Loom source or an empty string to remove."
                    }),
                ),
            ])
        } else if fields.contains(field) {
            fields.field(field).clone()
        } else {
            object([("type", Value::string("string"))])
        };
        props.set(key, value);
    }
    let mut input = object([
        ("type", Value::string("object")),
        ("properties", Value::Record(props)),
        ("required", args.field("required").clone()),
        ("additionalProperties", Value::Bool(false)),
    ]);
    let alternatives = match name {
        "write_file" => Some(["text", "base64"]),
        "skin_import" => Some(["source", "files"]),
        _ => None,
    };
    if let Some(fields) = alternatives
        && let Value::Record(r) = &mut input
    {
        r.set(
            "oneOf",
            Value::list(
                fields
                    .map(|k| object([("required", Value::list(vec![Value::string(k)]))]))
                    .into(),
            ),
        );
    }
    object([
        ("name", Value::string(&format!("loom_{name}"))),
        ("description", description.clone()),
        ("inputSchema", input),
    ])
}

fn text(s: &str) -> Value {
    object([("type", Value::string("text")), ("text", Value::string(s))])
}

fn image(bytes: &str) -> Value {
    object([
        ("type", Value::string("image")),
        ("mimeType", Value::string("image/png")),
        ("data", Value::string(bytes)),
    ])
}

fn content(method: &str, output: Result<Value, String>) -> Value {
    let mut value = match output {
        Ok(v) => v,
        Err(e) => {
            return object([
                ("isError", Value::Bool(true)),
                ("content", Value::list(vec![text(&e)])),
            ]);
        }
    };
    let items = if method == "screenshot"
        && arguments::string_map(&value)
        && let Some(bytes) = value.string("base64")
    {
        vec![image(bytes)]
    } else if matches!(method, "previews" | "design_review" | "skin_screenshot")
        && let Value::Record(r) = &mut value
    {
        let images = r.get("images").cloned().unwrap_or(Value::Null);
        r.remove("images");
        let mut items = vec![text(&encode(&value))];
        if let Some(images) = images.as_list()
            && images.iter().all(|v| v.as_record().is_some())
        {
            items.extend(images.iter().filter_map(|i| i.string("base64").map(image)))
        }
        items
    } else {
        vec![text(&encode(&value))]
    };
    object([("content", Value::list(items))])
}

pub struct Server<F> {
    catalog: Value,
    name: Option<String>,
    initialized: bool,
    tools: Option<Value>,
    call: F,
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    object([
        ("jsonrpc", Value::string("2.0")),
        ("id", id.clone()),
        (
            "error",
            object([
                ("code", Value::Int(code)),
                ("message", Value::string(message)),
            ]),
        ),
    ])
}

impl<F: FnMut(&str, &str, &Parameters) -> Result<Value, String>> Server<F> {
    pub fn new(name: Option<String>, call: F) -> Self {
        Self {
            catalog: json::read(include_bytes!("../../resources/mcp.json"), 65_536, 24, true)
                .expect("MCP catalog"),
            name,
            initialized: false,
            tools: None,
            call,
        }
    }

    fn dispatch(&mut self, method: &str, params: &Value) -> Result<Value, Error> {
        let tools = self.catalog.field("tools");
        match method {
            "initialize" => {
                let Some(version) = params
                    .string("protocolVersion")
                    .filter(|_| !self.initialized)
                else {
                    return Err((-32602, "Invalid initialization.".into()));
                };
                let name = params
                    .field("clientInfo")
                    .string("name")
                    .filter(|s| arguments::client_name(s))
                    .unwrap_or("MCP client");
                self.name.get_or_insert_with(|| name.to_owned());
                self.initialized = true;
                let versions = list(&self.catalog, "versions");
                let selected = versions
                    .iter()
                    .find(|v| v.as_str() == Some(version))
                    .unwrap_or(&versions[0]);
                Ok(object([
                    ("protocolVersion", selected.clone()),
                    ("capabilities", object([("tools", object([]))])),
                    (
                        "serverInfo",
                        object([
                            ("name", Value::string("loom")),
                            ("version", Value::string("1")),
                        ]),
                    ),
                    ("instructions", self.catalog.field("instructions").clone()),
                ]))
            }
            "ping" => Ok(object([])),
            _ if !self.initialized => Err((-32601, "Initialize the server first.".into())),
            "tools/list" => {
                let result = self.tools.get_or_insert_with(|| {
                    Value::list(
                        tools
                            .as_record()
                            .unwrap()
                            .iter()
                            .map(|(name, desc)| schema(&self.catalog, name, desc))
                            .collect(),
                    )
                });
                Ok(object([("tools", result.clone())]))
            }
            "tools/call" => {
                let Some(op) = params
                    .string("name")
                    .and_then(|n| n.strip_prefix("loom_"))
                    .filter(|n| tools.contains(n))
                else {
                    return Err((-32602, "Unknown Loom tool.".into()));
                };
                let mut fields = Parameters::new();
                if params.contains("arguments") {
                    let Some(args) = params.field("arguments").as_record() else {
                        return Err((-32602, "Expected an arguments object.".into()));
                    };
                    for (key, value) in args.iter() {
                        let field = arguments::wire(key, value)
                            .ok_or_else(|| (-32602, format!("Invalid argument type for {key}.")))?;
                        fields.insert(key.to_string(), field);
                    }
                }
                let output =
                    if arguments::accept(op, self.catalog.field("arguments").field(op), &fields) {
                        (self.call)(self.name.as_deref().unwrap(), op, &fields)
                    } else {
                        Err(format!("Invalid arguments for {op}."))
                    };
                Ok(content(op, output))
            }
            _ => Err((-32601, "Unknown method.".into())),
        }
    }

    pub fn respond(&mut self, line: &[u8]) -> Option<Value> {
        let invalid = || Some(error(&Value::Null, -32700, "Invalid JSON."));
        if line.len() > FRAME_LIMIT {
            return invalid();
        }
        let Some(request) = json::read(line, 1 << 20, 64, false) else {
            return invalid();
        };
        if !matches!(&request, Value::Record(_) | Value::List(_)) {
            return invalid();
        }
        let Some(method) = request
            .string("method")
            .filter(|_| request.string("jsonrpc") == Some("2.0"))
        else {
            return Some(error(&Value::Null, -32600, "Invalid JSON-RPC request."));
        };
        if !request.contains("id") {
            return None;
        }
        let id = request.field("id");
        if !matches!(id, Value::String(_) | Value::Int(_) | Value::Double(_)) {
            return Some(error(&Value::Null, -32600, "Invalid request id."));
        }
        Some(match self.dispatch(method, request.field("params")) {
            Ok(result) => object([
                ("jsonrpc", Value::string("2.0")),
                ("id", id.clone()),
                ("result", result),
            ]),
            Err((code, msg)) => error(id, code, &msg),
        })
    }

    pub fn serve(&mut self, mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
        let mut line = Vec::new();
        let mut oversized = false;
        loop {
            let buf = input.fill_buf()?;
            if buf.is_empty() {
                return Ok(());
            }
            let n = buf.iter().position(|b| *b == b'\n').unwrap_or(buf.len());
            oversized |= n > FRAME_LIMIT - line.len();
            if !oversized {
                line.extend_from_slice(&buf[..n])
            }
            if n == buf.len() {
                input.consume(n);
                continue;
            }
            input.consume(n + 1);
            if let Some(response) = self.respond(if oversized { &[] } else { &line }) {
                writeln!(output, "{}", encode(&response))?;
                output.flush()?;
            }
            line.clear();
            oversized = false;
        }
    }
}
pub mod client;
