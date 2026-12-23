use super::*;
use std::path::PathBuf;

fn strings(args: &OhosArgs) -> Vec<String> {
    args.to_script_args()
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn ohos_parse_positional_and_flags_builds_expected_argv() {
    let raw: Vec<String> = [
        "rune_ohos_discord",
        "--release",
        "--run",
        "--abi",
        "arm64-v8a",
        "--device=abc123",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let cmd = parse_ohos(&raw).unwrap();
    let CliCommand::Ohos(args) = cmd else {
        panic!("expected Ohos command")
    };
    assert_eq!(args.app, "rune_ohos_discord");
    let s = strings(&args);
    assert_eq!(s.first().map(String::as_str), Some("--app"));
    assert!(s.contains(&"--release".to_owned()));
    assert!(s.contains(&"--run".to_owned()));
    let abi_pos = s.iter().position(|a| a == "--abi").unwrap();
    assert_eq!(s[abi_pos + 1], "arm64-v8a");
    let dev_pos = s.iter().position(|a| a == "--device").unwrap();
    assert_eq!(s[dev_pos + 1], "abc123");
}

#[test]
fn ohos_parse_dedups_value_flags_and_validates_abi_and_app() {
    let raw: Vec<String> = [
        "--app",
        "demo",
        "--project",
        "/tmp/a",
        "--project",
        "/tmp/b",
        "--abi",
        "armv7",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert!(parse_ohos(&raw).is_err());

    let ok: Vec<String> = [
        "--app",
        "demo",
        "--project",
        "/tmp/a",
        "--project",
        "/tmp/b",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let CliCommand::Ohos(args) = parse_ohos(&ok).unwrap() else {
        panic!()
    };
    assert_eq!(args.values.len(), 1);
    assert_eq!(args.values[0].1, "/tmp/b");

    assert!(parse_ohos(&[]).is_ok()); // help command
    assert!(parse_ohos(&["--run".to_owned()]).is_err()); // missing app
    assert!(
        parse_ohos(&[
            "--app".to_owned(),
            "demo".to_owned(),
            "--unknown".to_owned()
        ])
        .is_err()
    );
}

#[test]
fn ohos_locate_script_walks_ancestors() {
    // Current crate's manifest dir is <repo>/crates/rune-cli -> finds repo's scripts/ohos-run.mjs.
    let repo_scripts = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("scripts")
        .join("ohos-run.mjs");
    if repo_scripts.is_file() {
        let found = locate_script_from(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert_eq!(found, repo_scripts);
    }
    assert!(locate_script_from(Path::new("/nonexistent-rune-root")).is_none());
}

#[test]
fn ohos_help_and_parse_paths_roundtrip() {
    assert!(OHOS_HELP.contains("--app"));
    let CliCommand::Help(topic) = parse_ohos(&["--help".to_owned()]).unwrap() else {
        panic!()
    };
    assert_eq!(topic.as_deref(), Some("ohos"));
    let CliCommand::Help(_) = parse_ohos(&[]).unwrap() else {
        panic!()
    };
    assert!(crate::args::is_builtin_topic("ohos"));
    assert!(crate::args::help_text(Some("ohos")).contains("rune ohos"));
}
