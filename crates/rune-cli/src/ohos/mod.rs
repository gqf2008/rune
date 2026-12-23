//! `rune ohos` subcommand wrapping `scripts/ohos-run.mjs` (OpenHarmony cross build, staging,
//! HAP packing/signing and `hdc` install/launch).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::CliError;
use crate::args::{Command as CliCommand, split_flag, usage_fmt, value_or_next};

pub const OHOS_HELP: &str =
    "Build, package, sign, install, and launch OpenHarmony / HarmonyOS NEXT apps.

Wraps the repository's `scripts/ohos-run.mjs` via `node` with typed argument checking.

Usage:
  rune ohos <crate-name> [options]
  rune ohos --app <crate-name> [options]

Build and staging options:
  --app <crate-name>      Required Cargo package name (or pass as first positional arg)
  --abi <abi>             arm64-v8a (default) or x86_64
  --release               Build Cargo in release profile (default: debug)
  --manifest-path <p>     Cargo.toml of a standalone package/workspace
  --target-dir <dir>      Cargo target directory override
  --template <path>       ArkTS/C++ template dir (default: ohos/template)
  --project <path>        Existing OHOS hvigor project to stage into
  --lib-dir <path>        Override the staged native library directory
  --lib-name <name>       Override the staged .so file name
  --build-only            Compile Rust cdylib and stage the .so; skip HAP build/install
  --package-only          Skip cargo build; package (and optionally install) the HAP
  --dry-run               Print the command plan without executing or writing files

Device, SDK and run options:
  --run                   Package HAP, hdc install -r, and aa start the ability
  --sdk <path>            OpenHarmony SDK root (else OHOS_SDK_ROOT / DEVECO_SDK_HOME)
  --hvigor <path>         hvigorw script override
  --hvigor-home <dir>     Installed hvigor root containing bin/hvigorw
  --device <serial>       hdc target device serial
  --bundle <name>         Bundle name override (else AppScope/app.json5)
  --ability <name>        Ability name override (else first ability in module.json5)

Signing options (passed through to scripts/ohos-run.mjs):
  --keystore <path>       Keystore (.p12/.jks) for hap-sign-tool sign-app
  --keystore-pwd <pwd>    Keystore password (prefer --keystore-pwd-env)
  --keystore-pwd-env <V>  Environment variable holding the keystore password
  --key-alias <alias>     Key alias
  --key-pwd <pwd>         Key password (prefer --key-pwd-env)
  --key-pwd-env <V>       Environment variable holding the key password
  --cert <path>           Signing certificate chain (.pem/.cer)
  --profile <path>        Signed Provision Profile (.p7b)
  --profile-pwd <pwd>     Profile password (if any)
  --profile-pwd-env <V>   Environment variable for profile password
  --profile-key-alias <a> Key alias for profile generation
  --sign-tool <path>      Path to hap-sign-tool.jar
  --test-sign <dir>       OpenHarmony public test signing dir
  --java-home <dir>       JDK home for hvigor and hap-sign-tool
  --compatible-version <n>  sign-app compatibleVersion (default: min sdk / 19)
  --out-hap <path>        Output path for the signed HAP
  --skip-verify           Skip hap-sign-tool verify-app after signing

CLI options:
  --script <path>         Explicit path to scripts/ohos-run.mjs (auto-located by default)
  --node <exe>            Node.js executable (default: `node` or $RUNE_NODE)
  -h, --help              Show this help message

Examples:
  rune ohos rune_ohos_discord --release --run --device <serial>
  rune ohos --app my_app --manifest-path examples/my_app/Cargo.toml --build-only
";

const VALUE_FLAGS: &[&str] = &[
    "--abi",
    "--template",
    "--project",
    "--sdk",
    "--hvigor",
    "--hvigor-home",
    "--device",
    "--bundle",
    "--ability",
    "--target-dir",
    "--manifest-path",
    "--lib-dir",
    "--lib-name",
    "--keystore",
    "--keystore-pwd",
    "--keystore-pwd-env",
    "--cert",
    "--profile",
    "--profile-pwd",
    "--profile-pwd-env",
    "--profile-key-alias",
    "--key-alias",
    "--key-pwd",
    "--key-pwd-env",
    "--sign-tool",
    "--test-sign",
    "--java-home",
    "--out-hap",
    "--compatible-version",
];

const BOOL_FLAGS: &[&str] = &[
    "--release",
    "--build-only",
    "--package-only",
    "--skip-verify",
    "--run",
    "--dry-run",
];

/// Parsed `rune ohos` arguments (pure value type; script lookup and process spawn happen in `run`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OhosArgs {
    pub app: String,
    pub abi: Option<String>,
    pub values: Vec<(String, String)>,
    pub flags: Vec<String>,
    pub script: Option<PathBuf>,
    pub node: Option<OsString>,
}

impl OhosArgs {
    /// Ordered `scripts/ohos-run.mjs` arguments (without node or the script path).
    pub fn to_script_args(&self) -> Vec<OsString> {
        let mut out = vec![OsString::from("--app"), OsString::from(&self.app)];
        if let Some(abi) = &self.abi {
            out.push(OsString::from("--abi"));
            out.push(OsString::from(abi));
        }
        for (k, v) in &self.values {
            out.push(OsString::from(k));
            out.push(OsString::from(v));
        }
        for f in &self.flags {
            out.push(OsString::from(f));
        }
        out
    }
}

pub(crate) fn parse_ohos(args: &[String]) -> Result<CliCommand, CliError> {
    if args.is_empty() {
        return Ok(CliCommand::Help(Some("ohos".to_owned())));
    }
    let mut parsed = OhosArgs::default();
    let mut i = 0;
    while i < args.len() {
        let raw = args[i].as_str();
        let (flag, inline) = split_flag(raw);
        match flag {
            "-h" | "--help" => return Ok(CliCommand::Help(Some("ohos".to_owned()))),
            "--app" => {
                parsed.app = value_or_next(args, &mut i, "--app", inline)?.to_owned();
            }
            "--abi" => {
                let v = value_or_next(args, &mut i, "--abi", inline)?;
                if v != "arm64-v8a" && v != "x86_64" {
                    return Err(usage_fmt(format_args!(
                        "invalid --abi '{v}'; expected `arm64-v8a` or `x86_64`"
                    )));
                }
                parsed.abi = Some(v.to_owned());
            }
            "--script" => {
                let v = value_or_next(args, &mut i, "--script", inline)?;
                parsed.script = Some(PathBuf::from(v));
            }
            "--node" => {
                let v = value_or_next(args, &mut i, "--node", inline)?;
                if v.is_empty() {
                    return Err(usage_fmt(format_args!("--node must not be empty")));
                }
                parsed.node = Some(OsString::from(v));
            }
            _ if flag.starts_with('-') => {
                if BOOL_FLAGS.contains(&flag) {
                    if inline.is_some() {
                        return Err(usage_fmt(format_args!("{flag} does not take a value")));
                    }
                    if !parsed.flags.iter().any(|f| f == flag) {
                        parsed.flags.push(flag.to_owned());
                    }
                } else if VALUE_FLAGS.contains(&flag) {
                    let v = value_or_next(args, &mut i, flag, inline)?;
                    parsed.values.retain(|(k, _)| k != flag);
                    parsed.values.push((flag.to_owned(), v.to_owned()));
                } else {
                    return Err(usage_fmt(format_args!(
                        "unknown `rune ohos` option '{flag}'; run `rune help ohos`"
                    )));
                }
            }
            _ => {
                if parsed.app.is_empty() {
                    parsed.app = raw.to_owned();
                } else {
                    return Err(usage_fmt(format_args!(
                        "unexpected extra positional argument '{raw}'"
                    )));
                }
            }
        }
        i += 1;
    }
    if parsed.app.trim().is_empty() {
        return Err(usage_fmt(format_args!(
            "`rune ohos` requires --app <crate-name> (or a leading crate name)"
        )));
    }
    // Emit `--key value` flags under their full `--` spelling when building the script argv.
    Ok(CliCommand::Ohos(parsed))
}

/// Locates `scripts/ohos-run.mjs` walking up from `start_dir`.
pub fn locate_script_from(start_dir: &Path) -> Option<PathBuf> {
    for dir in start_dir.ancestors() {
        let candidate = dir.join("scripts").join("ohos-run.mjs");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn resolve_script(explicit: Option<&PathBuf>) -> Result<PathBuf, CliError> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(p.clone());
        }
        return Err(CliError::new(format!(
            "--script {} does not exist",
            p.display()
        )));
    }
    if let Ok(env_path) = std::env::var("RUNE_OHOS_SCRIPT") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Ok(p);
        }
    }
    let cwd = std::env::current_dir()
        .map_err(|e| CliError::new(format!("cannot read current dir: {e}")))?;
    locate_script_from(&cwd)
        .or_else(|| locate_script_from(Path::new(env!("CARGO_MANIFEST_DIR"))))
        .ok_or_else(|| CliError::new(
            "cannot locate scripts/ohos-run.mjs from current directory or repo ancestors; pass --script <path>"
        ))
}

pub fn run(args: &OhosArgs) -> Result<(), CliError> {
    let script = resolve_script(args.script.as_ref())?;
    let node: OsString = args
        .node
        .clone()
        .or_else(|| std::env::var_os("RUNE_NODE"))
        .unwrap_or_else(|| OsString::from("node"));
    let argv = args.to_script_args();
    let mut cmd = Command::new(&node);
    cmd.arg(&script).args(&argv);
    let status = cmd.status().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            CliError::new(format!(
                "failed to launch `{}`: Node.js not found on PATH; install Node.js or pass --node <exe>",
                Path::new(&node).display()
            ))
        } else {
            CliError::new(format!("failed to launch `{}`: {e}", Path::new(&node).display()))
        }
    })?;
    if status.success() {
        return Ok(());
    }
    let code = status.code().unwrap_or(1);
    Err(CliError {
        message: format!("ohos-run.mjs exited with status {code}"),
        exit_code: code,
    })
}

#[cfg(test)]
mod tests;
