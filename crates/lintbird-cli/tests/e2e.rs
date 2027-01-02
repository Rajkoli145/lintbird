use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn lintbird_bin() -> &'static str {
    env!("CARGO_BIN_EXE_lintbird")
}

fn lintbird_mcp_bin() -> &'static str {
    env!("CARGO_BIN_EXE_lintbird-mcp")
}

fn run_git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn cli_e2e_security_ast_git_fix_and_format() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.txt"), "secret\n").unwrap();

    let rs_file = tmp.path().join("app.rs");
    let blood_file = tmp.path().join("helper.blood");
    let json_file = tmp.path().join("cfg.json");

    std::fs::write(
        &rs_file,
        "/*\nfn fake_comment() {}\n*/\npub fn alpha(x: u64) -> u64 {\n    x + 1\n}\n",
    )
    .unwrap();
    std::fs::write(&blood_file, "pub fn greet() -> str {\n    \"hi\"\n}\n").unwrap();
    std::fs::write(&json_file, "{\"b\":2,\"a\":1}").unwrap();

    run_git(tmp.path(), &["init", "-q", "-b", "main"]);
    run_git(tmp.path(), &["add", "app.rs", "helper.blood"]);
    run_git(
        tmp.path(),
        &[
            "-c",
            "user.email=t@example.com",
            "-c",
            "user.name=t",
            "commit",
            "-q",
            "-m",
            "init",
        ],
    );

    // 1. Tree-sitter AST ignores block comment and finds `alpha`
    let s1 = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["search", "fake_comment", "--json"])
        .output()
        .unwrap();
    assert!(s1.status.success());
    let s1_json: serde_json::Value = serde_json::from_slice(&s1.stdout).unwrap();
    assert_eq!(s1_json["count"], 0);

    let s2 = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["search", "alpha", "--kind", "fn", "--exact", "--json"])
        .output()
        .unwrap();
    assert!(s2.status.success());
    let s2_json: serde_json::Value = serde_json::from_slice(&s2.stdout).unwrap();
    assert_eq!(s2_json["count"], 1);
    assert_eq!(s2_json["matches"][0]["name"], "alpha");

    // 2. Blood core still parses `.blood` files cleanly
    let s3 = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["search", "greet", "helper.blood", "--json"])
        .output()
        .unwrap();
    assert!(s3.status.success());
    let s3_json: serde_json::Value = serde_json::from_slice(&s3.stdout).unwrap();
    assert_eq!(s3_json["count"], 1);

    // 3. Path traversal outside --root is rejected with exit 2
    let esc = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["format"])
        .arg(outside.path().join("secret.txt"))
        .output()
        .unwrap();
    assert!(!esc.status.success());
    assert!(String::from_utf8_lossy(&esc.stdout).contains("escapes workspace root"));

    // 4. Git ref injection (`--base=--output=...`) is rejected with exit 2
    let inj = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["lint", ".", "--base=--output=/tmp/evil"])
        .output()
        .unwrap();
    assert_eq!(inj.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&inj.stdout).contains("invalid git ref"));

    // 5. Modify line 5 with trailing whitespace -> git auto-lint exits 1, changed finds alpha, --fix --apply cleans it
    std::fs::write(
        &rs_file,
        "/*\nfn fake_comment() {}\n*/\npub fn alpha(x: u64) -> u64 {\n    x + 1   \n}\n",
    )
    .unwrap();
    let l1 = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["lint", "app.rs", "--json"])
        .output()
        .unwrap();
    assert_eq!(l1.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&l1.stdout).contains("trailing_whitespace"));

    let ch = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["changed", ".", "--json"])
        .output()
        .unwrap();
    assert!(ch.status.success());
    let ch_json: serde_json::Value = serde_json::from_slice(&ch.stdout).unwrap();
    assert_eq!(ch_json["count"], 1);
    assert_eq!(ch_json["symbols"][0]["name"], "alpha");

    let fx = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["lint", "app.rs", "--fix", "--apply", "--json"])
        .output()
        .unwrap();
    assert!(fx.status.success());

    // 6. Format check + apply on JSON via Blood core
    let chk1 = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["format", "cfg.json", "--check"])
        .output()
        .unwrap();
    assert_eq!(chk1.status.code(), Some(1));

    let app = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["format", "cfg.json", "--apply", "--json"])
        .output()
        .unwrap();
    assert!(app.status.success());

    let chk2 = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["format", "cfg.json", "--check"])
        .output()
        .unwrap();
    assert!(chk2.status.success());
}

#[test]
fn mcp_binary_e2e_and_jail_enforcement() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret.txt");
    std::fs::write(&secret, "do-not-read\n").unwrap();

    let rs_file = tmp.path().join("lib.rs");
    let toml_file = tmp.path().join("demo.toml");
    std::fs::write(&rs_file, "pub fn hello() -> u64 {\n    1\n}\n").unwrap();
    std::fs::write(&toml_file, "# keep me\nname=\"demo\"\n").unwrap();

    let reqs = format!(
        concat!(
            "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{{\"protocolVersion\":\"2025-11-25\",\"capabilities\":{{}},\"clientInfo\":{{\"name\":\"e2e\",\"version\":\"0.3\"}}}}}}\n",
            "{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}}\n",
            "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}}\n",
            "{{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{{\"name\":\"search_symbols\",\"arguments\":{{\"query\":\"hello\",\"path\":\"lib.rs\"}}}}}}\n",
            "{{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{{\"name\":\"format_diff\",\"arguments\":{{\"path\":\"demo.toml\"}}}}}}\n",
            "{{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{{\"name\":\"search_symbols\",\"arguments\":{{\"query\":\"x\",\"path\":{}}}}}}}\n"
        ),
        serde_json::to_string(&secret.display().to_string()).unwrap()
    );

    let mut child = Command::new(lintbird_mcp_bin())
        .args(["--root"])
        .arg(tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    child
        .stdin
        .take()
        .unwrap()
        .write_all(reqs.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(out.stderr.is_empty());

    let stdout = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 5);

    let r1: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(r1["result"]["protocolVersion"], "2025-11-25");

    let r2: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(r2["result"]["tools"].as_array().unwrap().len(), 8);

    let r3: serde_json::Value = serde_json::from_str(lines[2]).unwrap();
    assert_eq!(r3["result"]["structuredContent"]["count"], 1);
    assert!(r3["result"]["structuredContent"]["telemetry"]["file_lines"].is_u64());

    let r4: serde_json::Value = serde_json::from_str(lines[3]).unwrap();
    assert_eq!(r4["result"]["structuredContent"]["changed"], true);
    assert_eq!(r4["result"]["structuredContent"]["comments_preserved"], true);

    // Out-of-root read via MCP returns isError: true
    let r5: serde_json::Value = serde_json::from_str(lines[4]).unwrap();
    assert_eq!(r5["result"]["isError"], true);
}

#[test]
fn cli_and_mcp_cover_outline_refs_slice_edit_secrets_sarif_hook_and_resources() {
    let tmp = tempfile::tempdir().unwrap();
    let app_rs = tmp.path().join("app.rs");
    let caller_rs = tmp.path().join("caller.rs");
    let cfg_toml = tmp.path().join("settings.toml");

    std::fs::write(
        &app_rs,
        "\
pub struct UserCfg {
    pub limit: u64,
}

pub fn compute(cfg: UserCfg) -> u64 {
    helper(cfg.limit)
}

pub fn helper(v: u64) -> u64 {
    v + 1
}
",
    )
    .unwrap();
    std::fs::write(
        &caller_rs,
        "use crate::app::helper;\npub fn call_it() -> u64 { helper(5) }\n",
    )
    .unwrap();
    std::fs::write(&cfg_toml, "name=\"ok\"\n").unwrap();

    run_git(tmp.path(), &["init", "-q", "-b", "main"]);
    run_git(tmp.path(), &["add", "app.rs", "caller.rs", "settings.toml"]);
    run_git(
        tmp.path(),
        &[
            "-c",
            "user.email=t@example.com",
            "-c",
            "user.name=t",
            "commit",
            "-q",
            "-m",
            "init",
        ],
    );

    // 1. outline + telemetry
    let out_cmd = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["outline", "app.rs", "--json"])
        .output()
        .unwrap();
    assert!(out_cmd.status.success());
    let out_json: serde_json::Value = serde_json::from_slice(&out_cmd.stdout).unwrap();
    assert_eq!(out_json["count"], 3);
    assert_eq!(out_json["telemetry"]["returned_lines"], 3);

    // 2. refs (impact_radius)
    let refs_cmd = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["refs", "helper", ".", "--json"])
        .output()
        .unwrap();
    assert!(refs_cmd.status.success());
    let refs_json: serde_json::Value = serde_json::from_slice(&refs_cmd.stdout).unwrap();
    assert_eq!(refs_json["count"], 3);

    // 3. slice (file:line -> enclosing compute + related UserCfg)
    let slice_cmd = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["slice", "app.rs:6", "--json"])
        .output()
        .unwrap();
    assert!(slice_cmd.status.success());
    let slice_json: serde_json::Value = serde_json::from_slice(&slice_cmd.stdout).unwrap();
    assert_eq!(slice_json["enclosing"]["name"], "compute");
    assert_eq!(slice_json["related_types"][0]["name"], "UserCfg");

    // 4. edit_symbol preview then apply
    let edit_prev = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args([
            "edit",
            "helper",
            "app.rs",
            "--code",
            "pub fn helper(v: u64) -> u64 {\n    v + 10\n}",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(edit_prev.status.success());
    let ep: serde_json::Value = serde_json::from_slice(&edit_prev.stdout).unwrap();
    assert_eq!(ep["changed"], true);
    assert_eq!(ep["applied"], false);
    assert!(!std::fs::read_to_string(&app_rs).unwrap().contains("v + 10"));

    let edit_app = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args([
            "edit",
            "helper",
            "app.rs",
            "--code",
            "pub fn helper(v: u64) -> u64 {\n    v + 10\n}",
            "--apply",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(edit_app.status.success());
    assert!(std::fs::read_to_string(&app_rs).unwrap().contains("v + 10"));

    // 5. Stage a secret + unwrap + unformatted TOML -> test --staged, SARIF, github, --max-files, and hook
    std::fs::write(
        &app_rs,
        "\
pub struct UserCfg {
    pub limit: u64,
}

pub fn compute(cfg: UserCfg) -> u64 {
    helper(cfg.limit)
}

pub fn helper(v: u64) -> u64 {
    let key = \"AKIAIOSFODNN7EXAMPLE\";
    Some(v).unwrap()
}
",
    )
    .unwrap();
    std::fs::write(&cfg_toml, "name=\"changed\"\n").unwrap();
    run_git(tmp.path(), &["add", "app.rs", "settings.toml"]);

    let sarif_cmd = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["lint", ".", "--staged", "--output", "sarif"])
        .output()
        .unwrap();
    assert_eq!(sarif_cmd.status.code(), Some(1));
    let sarif: serde_json::Value = serde_json::from_slice(&sarif_cmd.stdout).unwrap();
    assert_eq!(sarif["version"], "2.1.0");
    assert!(sarif["runs"][0]["results"].as_array().unwrap().len() >= 2);

    let gh_cmd = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args([
            "lint",
            ".",
            "--staged",
            "--max-files",
            "0",
            "--output",
            "github",
        ])
        .output()
        .unwrap();
    assert_eq!(gh_cmd.status.code(), Some(1));
    let gh_out = String::from_utf8_lossy(&gh_cmd.stdout);
    assert!(gh_out.contains("::error file=app.rs"));
    assert!(gh_out.contains("title=secret_leak"));
    assert!(gh_out.contains("title=rust_unwrap"));
    assert!(gh_out.contains("::warning title=scope_drift::"));

    let hook_fail = Command::new(lintbird_bin())
        .args(["--root"])
        .arg(tmp.path())
        .args(["hook", "--json"])
        .output()
        .unwrap();
    assert_eq!(hook_fail.status.code(), Some(1));
    let hj: serde_json::Value = serde_json::from_slice(&hook_fail.stdout).unwrap();
    assert_eq!(hj["passed"], false);
    assert_eq!(hj["format_needs_changes"][0], "settings.toml");

    // 6. MCP resources & prompts
    let mcp_reqs = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\",\"capabilities\":{},\"clientInfo\":{\"name\":\"e2e\",\"version\":\"0.3\"}}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"resources/list\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"resources/read\",\"params\":{\"uri\":\"lintbird://changed-symbols\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"prompts/get\",\"params\":{\"name\":\"review_patch\",\"arguments\":{\"base\":\"main\"}}}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"name\":\"file_outline\",\"arguments\":{\"path\":\"app.rs\"}}}\n"
    );
    let mut child = Command::new(lintbird_mcp_bin())
        .args(["--root"])
        .arg(tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(mcp_reqs.as_bytes())
        .unwrap();
    let mcp_out = child.wait_with_output().unwrap();
    assert!(mcp_out.status.success());
    let mlines: Vec<&str> = std::str::from_utf8(&mcp_out.stdout).unwrap().lines().collect();
    assert_eq!(mlines.len(), 5);

    let mr2: serde_json::Value = serde_json::from_str(mlines[1]).unwrap();
    assert_eq!(mr2["result"]["resources"].as_array().unwrap().len(), 2);

    let mr3: serde_json::Value = serde_json::from_str(mlines[2]).unwrap();
    assert!(mr3["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("helper"));

    let mr4: serde_json::Value = serde_json::from_str(mlines[3]).unwrap();
    assert!(mr4["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("main"));

    let mr5: serde_json::Value = serde_json::from_str(mlines[4]).unwrap();
    assert_eq!(mr5["result"]["structuredContent"]["count"], 3);
}

#[test]
fn lintbird_init_configures_mcp_cursor_and_precommit_hook() {
    let dir = tempfile::tempdir().unwrap();
    run_git(dir.path(), &["init"]);

    // Existing MCP config must be preserved.
    let existing = r#"{"mcpServers":{"other":{"command":"echo"}}}"#;
    std::fs::write(dir.path().join(".mcp.json"), existing).unwrap();

    // Dry-run leaves .cursor/mcp.json and hook untouched and preserves .mcp.json.
    let dry = std::process::Command::new(lintbird_bin())
        .args(["--root"])
        .arg(dir.path())
        .args(["init", "--client", "all", "--hook", "--dry-run", "--json"])
        .output()
        .unwrap();
    assert!(dry.status.success(), "dry-run failed: {dry:?}");
    assert!(!dir.path().join(".cursor/mcp.json").exists());
    assert!(!dir.path().join(".git/hooks/pre-commit").exists());
    assert_eq!(
        std::fs::read_to_string(dir.path().join(".mcp.json")).unwrap(),
        existing
    );

    // Real init writes .mcp.json, .cursor/mcp.json, and executable pre-commit hook.
    let out = std::process::Command::new(lintbird_bin())
        .args(["--root"])
        .arg(dir.path())
        .args(["init", "--client", "all", "--hook", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "init failed: {out:?}");

    for rel in [".mcp.json", ".cursor/mcp.json"] {
        let content = std::fs::read_to_string(dir.path().join(rel)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&content).unwrap();
        let lb = &v["mcpServers"]["lintbird"];
        assert!(lb["command"].as_str().unwrap().contains("lintbird-mcp"));
        assert_eq!(lb["args"][0], "--root");
    }

    let mcp_v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join(".mcp.json")).unwrap())
            .unwrap();
    assert_eq!(mcp_v["mcpServers"]["other"]["command"], "echo");

    let hook_path = dir.path().join(".git/hooks/pre-commit");
    assert!(hook_path.exists());
    let hook_text = std::fs::read_to_string(&hook_path).unwrap();
    assert!(hook_text.contains("\" hook\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&hook_path).unwrap().permissions().mode();
        assert_ne!(mode & 0o111, 0, "pre-commit hook must be executable");
    }
}
