use serde_json::{json, Value};
use std::{path::Path, process::Command};

fn cli(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_typescript-json-schema-rs"))
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"))
        .args(args)
        .output()
        .unwrap()
}

fn deref<'a>(doc: &'a Value, schema: &'a Value) -> &'a Value {
    let Some(fragment) = schema["$ref"].as_str() else {
        return schema;
    };
    let name = fragment
        .strip_prefix("#/definitions/")
        .unwrap()
        .replace("%3C", "<")
        .replace("%3E", ">");
    &doc["definitions"][name]
}

#[test]
fn cross_file_types_inference_and_recursion() {
    let run = cli(&["tsconfig.json", "Response", "--required", "--noExtraProps"]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let doc: Value = serde_json::from_slice(&run.stdout).unwrap();
    let props = &doc["properties"];
    let page = deref(&doc, &props["data"]);
    let person = deref(&doc, &page["properties"]["rows"]["items"]);
    assert_eq!(person["properties"]["name"]["minLength"], 2);
    assert_eq!(
        page["properties"]["next"]["type"],
        json!(["null", "string"])
    );
    let tree = deref(&doc, &props["tree"]);
    assert_eq!(tree["properties"]["value"]["type"], "string");
    let child = &tree["properties"]["children"]["items"];
    assert!(child["$ref"].is_string());
    assert_eq!(deref(&doc, child), tree);
    assert_eq!(props["lookup"]["properties"]["found"]["const"], true);
    assert_eq!(props["event"]["anyOf"].as_array().unwrap().len(), 2);
    assert_eq!(props["tuple"]["maxItems"], 2);
    assert_eq!(props["tuple"]["minItems"], 1);
    assert_eq!(props["metrics"]["additionalProperties"]["type"], "number");
    assert_eq!(doc["additionalProperties"], false);
    assert_eq!(
        doc["required"],
        json!(["data", "event", "lookup", "metrics", "tree", "tuple"])
    );
}

#[test]
fn standalone_file_defaults_and_unknown_symbol() {
    let run = cli(&["models.ts", "Person", "--topRef"]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let doc: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(doc["$ref"], "#/definitions/Person");
    assert!(doc["definitions"]["Person"].get("required").is_none());
    let missing = cli(&["models.ts", "Missing"]);
    assert!(!missing.status.success());
    assert!(missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("no declaration"));
}

#[test]
fn namespace_defaults_private_fields_and_ignored_function() {
    let run = cli(&[
        "options.ts",
        "Contract.Model",
        "--excludePrivate",
        "--required",
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let doc: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(doc["required"], json!(["name", "values"]));
    assert_eq!(doc["properties"]["name"]["default"], "例子");
    assert_eq!(doc["properties"]["values"]["default"], json!([1, 2]));
}

#[test]
fn aliases_keep_separate_annotations_in_wildcard_output() {
    let run = cli(&["alias*.ts", "*"]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let doc: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(doc["definitions"]["Short"]["minLength"], 2);
    assert_eq!(doc["definitions"]["Long"]["minLength"], 5);
}

#[test]
fn invalid_project_fails_before_writing_output() {
    let run = cli(&["invalid.ts", "Broken"]);
    assert!(!run.status.success());
    assert!(run.stdout.is_empty());
    assert!(String::from_utf8_lossy(&run.stderr).contains("2304"));
}
