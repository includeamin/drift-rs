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

/// Runs `drift` and returns its stdout, failing the test if it did not succeed.
fn drift(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_drift")).args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

fn path_of(name: &str, contents: &str) -> String {
    scratch(name, contents).to_string_lossy().into_owned()
}

const ONE: &str = "kind: Deployment\nreplicas: 2\n";

#[test]
fn the_flag_reports_an_added_document_as_one_addition() {
    let old = path_of("flag-old.yaml", ONE);
    let new = path_of("flag-new.yaml", TWO);
    let out = drift(&["diff", "--yaml-documents", &old, &new]);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&out).unwrap(),
        json!([{"op": "add", "path": "/1", "value": {"kind": "Service", "port": 80}}])
    );
}

#[test]
fn patching_with_the_flag_adds_a_separate_document() {
    for (name, original) in [("add-map.yaml", ONE), ("add-list.yaml", "- 1\n- 2\n")] {
        let file = path_of(name, original);
        let change = path_of(
            &format!("{name}.json"),
            r#"[{"op": "add", "path": "/1", "value": {"kind": "Service"}}]"#,
        );
        drift(&["patch", "--yaml-documents", "--in-place", &file, &change]);
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("\n---\n"), "{name}: {text}");
        assert_eq!(parse(&text, Format::Yaml).unwrap().as_array().map(Vec::len), Some(2));
    }
}

#[test]
fn patching_a_single_document_with_the_flag_keeps_its_comments() {
    let file = path_of("comment.yaml", "# keep me\nkind: Deployment\nreplicas: 2 # and me\n");
    let change =
        path_of("comment.json", r#"[{"op": "replace", "path": "/0/replicas", "value": 3}]"#);
    drift(&["patch", "--yaml-documents", "--in-place", &file, &change]);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "# keep me\nkind: Deployment\nreplicas: 3 # and me\n"
    );
}

#[test]
fn merging_with_the_flag_writes_separate_documents() {
    let base = path_of("base.yaml", ONE);
    let ours = path_of("ours.yaml", &ONE.replace("replicas: 2", "replicas: 3"));
    let theirs = path_of("theirs.yaml", TWO);
    // Like any list, documents need a key to merge when their number changes.
    let out = drift(&["merge", "--yaml-documents", "--array-key", "kind", &base, &ours, &theirs]);
    assert!(out.contains("\n---\n"), "{out}");
    assert_eq!(
        parse(&out, Format::Yaml).unwrap(),
        json!([{"kind": "Deployment", "replicas": 3}, {"kind": "Service", "port": 80}])
    );
}

#[test]
fn merging_documents_without_a_key_reports_a_conflict() {
    let base = path_of("nokey-base.yaml", ONE);
    let ours = path_of("nokey-ours.yaml", &ONE.replace("replicas: 2", "replicas: 3"));
    let theirs = path_of("nokey-theirs.yaml", TWO);
    let out = Command::new(env!("CARGO_BIN_EXE_drift"))
        .args(["merge", "--yaml-documents", &base, &ours, &theirs])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("conflicts"));
}

#[test]
fn every_reading_command_accepts_the_flag() {
    let old = path_of("all-old.yaml", ONE);
    let new = path_of("all-new.yaml", TWO);
    let change = path_of("all.json", &drift(&["diff", "--yaml-documents", &old, &new]));
    assert!(drift(&["paths", "--yaml-documents", &old]).contains("/0/kind"));
    let _ = Command::new(env!("CARGO_BIN_EXE_drift"))
        .args(["check", "--yaml-documents", &old, &old])
        .status()
        .map(|status| assert!(status.success()));
    assert!(drift(&["invert", "--yaml-documents", &old, &change]).contains("remove"));
    assert!(drift(&["compose", "--yaml-documents", &old, &change]).contains("/1"));
}
