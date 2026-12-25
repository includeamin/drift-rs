//! YAML support.
//!
//! A stream of several `---` separated documents reads as a list of them, and
//! [`Hints`] remembers that so it is written back as separate documents. Empty
//! documents, such as the one after a trailing `---`, are skipped.

use serde::Deserialize;
use serde_json::Value;

use super::{Hints, ParseOptions};

pub(super) fn parse(
    text: &str,
    options: &ParseOptions,
    hints: &mut Hints,
) -> Result<Value, String> {
    let mut documents = Vec::new();
    for document in serde_yaml::Deserializer::from_str(text) {
        documents.push(Value::deserialize(document).map_err(|e| e.to_string())?);
    }
    if options.yaml_documents || documents.len() > 1 {
        documents.retain(|document| !document.is_null());
    }
    if options.yaml_documents {
        hints.yaml_documents = true;
        return Ok(Value::Array(documents));
    }
    Ok(match documents.len() {
        0 => Value::Null,
        1 => documents.remove(0),
        _ => {
            hints.yaml_documents = true;
            Value::Array(documents)
        }
    })
}

pub(super) fn dump(value: &Value, hints: &Hints) -> Result<String, String> {
    let write = |value: &Value| serde_yaml::to_string(value).map_err(|e| e.to_string());
    match value {
        Value::Array(documents) if hints.yaml_documents => {
            let documents = documents.iter().map(write).collect::<Result<Vec<_>, _>>()?;
            Ok(documents.join("---\n"))
        }
        _ => write(value),
    }
}
