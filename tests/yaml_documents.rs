//! YAML streams with several `---` separated documents.
#![cfg(all(feature = "cli", feature = "yaml"))]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use drift::formats::{dump_like, parse, Format};
use serde_json::json;

const TWO: &str = "kind: Deployment\nreplicas: 2\n---\nkind: Service\nport: 80\n";

#[test]
fn several_documents_read_as_a_list() {
    assert_eq!(
        parse(TWO, Format::Yaml).unwrap(),
        json!([{"kind": "Deployment", "replicas": 2}, {"kind": "Service", "port": 80}])
    );
}

#[test]
fn separators_around_a_single_document_do_not_make_a_list() {
    for text in ["---\na: 1\n", "a: 1\n---\n", "---\na: 1\n---\n# trailing\n"] {
        assert_eq!(parse(text, Format::Yaml).unwrap(), json!({"a": 1}), "{text:?}");
    }
}

#[test]
fn empty_documents_between_real_ones_are_skipped() {
    let text = "---\n# Source: a\n---\na: 1\n---\n---\nb: 2\n";
    assert_eq!(parse(text, Format::Yaml).unwrap(), json!([{"a": 1}, {"b": 2}]));
}

#[test]
fn an_explicit_null_single_document_is_still_null() {
    assert_eq!(parse("null\n", Format::Yaml).unwrap(), json!(null));
    assert_eq!(parse("", Format::Yaml).unwrap(), json!(null));
}

#[test]
fn an_error_in_a_later_document_is_reported() {
    assert!(parse("a: 1\n---\nb: [\n", Format::Yaml).is_err());
}

#[test]
fn writing_back_keeps_the_documents_separate() {
    let new = json!([{"kind": "Deployment", "replicas": 3}, {"kind": "Service", "port": 80}]);
    let text = dump_like(TWO, &new, Format::Yaml, false).unwrap();
    assert!(text.contains("\n---\n"), "{text}");
    assert_eq!(parse(&text, Format::Yaml).unwrap(), new);
}

#[test]
fn writing_back_works_when_the_first_document_is_a_list() {
    let original = "- 1\n- 2\n---\na: 1\n";
    let new = json!([[1, 3], {"a": 1}]);
    let text = dump_like(original, &new, Format::Yaml, false).unwrap();
    assert!(text.contains("\n---\n"), "{text}");
    assert_eq!(parse(&text, Format::Yaml).unwrap(), new, "{text}");
}

#[test]
fn a_single_root_list_is_not_split_into_documents() {
    let text = dump_like("- 1\n- 2\n", &json!([1, 3]), Format::Yaml, false).unwrap();
    assert!(!text.contains("---"), "{text}");
    assert_eq!(parse(&text, Format::Yaml).unwrap(), json!([1, 3]));
}

fn scratch(name: &str, contents: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("drift-docs-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, contents).unwrap();
    path
}

#[test]
fn diff_then_patch_round_trips_a_multi_document_file() {
    let old = scratch("old.yaml", TWO);
    let new = scratch("new.yaml", &TWO.replace("port: 80", "port: 8080"));
    let drift = env!("CARGO_BIN_EXE_drift");

    let diff = Command::new(drift).arg("diff").args([&old, &new]).output().unwrap();
    assert!(diff.status.success(), "{}", String::from_utf8_lossy(&diff.stderr));
    let operations: serde_json::Value = serde_json::from_slice(&diff.stdout).unwrap();
    assert_eq!(operations, json!([{"op": "replace", "path": "/1/port", "value": 8080}]));

    let patch = scratch("change.json", &operations.to_string());
    let status = Command::new(drift).arg("patch").args([&old, &patch]).arg("--in-place").status();
    assert!(status.unwrap().success());
    let patched = fs::read_to_string(&old).unwrap();
    assert_eq!(
        parse(&patched, Format::Yaml).unwrap(),
        parse(&fs::read_to_string(&new).unwrap(), Format::Yaml).unwrap()
    );
}
