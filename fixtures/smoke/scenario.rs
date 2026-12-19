// Shared by apps/cli/tests/cli.rs and apps/mcp/tests/stdio.rs (`include!`): reads
// fixtures/smoke/wm-gaea.json and checks each step's result the same way whatever the transport.

/// The steps of `fixtures/smoke/wm-gaea.json`.
fn smoke_steps() -> Vec<serde_json::Value> {
    let doc: serde_json::Value = serde_json::from_str(include_str!("wm-gaea.json")).expect("scenario JSON");
    doc["steps"].as_array().expect("steps").clone()
}

/// `params` with every `{name}` in its strings replaced by a saved value (in the parsed JSON, so a
/// Windows path's backslashes stay text, not escapes).
fn smoke_params(step: &serde_json::Value, saved: &[(String, String)]) -> serde_json::Value {
    fn walk(v: &mut serde_json::Value, saved: &[(String, String)]) {
        match v {
            serde_json::Value::String(s) => {
                for (k, x) in saved {
                    *s = s.replace(&format!("{{{k}}}"), x);
                }
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(|v| walk(v, saved)),
            serde_json::Value::Object(o) => o.values_mut().for_each(|v| walk(v, saved)),
            _ => {}
        }
    }
    let mut params = step["params"].clone();
    walk(&mut params, saved);
    params
}

/// Check step `i`'s envelope: ok, the `expect` pointers of the right JSON type, the `files` on disk
/// under `proj`; then keep its `save` fields for later steps.
fn smoke_check(i: usize, step: &serde_json::Value, env: &serde_json::Value, proj: &std::path::Path, saved: &mut Vec<(String, String)>) {
    let op = step["op"].as_str().expect("op");
    assert_eq!(env["status"], "ok", "step {i} {op}: {env}");
    let result = &env["result"];
    for (ptr, kind) in step["expect"].as_object().into_iter().flatten() {
        let v = result.pointer(ptr).unwrap_or(&serde_json::Value::Null);
        let ok = match kind.as_str() {
            Some("number") => v.is_number(),
            Some("array") => v.is_array(),
            Some("string") => v.is_string(),
            other => panic!("step {i}: unknown expectation {other:?}"),
        };
        assert!(ok, "step {i} {op}: {ptr} should be a {kind}, is {v}");
    }
    for f in step["files"].as_array().into_iter().flatten() {
        let path = proj.join(f.as_str().expect("file"));
        assert!(path.exists(), "step {i} {op}: {} not written", path.display());
    }
    for (name, ptr) in step["save"].as_object().into_iter().flatten() {
        let v = result.pointer(ptr.as_str().expect("pointer")).and_then(|v| v.as_str()).unwrap_or_else(|| panic!("step {i} {op}: no {ptr} in {result}"));
        saved.push((name.clone(), v.to_owned()));
    }
}

/// PATH without any folder holding a `mimea` binary: the scenario's `terrain.mimea` step plants
/// without one (W_MIMEA_MISSING) on every machine, a developer's Mimea install included — callers
/// also clear MIMEA_BIN and MIMEA_PRESETS.
fn smoke_path() -> std::ffi::OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let keep: Vec<_> = std::env::split_paths(&path).filter(|d| !d.join("mimea").is_file() && !d.join("mimea.exe").is_file()).collect();
    std::env::join_paths(keep).unwrap_or(path)
}
