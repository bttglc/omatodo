//! The installer's marked blocks (`packaging/blocks.sh`), driven through bash.

use std::path::Path;
use std::process::Command;

const ENTRY: &str = r#"  "trigger.todo": {"label":"To-do","action":"omatodo quick"},"#;

fn blocks(script: &str, file: &Path) {
    let root = env!("CARGO_MANIFEST_DIR");
    let out = Command::new("bash")
        .arg("-c")
        .arg(format!("set -euo pipefail; source {root}/packaging/blocks.sh; {script}"))
        .env("FILE", file)
        .env("ENTRY", ENTRY)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// JSONC exactly as Omarchy's menu reads it (`MenuModel.js` `stripJsonc`): only comments that fill
/// a whole line are dropped, then commas before `}` or `]`. Anything else fails the whole file.
fn parses_as_jsonc(text: &str) -> serde_json::Value {
    let without_comments: String =
        text.lines().filter(|l| !l.trim_start().starts_with("//")).map(|l| format!("{l}\n")).collect();
    let mut json = String::new();
    let chars: Vec<char> = without_comments.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
        if *c == ',' && matches!(next, Some('}') | Some(']')) {
            continue;
        }
        json.push(*c);
    }
    serde_json::from_str(&json).unwrap_or_else(|e| panic!("{e}: {text}"))
}

#[test]
fn jsonc_block_inserts_replaces_and_drops() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        ("multi-line", "{\n  // Mine.\n  \"setup.mine\": {\"label\":\"Mine\",\"action\":\"true\"}\n}\n"),
        ("one-line", "{\"setup.mine\": {\"label\":\"Mine\"}}\n"),
    ];
    for (name, original) in cases {
        let file = dir.path().join(format!("{name}.jsonc"));
        std::fs::write(&file, original).unwrap();
        blocks(r#"put_jsonc_block "$FILE" "$ENTRY"; put_jsonc_block "$FILE" "$ENTRY""#, &file);
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text.matches("// >>> omatodo >>>").count(), 1, "{name}: one block\n{text}");
        let value = parses_as_jsonc(&text);
        assert_eq!(value["trigger.todo"]["label"], "To-do", "{name}");
        assert_eq!(value["setup.mine"]["label"], "Mine", "{name}: the user's entries stay");
        blocks(r#"drop_jsonc_block "$FILE""#, &file);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original, "{name}: drop restores the file");
    }

    let missing = dir.path().join("extensions").join("omarchy-menu.jsonc");
    blocks(r#"mkdir -p "$(dirname "$FILE")"; put_jsonc_block "$FILE" "$ENTRY""#, &missing);
    assert_eq!(parses_as_jsonc(&std::fs::read_to_string(&missing).unwrap())["trigger.todo"]["label"], "To-do");
    blocks(r#"drop_jsonc_block "$FILE""#, &missing);
    assert!(parses_as_jsonc(&std::fs::read_to_string(&missing).unwrap()).as_object().unwrap().is_empty());
}

#[test]
fn lua_block_still_appends() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bindings.lua");
    std::fs::write(&file, "o.bind(\"A\")\n").unwrap();
    blocks(r#"put_block "$FILE" 'o.bind("B")'; put_block "$FILE" 'o.bind("B")'"#, &file);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "o.bind(\"A\")\n-- >>> omatodo >>>\no.bind(\"B\")\n-- <<< omatodo <<<\n");
}

#[test]
fn bar_widget_drops_from_every_section() {
    if Command::new("jq").arg("--version").output().is_err() {
        eprintln!("jq not installed; skipped");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("shell.json");
    let shell = r#"{
  "version": 1,
  "bar": {
    "position": "top",
    "layout": {
      "left": [{ "id": "omarchy.menu" }],
      "center": [{ "id": "omatodo.today" }, { "id": "omarchy.clock", "format": "HH:mm" }],
      "right": [{ "id": "omarchy.audio" }, { "id": "omatodo.today" }]
    }
  },
  "plugins": []
}
"#;
    std::fs::write(&file, shell).unwrap();
    blocks(r#"drop_bar_widget "$FILE" omatodo.today"#, &file);
    let after: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let mut expected: serde_json::Value = serde_json::from_str(shell).unwrap();
    expected["bar"]["layout"]["center"] = serde_json::json!([{ "id": "omarchy.clock", "format": "HH:mm" }]);
    expected["bar"]["layout"]["right"] = serde_json::json!([{ "id": "omarchy.audio" }]);
    assert_eq!(after, expected, "only omatodo.today goes");

    let untouched = std::fs::read_to_string(&file).unwrap();
    blocks(r#"drop_bar_widget "$FILE" omatodo.today"#, &file);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), untouched, "nothing to drop: the file is not rewritten");

    let missing = dir.path().join("none.json");
    blocks(r#"drop_bar_widget "$FILE" omatodo.today"#, &missing);
    assert!(!missing.exists(), "a missing file stays missing");
}

#[test]
fn install_refuses_a_path_its_launchers_would_break_on() {
    // A space or & | in the binary's path would break the launcher entry, the timer, the bindings
    // and the menu entry: install.sh says so before writing anything.
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("my bin");
    let out = Command::new("bash")
        .arg(format!("{}/install.sh", env!("CARGO_MANIFEST_DIR")))
        .arg("--no-build")
        .env("XDG_BIN_HOME", &bin)
        .env("XDG_DATA_HOME", dir.path().join("data"))
        .env("XDG_CONFIG_HOME", dir.path().join("config"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("space"), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(!bin.exists(), "nothing written");
}
