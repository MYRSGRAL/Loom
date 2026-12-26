use crate::{Value, files, json, protocol::Fields};
use std::{collections::BTreeMap, path::Path};

pub type Catalog = BTreeMap<String, Value>;

pub fn load(path: &Path) -> Result<Catalog, String> {
    decode(&files::bytes(path, 2 << 20, false)?)
}

fn strings(v: &Value) -> bool {
    v.as_list()
        .is_some_and(|entries| entries.iter().all(|s| s.as_str().is_some()))
}

fn optional(v: &Value, test: impl FnOnce(&Value) -> bool) -> bool {
    matches!(v, Value::Null) || test(v)
}

fn valid(entry: &Value) -> bool {
    ["family", "summary", "sample"]
        .iter()
        .all(|k| entry.string(k).is_some())
        && entry.integer("version").is_some()
        && strings(entry.field("parameters"))
        && optional(entry.field("name"), |s| s.as_str().is_some())
        && optional(entry.field("protected"), |v| matches!(v, Value::Bool(_)))
        && ["ids", "variants", "roles"]
            .iter()
            .all(|k| optional(entry.field(k), strings))
        && optional(entry.field("events"), |v| {
            v.as_record().is_some_and(|r|r.values().iter().all(|v|v.as_list().is_some_and(|a|a.iter().all(|i| matches!(i, Value::Int(_)) || matches!(i,Value::Double(n) if n.fract()==0. && *n>=i64::MIN as f64 && *n< -(i64::MIN as f64))))))
        })
        && optional(entry.field("sizes"), |v| {
            v.as_record().is_some_and(|r| {
                r.values().iter().all(|s| {
                    s.as_record()
                        .is_some_and(|fields| fields.values().iter().all(|v| v.as_str().is_some()))
                })
            })
        })
}

pub fn decode(bytes: &[u8]) -> Result<Catalog, String> {
    let root = json::read(bytes, 65_536, 24, true).ok_or("Invalid JSON")?;
    let version = root.integer("version");
    let entries = match version {
        Some(1) => root.field("contracts"),
        Some(n) => return Err(format!("Unsupported contract catalog version {n}")),
        None => &root,
    };
    let mut catalog = Catalog::new();
    for (key, entry) in entries
        .as_record()
        .ok_or("Invalid component catalog")?
        .iter()
    {
        if !valid(entry)
            || version.is_some() && !optional(entry.field("component"), |s| s.as_str().is_some())
        {
            return Err(format!("Invalid contract {key}"));
        }
        let name = version
            .and_then(|_| entry.string("component"))
            .or_else(|| entry.string("name"))
            .filter(|s| !s.is_empty())
            .unwrap_or(key);
        let mut contract = entry.as_record().unwrap().clone();
        contract.set("name", Value::string(name));
        catalog.insert(key.to_string(), Value::Record(contract));
    }
    Ok(catalog)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_catalog_forms() {
        let entry = r#"{"family":"input","summary":"field","version":1,"parameters":["a"],"sample":"a: 1","component":"TextField","sizes":{"small":{"a":"1"}},"events":{"change":[0,1]}}"#;
        let body = format!(r#"{{"Field":{entry}}}"#);
        assert_eq!(
            decode(body.as_bytes()).unwrap()["Field"].string("name"),
            Some("Field")
        );
        let versioned = format!(r#"{{"version":1,"contracts":{body}}}"#);
        assert_eq!(
            decode(versioned.as_bytes()).unwrap()["Field"].string("name"),
            Some("TextField")
        );
        assert!(decode(body.replace("[0,1]", "[false]").as_bytes()).is_err());
        assert!(decode(body.replace(r#""a":"1""#, "\"a\":1").as_bytes()).is_err());
        assert_eq!(
            decode(br#"{"version":2}"#).unwrap_err(),
            "Unsupported contract catalog version 2"
        );
    }
}
