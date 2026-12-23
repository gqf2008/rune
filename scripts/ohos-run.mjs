#!/usr/bin/env node
// Build a Rune cdylib for OpenHarmony, stage it into an ArkTS/C++ host project, and
// optionally package (hvigorw), install and launch the HAP (hdc).
//
// Cross-platform (Node >= 18, no external dependencies). `--dry-run` never touches
// the filesystem or requires an SDK; `--help` prints the full option reference.

import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SCRIPT_DIR, '..');
const WINDOWS = process.platform === 'win32';
const EXE = WINDOWS ? '.exe' : '';

const ABIS = {
    'arm64-v8a': {
        rustTarget: 'aarch64-unknown-linux-ohos',
        clangTriple: 'aarch64-linux-ohos',
        shortArch: 'arm64',
    },
    x86_64: {
        rustTarget: 'x86_64-unknown-linux-ohos',
        clangTriple: 'x86_64-linux-ohos',
        shortArch: 'x86_64',
    },
};

const VALUE_FLAGS = new Set([
    'app',
    'abi',
    'template',
    'project',
    'sdk',
    'hvigor',
    'hvigor-home',
    'device',
    'bundle',
    'ability',
    'target-dir',
    'manifest-path',
    'lib-dir',
    'lib-name',
    'keystore',
    'keystore-pwd',
    'keystore-pwd-env',
    'cert',
    'profile',
    'profile-pwd',
    'profile-pwd-env',
    'profile-key-alias',
    'key-alias',
    'key-pwd',
    'key-pwd-env',
    'sign-tool',
    'test-sign',
    'java-home',
    'out-hap',
    'compatible-version',
]);
const BOOL_FLAGS = new Set(['release', 'build-only', 'package-only', 'skip-verify', 'run', 'dry-run', 'help']);
const COPY_EXCLUDES = new Set([
    '.git',
    '.hvigor',
    '.idea',
    '.preview',
    '.cxx',
    'build',
    'node_modules',
    'oh_modules',
]);

const HELP = `Usage: node scripts/ohos-run.mjs --app <crate-name> [options]

Builds a Rust cdylib for OpenHarmony/HarmonyOS NEXT, stages it into the C++ host
project, and optionally assembles, installs and launches the HAP.

Options:
  --app <crate-name>   Required Cargo package name (cdylib target; built with cargo -p)
  --abi <abi>          arm64-v8a (default) or x86_64
                       arm64-v8a -> aarch64-unknown-linux-ohos (clang aarch64-linux-ohos)
                       x86_64    -> x86_64-unknown-linux-ohos (clang x86_64-linux-ohos)
  --release            Build Cargo in release profile (default: debug)
  --template <path>    ArkTS/C++ template dir (default: ohos/template)
  --project <path>     Existing OHOS hvigor project to stage into (default: copy template
                       to <repo>/target/ohos/<crate> without deleting existing files)
  --sdk <path>         OpenHarmony / HarmonyOS SDK root (else OHOS_SDK_ROOT,
                       HARMONY_SDK_ROOT, OHOS_BASE_SDK_HOME or DEVECO_SDK_HOME)
  --hvigor <path>      hvigorw script override (else --hvigor-home/bin, $HVIGOR_HOME/bin,
                       or <project>/hvigorw[.bat/.cmd])
  --hvigor-home <dir>  Installed hvigor root containing bin/hvigorw (auto-links
                       @ohos/hvigor and @ohos/hvigor-ohos-plugin into the staged project)
  --device <serial>    hdc target serial (passes -t <serial> to hdc)
  --run                Package HAP, hdc install -r <hap>, and aa start the ability
  --bundle <name>      Bundle name override (else AppScope/app.json5 "bundleName")
  --ability <name>     Ability name override (else first ability in module.json5)
  --build-only         Compile Rust cdylib and stage the .so; skip HAP build/install
  --package-only       Skip cargo build (stage existing target .so or keep already staged
                       .so), then package HAP and run signing/verification if configured
  --target-dir <path>  Cargo target dir (else CARGO_TARGET_DIR or Cargo metadata target dir)
  --manifest-path <p> Cargo.toml of a standalone package/workspace (default: cargo -p from repo root)
  --lib-dir <path>     Override the staged native library directory
  --lib-name <name>    Override the staged .so file name
  --keystore <path>    Keystore (.p12/.jks) for hap-sign-tool sign-app post-build signing
  --keystore-pwd <pwd> Keystore password (prefer --keystore-pwd-env or autosign config)
  --keystore-pwd-env <ENV> Read keystore password from this environment variable
  --key-alias <alias>  Signing key alias (default: app.keypair.keyAlias from autosign.config
                       or "openharmony application release" for --test-sign)
  --key-pwd <pwd>      Key password (prefer --key-pwd-env or autosign config)
  --key-pwd-env <ENV>  Read key password from this environment variable
  --cert <path>        Application signing certificate chain (.pem/.cer)
  --profile <path>     Signed Provision Profile (.p7b). With --test-sign, omit to generate
                       a fresh test profile for the app bundleName via sign-profile.
  --profile-key-alias <alias>  Key alias used by sign-profile when generating a test profile
                       (default: profile.keypair.keyAlias from autosign.config or
                       "openharmony application profile release")
  --profile-pwd <pwd> / --profile-pwd-env <ENV>
                       Reserved for encrypted profile inputs (localSign hap-sign-tool
                       profiles are already CMS-signed .p7b files and need no password)
  --sign-tool <path>   Path to hap-sign-tool.jar (else SDK toolchains/lib/hap-sign-tool.jar
                       or the hapsigner dist copy)
  --test-sign <dir>    OpenHarmony public test signing dir containing OpenHarmony.p12,
                       OpenHarmonyApplication.pem, OpenHarmonyProfileRelease.pem and
                       public passwords in autosign.config (passwords are never printed
                       and never written into project JSON files)
  --java-home <dir>    JDK home for hvigor packing and hap-sign-tool (else JAVA_HOME or java on PATH)
  --compatible-version <n>  sign-app -compatibleVersion (default: compatibleSdkVersion or 19)
  --out-hap <path>     Output path for the signed HAP (default: alongside hvigor's .hap
                       with "-signed.hap" suffix)
  --skip-verify        Skip hap-sign-tool verify-app after signing
  --dry-run            Print the command plan without executing or writing files; exit 0
  --help, -h           Print this help and exit 0

Environment:
  OHOS_SDK_ROOT, HARMONY_SDK_ROOT, OHOS_BASE_SDK_HOME, DEVECO_SDK_HOME
                       SDK root candidates (OHOS_BASE_SDK_HOME is also passed to hvigor)
  HVIGOR_HOME          hvigor wrapper home (bin/hvigorw or bin/hvigorw.cmd)
  JAVA_HOME, NODE_HOME JDK for java/packing and Node for hvigor
  HDC                  Explicit path to hdc executable
  CARGO_TARGET_DIR, RUSTFLAGS
                       Preserved; target-specific cargo env and sysroot flags added per build

Notes:
  - The Cargo package must emit a cdylib (crate-type = ["cdylib"]) and is built from the
    repository root with cargo build -p <app> --target <rust-target>.
  - clang ($NDK/toolchains/llvm/bin/clang[.exe]) is passed via
    CARGO_TARGET_<TARGET>_LINKER, CC_<target> and CFLAGS_<target>; llvm-ar is set as AR.
    Link args --target=<clang-triple> and --sysroot=<NDK>/sysroot are appended via
    CARGO_TARGET_<TARGET>_RUSTFLAGS, merged with existing RUSTFLAGS.
  - Staged library location/name are matched against entry/src/main/cpp/CMakeLists.txt
    (RUNE_APP_SO_DIR, RUNE_APP_LIB and libs/ paths) and build-profile.json5 when present;
    the Rune template stages entry/libs/<abi>/lib<RUNE_APP_LIB>.so (default
    librune_app.so). Otherwise entry/src/main/cpp/libs/<arm64|x86_64>/lib<crate>.so is used.
    Pass --lib-dir/--lib-name for custom layouts.
  - OpenHarmony mode: root build-profile.json5 sets runtimeOS="OpenHarmony", minimum SDK
    compatibleSdkVersion/targetSdkVersion = 19, and compileSdkVersion for an API 26+ OpenHarmony
    SDK (default "26.0.1"). compileSdkVersion must match the installed SDK version; this script
    aligns the staged profile's compileSdkVersion to the selected --sdk version and creates an
    isolated <dir>/<fullVersion>/<component> junction view when the SDK has a flat <comp>/ layout.
  - When signing flags (--test-sign / --keystore) are given, the script runs
    hap-sign-tool sign-app on the unsigned HAP and then hap-sign-tool verify-app.
    Passwords come from --*-pwd-env env vars or public autosign*.config properties files
    next to the signing material; -keystorePwd and -keyPwd values are masked in logs.
`;

class CliError extends Error {
    constructor(message, exitCode = 2) {
        super(message);
        this.exitCode = exitCode;
    }
}

function parseArgs(argv) {
    if (argv.includes('--help') || argv.includes('-h')) {
        return { help: true };
    }
    const opts = { abi: 'arm64-v8a' };
    for (let i = 0; i < argv.length; i++) {
        const token = argv[i];
        if (!token.startsWith('--')) {
            throw new CliError(`unexpected argument '${token}' (only --flags are supported)`);
        }
        let name = token.slice(2);
        let inlineValue = null;
        const eq = name.indexOf('=');
        if (eq !== -1) {
            inlineValue = name.slice(eq + 1);
            name = name.slice(0, eq);
        }
        if (BOOL_FLAGS.has(name)) {
            if (inlineValue !== null) {
                throw new CliError(`--${name} does not take a value`);
            }
            opts[name] = true;
        } else if (VALUE_FLAGS.has(name)) {
            let value = inlineValue;
            if (value === null) {
                if (i + 1 >= argv.length || argv[i + 1].startsWith('--')) {
                    throw new CliError(`missing value for --${name}`);
                }
                value = argv[++i];
            }
            if (!value) {
                throw new CliError(`empty value for --${name}`);
            }
            opts[name] = value;
        } else {
            throw new CliError(`unknown option --${name} (use --help for usage)`);
        }
    }
    if (!opts.app) {
        throw new CliError('missing required --app <crate-name> (use --help for usage)');
    }
    if (!/^[A-Za-z0-9_-]+$/.test(opts.app)) {
        throw new CliError(`invalid --app crate name '${opts.app}' (allowed: letters, digits, -, _)`);
    }
    if (!Object.hasOwn(ABIS, opts.abi)) {
        throw new CliError(`invalid --abi '${opts.abi}' (expected arm64-v8a or x86_64)`);
    }
    if (opts['build-only'] && opts.run) {
        throw new CliError('--build-only conflicts with --run (build-only skips HAP/install)');
    }
    if (opts['build-only'] && opts['package-only']) {
        throw new CliError('--build-only conflicts with --package-only');
    }
    if (opts['profile-pwd'] && opts['profile-pwd-env']) {
        throw new CliError('pass only one of --profile-pwd or --profile-pwd-env');
    }
    return opts;
}

function isFile(p) {
    try {
        return fs.statSync(p).isFile();
    } catch {
        return false;
    }
}

function isDir(p) {
    try {
        return fs.statSync(p).isDirectory();
    } catch {
        return false;
    }
}

function readTextIfExists(p) {
    try {
        return fs.readFileSync(p, 'utf8');
    } catch {
        return null;
    }
}

function quoteDisplay(arg) {
    const s = String(arg);
    if (/^[^\s"']*$/.test(s)) return s;
    return `"${s.replace(/"/g, '\\"')}"`;
}

function printCommand(cmd, args, cwd) {
    const line = [cmd, ...args].map(quoteDisplay).join(' ');
    console.log(cwd ? `  [cwd=${cwd}] $ ${line}` : `  $ ${line}`);
}

function runCommand(
    cmd,
    args,
    { cwd = REPO_ROOT, env = process.env, dryRun = false, label = '', verbatim = false, displayArgs = null } = {},
) {
    printCommand(cmd, displayArgs || args, cwd === process.cwd() ? null : cwd);
    if (dryRun) return;
    const res = spawnSync(cmd, args, {
        cwd,
        env,
        stdio: 'inherit',
        ...(verbatim ? { windowsVerbatimArguments: true } : {}),
    });
    if (res.error) {
        throw new CliError(`${label || cmd} could not start (${res.error.message}). Command: ${cmd}`, 1);
    }
    if (res.status !== 0) {
        throw new CliError(`${label || cmd} failed with exit code ${res.status}`, 1);
    }
}

function redactJavaToolArgs(args, placeholder = '******') {
    const secretFlags = new Set(['-keystorePwd', '-keyPwd', '-issuerKeyPwd', '-profilePwd', '-userPwd']);
    const out = [];
    for (let i = 0; i < args.length; i++) {
        out.push(args[i]);
        if (secretFlags.has(args[i]) && i + 1 < args.length) {
            out.push(placeholder);
            i++;
        }
    }
    return out;
}

function findOnPath(exeBase) {
    const exts = WINDOWS ? ['.exe', '.cmd', '.bat', ''] : [''];
    for (const dir of (process.env.PATH || '').split(path.delimiter)) {
        if (!dir) continue;
        for (const ext of exts) {
            const candidate = path.join(dir, exeBase + ext);
            if (isFile(candidate)) return candidate;
        }
    }
    return null;
}

function resolveSdkRoot(opts, dryRun) {
    let raw =
        opts.sdk ||
        process.env.OHOS_SDK_ROOT ||
        process.env.HARMONY_SDK_ROOT ||
        process.env.OHOS_BASE_SDK_HOME ||
        process.env.DEVECO_SDK_HOME ||
        null;
    if (!raw) {
        if (dryRun) {
            console.log('note: no SDK root given; dry-run uses <sdk> placeholders (pass --sdk or set OHOS_SDK_ROOT).');
            return null;
        }
        throw new CliError(
            'OpenHarmony/HarmonyOS SDK root not found. Pass --sdk <path> or set OHOS_SDK_ROOT, ' +
                'HARMONY_SDK_ROOT or DEVECO_SDK_HOME (expected .../native/toolchains/llvm/bin/clang).',
            1,
        );
    }
    const sdkRoot = path.resolve(raw);
    if (!dryRun && !isDir(sdkRoot)) {
        throw new CliError(`SDK root does not exist or is not a directory: ${sdkRoot}`, 1);
    }
    return sdkRoot;
}

function ndkCandidates(sdkRoot) {
    const rels = [
        'native',
        'default/openharmony/native',
        'openharmony/native',
        'HarmonyOS-SDK/native',
        'HarmonyOS-NEXT-DB1/openharmony/native',
    ];
    // Also probe version-named SDK folders one or two levels deep (e.g. HarmonyOS-NEXT-DB5/openharmony/native).
    const extra = [];
    try {
        for (const l1 of fs.readdirSync(sdkRoot, { withFileTypes: true })) {
            if (!l1.isDirectory() || l1.isSymbolicLink()) continue;
            extra.push(`${l1.name}/openharmony/native`, `${l1.name}/native`);
            try {
                for (const l2 of fs.readdirSync(path.join(sdkRoot, l1.name), { withFileTypes: true })) {
                    if (l2.isDirectory() && !l2.isSymbolicLink()) {
                        extra.push(`${l1.name}/${l2.name}/openharmony/native`);
                    }
                }
            } catch {
                // Unreadable subfolder: skip.
            }
        }
    } catch {
        // sdkRoot not readable; static list below reports the failure clearly.
    }
    return [...new Set([...rels, ...extra])].map((rel) => path.join(sdkRoot, ...rel.split('/')));
}

function findNdk(sdkRoot, dryRun) {
    if (!sdkRoot) return null;
    const candidates = ndkCandidates(sdkRoot);
    const hasClang = (dir) => isFile(llvmToolPath(dir, 'clang'));
    const withClang = candidates.find((dir) => isDir(dir) && hasClang(dir));
    const anyDir = candidates.find((dir) => isDir(dir));
    const chosen = withClang || anyDir || null;
    if (chosen) return chosen;
    if (dryRun) return path.join(sdkRoot, 'native');
    throw new CliError(
        `OpenHarmony NDK 'native' directory not found under ${sdkRoot}. Searched:\n  ` +
            candidates.slice(0, 8).join('\n  ') +
            '\nPass the OpenHarmony SDK root (--sdk) containing native/llvm/bin or native/toolchains/llvm/bin.',
        1,
    );
}

function llvmToolPath(ndkDir, name) {
    const direct = path.join(ndkDir, 'llvm', 'bin', `${name}${EXE}`);
    if (isFile(direct)) return direct;
    const legacy = path.join(ndkDir, 'toolchains', 'llvm', 'bin', `${name}${EXE}`);
    if (isFile(legacy)) return legacy;
    // Prefer the real layout when present on disk, else default OpenHarmony 5.x layout (native/llvm/bin).
    return direct;
}

function llvmTool(ndkDir, name) {
    return llvmToolPath(ndkDir, name);
}

function hvigorWrapperNames() {
    return WINDOWS ? ['hvigorw.cmd', 'hvigorw.bat', 'hvigorw'] : ['hvigorw'];
}

function findInHvigorHome(home) {
    if (!home) return null;
    const binDir = path.join(home, 'bin');
    for (const name of hvigorWrapperNames()) {
        const candidate = path.join(binDir, name);
        if (isFile(candidate)) return candidate;
    }
    for (const name of hvigorWrapperNames()) {
        const candidate = path.join(home, name);
        if (isFile(candidate)) return candidate;
    }
    return null;
}

function findHvigorw(projectDir, opts) {
    if (opts.hvigor) return path.resolve(opts.hvigor);
    const explicitHomes = [opts['hvigor-home'], process.env.HVIGOR_HOME];
    for (const home of explicitHomes) {
        const found = findInHvigorHome(home && path.resolve(home));
        if (found) return found;
    }
    // Prefer the project's own wrapper over any machine-local default hvigor install.
    const names = WINDOWS ? ['hvigorw.bat', 'hvigorw.cmd', 'hvigorw'] : ['hvigorw'];
    for (const name of names) {
        const candidate = path.join(projectDir, name);
        if (isFile(candidate)) return candidate;
    }
    return null;
}

// Supports both <root>/node_modules/@ohos/<pkg> (public OpenHarmony hvigor) and flat
// <root>/<pkg> (DevEco Studio tools/hvigor) package layouts.
function hvigorPkgDir(hvigorRoot, pkg) {
    if (!hvigorRoot) return null;
    return firstExistingDir([
        path.join(hvigorRoot, 'node_modules', '@ohos', pkg),
        path.join(hvigorRoot, pkg),
        path.join(hvigorRoot, 'node_modules', pkg),
    ]);
}

function firstExistingDir(candidates) {
    for (const p of candidates) {
        if (p && isDir(p)) return p;
    }
    return null;
}

// Infer <hvigorHome> (containing the hvigor package) from the wrapper path or --hvigor-home.
function resolveHvigorRoot(wrapperPath, opts) {
    const homes = [];
    if (opts['hvigor-home']) homes.push(path.resolve(opts['hvigor-home']));
    if (wrapperPath) homes.push(path.resolve(path.dirname(wrapperPath), '..'));
    if (process.env.HVIGOR_HOME) homes.push(path.resolve(process.env.HVIGOR_HOME));
    for (const home of homes) {
        if (hvigorPkgDir(home, 'hvigor') && hvigorPkgDir(home, 'hvigor-ohos-plugin')) return home;
    }
    return homes[0] || null;
}

function findHdc(sdkRoot, ndkDir) {
    if (process.env.HDC) return path.resolve(process.env.HDC);
    const candidates = [];
    if (ndkDir) candidates.push(path.resolve(ndkDir, '..', 'toolchains', `hdc${EXE}`));
    if (sdkRoot) {
        candidates.push(
            path.join(sdkRoot, 'toolchains', `hdc${EXE}`),
            path.join(sdkRoot, 'default', 'openharmony', 'toolchains', `hdc${EXE}`),
            path.join(sdkRoot, 'openharmony', 'toolchains', `hdc${EXE}`),
        );
    }
    for (const candidate of candidates) {
        if (isFile(candidate)) return candidate;
    }
    return findOnPath('hdc');
}

function findDevEcoNodeHome(sdkRoot) {
    if (!sdkRoot) return null;
    const bases = [
        path.resolve(sdkRoot, '..', '..', 'tools', 'node'),
        path.resolve(sdkRoot, '..', 'tools', 'node'),
    ];
    for (const base of bases) {
        if (isFile(path.join(base, WINDOWS ? 'node.exe' : path.join('bin', 'node')))) {
            return base;
        }
    }
    return null;
}

// Strip // and /* */ comments (respecting string literals) for simple JSON5 field lookup.
function stripJson5Comments(text) {
    let out = '';
    let quote = null;
    for (let i = 0; i < text.length; i++) {
        const ch = text[i];
        const next = text[i + 1];
        if (quote) {
            out += ch;
            if (ch === '\\') {
                out += next ?? '';
                i++;
            } else if (ch === quote) {
                quote = null;
            }
        } else if (ch === '"' || ch === "'") {
            quote = ch;
            out += ch;
        } else if (ch === '/' && next === '/') {
            while (i < text.length && text[i] !== '\n') i++;
            out += '\n';
        } else if (ch === '/' && next === '*') {
            i += 2;
            while (i < text.length && !(text[i] === '*' && text[i + 1] === '/')) i++;
            i++;
        } else {
            out += ch;
        }
    }
    return out;
}

function parseBundleAndAbility(projectDir, fallbackDir, opts) {
    const readConfig = (rel) =>
        readTextIfExists(path.join(projectDir, ...rel.split('/'))) ??
        (fallbackDir ? readTextIfExists(path.join(fallbackDir, ...rel.split('/'))) : null);
    let bundle = opts.bundle || null;
    if (!bundle) {
        for (const rel of ['AppScope/app.json5', 'AppScope/app.json']) {
            const raw = readConfig(rel);
            if (raw !== null) {
                const m = stripJson5Comments(raw).match(/["']bundleName["']\s*:\s*["']([^"']+)["']/);
                if (m) {
                    bundle = m[1];
                    break;
                }
            }
        }
    }
    let ability = opts.ability || null;
    if (!ability) {
        for (const rel of ['entry/src/main/module.json5', 'entry/src/main/module.json']) {
            const raw = readConfig(rel);
            if (raw !== null) {
                const clean = stripJson5Comments(raw);
                const idx = clean.search(/["']abilities["']\s*:\s*\[/);
                const scope = idx === -1 ? clean : clean.slice(idx);
                const m = scope.match(/["']name["']\s*:\s*["']([^"']+)["']/);
                if (m) {
                    ability = m[1];
                    break;
                }
            }
        }
    }
    return { bundle, ability };
}

function expandCMakeVars(raw, cppDir, entryDir, abi) {
    return raw
        .replaceAll('${CMAKE_CURRENT_SOURCE_DIR}', cppDir)
        .replaceAll('${CMAKE_CURRENT_LIST_DIR}', cppDir)
        .replaceAll('${CMAKE_SOURCE_DIR}', path.join(entryDir, 'src', 'main'))
        .replaceAll('${OHOS_ARCH}', abi)
        .replaceAll('${CMAKE_ANDROID_ARCH_ABI}', abi)
        .replaceAll('\\', '/');
}

function resolveExpandedPath(baseDir, expandedPath) {
    if (path.win32.isAbsolute(expandedPath) || path.posix.isAbsolute(expandedPath)) {
        return path.normalize(expandedPath);
    }
    return path.resolve(baseDir, expandedPath);
}

// Inspect entry/src/main/cpp/CMakeLists.txt and build-profile.json5 to find where the
// prebuilt Rust .so is expected and what stem RUNE_APP_LIB uses.
function resolveStagePlan(projectDir, fallbackDir, appUnderscored, abiInfo, opts) {
    const readConfig = (rel) =>
        readTextIfExists(path.join(projectDir, ...rel.split('/'))) ??
        (fallbackDir ? readTextIfExists(path.join(fallbackDir, ...rel.split('/'))) : null);
    const abi = Object.keys(ABIS).find((k) => ABIS[k] === abiInfo);
    const entryDir = path.join(projectDir, 'entry');
    const cppDir = path.join(entryDir, 'src', 'main', 'cpp');
    const cmakeRaw = readConfig('entry/src/main/cpp/CMakeLists.txt') || '';

    let runeAppLib = null;
    let runeAppSoDir = null;
    for (const rel of ['entry/build-profile.json5', 'build-profile.json5']) {
        const raw = readConfig(rel);
        const mLib = raw && raw.match(/-DRUNE_APP_LIB=([^\s"'\\]+)/);
        if (mLib && !runeAppLib) runeAppLib = mLib[1];
        const mDir = raw && raw.match(/-DRUNE_APP_SO_DIR=([^\s"']+)/);
        if (mDir && !runeAppSoDir) runeAppSoDir = mDir[1];
    }
    if (cmakeRaw) {
        if (!runeAppLib) {
            const m = cmakeRaw.match(/set\s*\(\s*RUNE_APP_LIB\s+["']?([^"')\s]+)["']?/i);
            if (m) runeAppLib = m[1];
        }
        if (!runeAppSoDir) {
            const m = cmakeRaw.match(/set\s*\(\s*RUNE_APP_SO_DIR\s+["']?([^"')]+?)["']?\s+CACHE/i);
            if (m) runeAppSoDir = m[1].trim();
        }
    }

    // Directory candidates: RUNE_APP_SO_DIR first, then quoted CMake paths with libs/<arch>.
    const dirCandidates = [];
    if (runeAppSoDir) {
        const expanded = expandCMakeVars(runeAppSoDir, cppDir, entryDir, abi);
        if (!expanded.includes('${')) dirCandidates.push(resolveExpandedPath(cppDir, expanded));
    }
    for (const m of cmakeRaw.matchAll(/["']([^"']*libs\/[^"']*)["']/g)) {
        const expanded = expandCMakeVars(m[1], cppDir, entryDir, abi);
        if (expanded.includes('${')) continue;
        const noFile = expanded.endsWith('.so') ? path.posix.dirname(expanded) : expanded;
        const resolved = resolveExpandedPath(cppDir, noFile);
        if (!dirCandidates.includes(resolved)) dirCandidates.push(resolved);
    }
    const defaultLibDir = path.join(cppDir, 'libs', abiInfo.shortArch);
    const dir =
        (opts['lib-dir'] && path.resolve(opts['lib-dir'])) ||
        dirCandidates.find((d) => isDir(d)) ||
        dirCandidates[0] ||
        defaultLibDir;

    let fileName = `lib${appUnderscored}.so`;
    if (opts['lib-name']) {
        const given = opts['lib-name'];
        fileName = given.endsWith('.so') ? given : `${given.startsWith('lib') ? '' : 'lib'}${given}.so`;
    } else if (runeAppLib) {
        const expanded = expandCMakeVars(runeAppLib, cppDir, entryDir, abi);
        if (expanded.endsWith('.so')) {
            const dest = resolveExpandedPath(cppDir, expanded);
            return {
                dir: path.dirname(dest),
                fileName: path.basename(dest),
                dest,
                runeAppLib,
                cmakeFound: cmakeRaw.length > 0,
            };
        }
        const stem = expanded.replace(/\.so$/, '');
        fileName = `${stem.startsWith('lib') ? '' : 'lib'}${stem}.so`;
    }
    return {
        dir,
        fileName,
        dest: path.join(dir, fileName),
        runeAppLib,
        cmakeFound: cmakeRaw.length > 0,
    };
}

function stageTemplate(templateDir, projectDir, dryRun) {
    if (!isDir(path.join(templateDir, 'entry'))) return false;
    if (dryRun) {
        console.log(`  [dry-run] copy template ${templateDir} -> ${projectDir} (excluding build/oh_modules caches)`);
        return true;
    }
    fs.mkdirSync(projectDir, { recursive: true });
    fs.cpSync(templateDir, projectDir, {
        recursive: true,
        force: true,
        filter: (src) => !COPY_EXCLUDES.has(path.basename(src)),
    });
    return true;
}

function findHap(projectDir, preferUnsigned = false) {
    const outDir = path.join(projectDir, 'entry', 'build', 'default', 'outputs', 'default');
    if (!isDir(outDir)) return null;
    const haps = fs
        .readdirSync(outDir)
        .filter((f) => f.endsWith('.hap'))
        .map((f) => {
            const full = path.join(outDir, f);
            const stat = fs.statSync(full);
            const signed = !/unsigned/i.test(f);
            return { full, signed, mtimeMs: stat.mtimeMs };
        });
    if (!haps.length) return null;
    haps.sort((a, b) => {
        if (preferUnsigned) {
            return Number(a.signed) - Number(b.signed) || b.mtimeMs - a.mtimeMs;
        }
        return Number(b.signed) - Number(a.signed) || b.mtimeMs - a.mtimeMs;
    });
    return haps[0].full;
}

function parsePropertiesText(text) {
    const map = {};
    if (!text) return map;
    for (const rawLine of text.split(/\r?\n/)) {
        const line = rawLine.trim();
        if (!line || line.startsWith('#') || line.startsWith('!') || line.startsWith('//')) continue;
        const m = line.match(/^([^=:#\s]+)\s*(?:[=:]|\s)\s*(.*)$/);
        if (!m) continue;
        let value = m[2].trim();
        value = value.replace(/\s+\/\/.*$/, '').trim();
        map[m[1]] = value;
    }
    return map;
}

function firstExistingFile(candidates) {
    for (const p of candidates) {
        if (p && isFile(p)) return p;
    }
    return null;
}

function linkDirJunction(targetDir, linkPath, dryRun) {
    if (!targetDir || !isDir(targetDir)) return false;
    const resolvedTarget = path.resolve(targetDir);
    if (dryRun) {
        console.log(`  [dry-run] link ${linkPath} -> ${resolvedTarget}`);
        return true;
    }
    fs.mkdirSync(path.dirname(linkPath), { recursive: true });
    try {
        const st = fs.lstatSync(linkPath);
        if (st.isSymbolicLink()) {
            let existing = '';
            try {
                existing = path.resolve(fs.realpathSync(linkPath));
            } catch {
                // Broken link; replace it below.
            }
            if (existing === resolvedTarget) return true;
            // Re-point stale junction/symlink (only the link itself is unlinked, never its target).
            fs.unlinkSync(linkPath);
        } else if (st.isDirectory()) {
            return path.resolve(linkPath) === resolvedTarget;
        }
    } catch {
        // Link does not exist yet.
    }
    const type = WINDOWS ? 'junction' : 'dir';
    try {
        fs.symlinkSync(path.resolve(targetDir), linkPath, type);
        return true;
    } catch (err) {
        // Non-NTFS volumes (e.g. exFAT F:) reject junctions; callers also set NODE_PATH.
        console.log(`  note: could not create link ${linkPath} (${err.code || err.message}); using NODE_PATH fallback.`);
        return false;
    }
}

function crc32(buf) {
    let crc = 0xffffffff;
    for (let i = 0; i < buf.length; i++) {
        crc ^= buf[i];
        for (let k = 0; k < 8; k++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
    }
    return (crc ^ 0xffffffff) >>> 0;
}

function makeSolidPng(size = 64, rgba = [0x1b, 0x1f, 0x3b, 0xff]) {
    const chunk = (type, data) => {
        const len = Buffer.alloc(4);
        len.writeUInt32BE(data.length);
        const typeAndData = Buffer.concat([Buffer.from(type, 'ascii'), data]);
        const crc = Buffer.alloc(4);
        crc.writeUInt32BE(crc32(typeAndData));
        return Buffer.concat([len, typeAndData, crc]);
    };
    const ihdr = Buffer.alloc(13);
    ihdr.writeUInt32BE(size, 0);
    ihdr.writeUInt32BE(size, 4);
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    const row = Buffer.alloc(1 + size * 4);
    for (let x = 0; x < size; x++) rgba.forEach((b, i) => (row[1 + x * 4 + i] = b));
    const raw = Buffer.concat(Array.from({ length: size }, () => row));
    return Buffer.concat([
        Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
        chunk('IHDR', ihdr),
        chunk('IDAT', zlib.deflateSync(raw)),
        chunk('IEND', Buffer.alloc(0)),
    ]);
}

// Fill schema-required OpenHarmony app/ability icon, label and window defaults into the
// staged copy (never mutates ohos/template resource files).
function ensureStagedManifestDefaults(projectDir) {
    const baseRes = path.join(projectDir, 'entry', 'src', 'main', 'resources', 'base');
    const mediaDir = path.join(baseRes, 'media');
    fs.mkdirSync(mediaDir, { recursive: true });
    const png = makeSolidPng(64);
    const iconPng = path.join(mediaDir, 'app_icon.png');
    if (!isFile(iconPng)) fs.writeFileSync(iconPng, png);

    // AppScope media lookup support.
    const scopeMedia = path.join(projectDir, 'AppScope', 'resources', 'base', 'media');
    fs.mkdirSync(scopeMedia, { recursive: true });
    if (!isFile(path.join(scopeMedia, 'app_icon.png'))) fs.writeFileSync(path.join(scopeMedia, 'app_icon.png'), png);

    // app_name string entry.
    const elemDir = path.join(baseRes, 'element');
    fs.mkdirSync(elemDir, { recursive: true });
    const strPath = path.join(elemDir, 'string.json');
    let strObj = { string: [] };
    const strRaw = readTextIfExists(strPath);
    if (strRaw) {
        try {
            strObj = JSON.parse(stripJson5Comments(strRaw));
        } catch {
            strObj = { string: [] };
        }
    }
    if (!Array.isArray(strObj.string)) strObj.string = [];
    if (!strObj.string.some((e) => e && e.name === 'app_name')) {
        strObj.string.push({ name: 'app_name', value: 'RuneApp' });
    }
    fs.writeFileSync(strPath, JSON.stringify(strObj, null, 2) + '\n', 'utf8');

    // start_window_background color entry.
    const colorPath = path.join(elemDir, 'color.json');
    let colorObj = { color: [] };
    const colorRaw = readTextIfExists(colorPath);
    if (colorRaw) {
        try {
            colorObj = JSON.parse(stripJson5Comments(colorRaw));
        } catch {
            colorObj = { color: [] };
        }
    }
    if (!Array.isArray(colorObj.color)) colorObj.color = [];
    if (!colorObj.color.some((e) => e && e.name === 'start_window_background')) {
        // Match Rune's light Theme.bg (oklch(0.958, 0.004, 265)) so the splash never flashes black.
        colorObj.color.push({ name: 'start_window_background', value: '#F0F1F4' });
    }
    fs.writeFileSync(colorPath, JSON.stringify(colorObj, null, 2) + '\n', 'utf8');

    const darkElemDir = path.join(projectDir, 'entry', 'src', 'main', 'resources', 'dark', 'element');
    fs.mkdirSync(darkElemDir, { recursive: true });
    const darkColorPath = path.join(darkElemDir, 'color.json');
    if (!isFile(darkColorPath)) {
        const darkColorObj = { color: [{ name: 'start_window_background', value: '#121314' }] };
        fs.writeFileSync(darkColorPath, JSON.stringify(darkColorObj, null, 2) + '\n', 'utf8');
    }

    // AppScope/app.json5 icon + label.
    const appJsonPath = path.join(projectDir, 'AppScope', 'app.json5');
    const appRaw = readTextIfExists(appJsonPath);
    if (appRaw) {
        try {
            const appObj = JSON.parse(stripJson5Comments(appRaw));
            if (appObj.app) {
                if (!appObj.app.icon) appObj.app.icon = '$media:app_icon';
                if (!appObj.app.label) appObj.app.label = '$string:app_name';
            }
            fs.writeFileSync(appJsonPath, JSON.stringify(appObj, null, 2) + '\n', 'utf8');
        } catch {
            // Leave non-standard JSON5 untouched; schema check will report if still invalid.
        }
    }

    // entry/src/main/module.json5 ability startWindowIcon/startWindowBackground.
    const modPath = path.join(projectDir, 'entry', 'src', 'main', 'module.json5');
    const modRaw = readTextIfExists(modPath);
    if (modRaw) {
        try {
            const modObj = JSON.parse(stripJson5Comments(modRaw));
            // OpenHarmony public SDK 5.0.0 device-define only ships default.json (phone/tablet are HarmonyOS types).
            if (modObj?.module && Array.isArray(modObj.module.deviceTypes) && !modObj.module.deviceTypes.includes('default')) {
                modObj.module.deviceTypes = ['default'];
            }
            const abilities = modObj?.module?.abilities;
            if (Array.isArray(abilities)) {
                for (const ab of abilities) {
                    if (!ab.startWindowIcon) ab.startWindowIcon = '$media:app_icon';
                    if (!ab.startWindowBackground) ab.startWindowBackground = '$color:start_window_background';
                    if (!ab.icon) ab.icon = '$media:app_icon';
                    if (!ab.label) ab.label = '$string:app_name';
                }
            }
            fs.writeFileSync(modPath, JSON.stringify(modObj, null, 2) + '\n', 'utf8');
        } catch {
            // Ignore JSON5 parse failures here.
        }
    }

    // ArkTS compiler in API 12 SDK requires XComponentOptions.id when libraryname is passed.
    const indexEtsPath = path.join(projectDir, 'entry', 'src', 'main', 'ets', 'pages', 'Index.ets');
    const indexRaw = readTextIfExists(indexEtsPath);
    if (indexRaw && indexRaw.includes('libraryname')) {
        // Match `XComponent({ ... })` blocks containing libraryname without id.
        const patched = indexRaw.replace(/XComponent\(\{([^}]*)\}\)/g, (full, inner) => {
            if (inner.includes('libraryname') && !/\bid\s*:/.test(inner)) {
                return `XComponent({ id: 'rune_surface',${inner}})`;
            }
            return full;
        });
        if (patched !== indexRaw) {
            fs.writeFileSync(indexEtsPath, patched, 'utf8');
        }
    }
}

function readJson5ModelVersion(projectDir) {
    const raw = readTextIfExists(path.join(projectDir, 'oh-package.json5')) || '';
    const m = raw.match(/["']modelVersion["']\s*:\s*["']([^"']+)["']/);
    return m ? m[1] : '5.0.0';
}

function readRootSdkVersions(projectDir, templateDir) {
    const raw =
        readTextIfExists(path.join(projectDir, 'build-profile.json5')) ||
        readTextIfExists(path.join(templateDir, 'build-profile.json5')) ||
        '';
    const strField = (key) => {
        const m = raw.match(new RegExp(`["']?${key}["']?\\s*:\\s*["']([^"']+)["']`));
        if (m) return m[1];
        const n = raw.match(new RegExp(`["']?${key}["']?\\s*:\\s*(\\d+(?:\\.\\d+)*)`));
        return n ? n[1] : null;
    };
    const apiMajor = (val, fallback) => {
        if (!val) return fallback;
        const paren = val.match(/\((\d+)\)/);
        if (paren) return paren[1];
        const lead = val.match(/^(\d+)/);
        return lead ? lead[1] : fallback;
    };
    const compile = strField('compileSdkVersion');
    const compatible = strField('compatibleSdkVersion');
    const api = compile && !compile.includes('(') ? compile : apiMajor(compile, '19');
    return { api: api || '19', compatible: apiMajor(compatible, '19') };
}

// Reads the component folder version hvigor's OhLocalComponentLoader expects under <sdk.dir>:
// <dirVersion>/<component>/oh-uni-package.json, where dirVersion == component fullApiVersion.
function sdkFullDirVersion(flatBase) {
    for (const comp of ['ets', 'native', 'toolchains']) {
        const metaPath = path.join(flatBase, comp, 'oh-uni-package.json');
        const raw = readTextIfExists(metaPath);
        if (!raw) continue;
        try {
            const meta = JSON.parse(raw);
            const apiVersion = meta.apiVersion ? String(meta.apiVersion) : '';
            if (!apiVersion) continue;
            const major = Number(apiVersion.split('.')[0]);
            if (major >= 26) return String(meta.platformVersion || meta.fullApiVersion || apiVersion);
            return String(meta.fullApiVersion || apiVersion);
        } catch {
            // Try next component metadata file.
        }
    }
    return null;
}

function formatCompileSdkVersion(dirVersion) {
    return Number(String(dirVersion).split('.')[0]) < 26 ? Number(dirVersion) : String(dirVersion);
}

function findFlatSdkBase(sdkRoot) {
    const flatBases = [
        sdkRoot,
        path.join(sdkRoot, 'default', 'openharmony'),
        path.join(sdkRoot, 'openharmony'),
    ];
    return (
        flatBases.find(
            (base) =>
                isDir(path.join(base, 'native')) ||
                isDir(path.join(base, 'ets')) ||
                isDir(path.join(base, 'toolchains')),
        ) || sdkRoot
    );
}

// hvigor's OpenHarmony SDK loader resolves components at <sdk.dir>/<fullVersion>/<component>
// and rejects any component whose location differs from its metadata fullApiVersion.
// Public OpenHarmony zips and DevEco SDKs extract flat (<root>/<component>/), so build an
// isolated junction view per SDK full version (never mixing versions under one view root).
function resolveHvigorSdkHome(sdkRoot, requestedApi, projectDir, dryRun) {
    if (!sdkRoot) return { sdkHome: path.join('<sdk>', requestedApi), dirVersion: requestedApi };
    const flatBase = findFlatSdkBase(sdkRoot);
    const dirVersion = sdkFullDirVersion(flatBase) || String(requestedApi || '19');

    if (
        isFile(path.join(sdkRoot, dirVersion, 'toolchains', 'oh-uni-package.json')) ||
        isFile(path.join(sdkRoot, dirVersion, 'native', 'oh-uni-package.json')) ||
        isFile(path.join(sdkRoot, dirVersion, 'ets', 'oh-uni-package.json'))
    ) {
        return { sdkHome: sdkRoot, dirVersion };
    }
    const viewRoot = path.join(REPO_ROOT, 'target', 'ohos-sdk-views', `oh-${dirVersion}`);
    const comps = ['native', 'ets', 'js', 'toolchains', 'previewer'];
    for (const comp of comps) {
        const src = path.join(flatBase, comp);
        if (isDir(src)) {
            linkDirJunction(src, path.join(viewRoot, dirVersion, comp), dryRun);
        }
    }
    if (dryRun) {
        console.log(`  [dry-run] isolated SDK view ${viewRoot} (${dirVersion}/<comp> -> ${flatBase}/<comp>)`);
    }
    return { sdkHome: viewRoot, dirVersion };
}

function prepareProjectForHvigor(projectDir, hvigorRoot, sdkRoot, apiVersion, abi, dryRun) {
    const modelVersion = readJson5ModelVersion(projectDir);
    const hvigorDir = path.join(projectDir, 'hvigor');
    const hvigorConfigPath = path.join(hvigorDir, 'hvigor-config.json5');
    const { sdkHome, dirVersion } = resolveHvigorSdkHome(sdkRoot, apiVersion, projectDir, dryRun);

    if (dryRun) {
        console.log(`  [dry-run] ensure ${hvigorConfigPath} (modelVersion=${modelVersion}) and node_modules links`);
    } else {
        fs.mkdirSync(hvigorDir, { recursive: true });
        if (!isFile(hvigorConfigPath)) {
            fs.writeFileSync(
                hvigorConfigPath,
                JSON.stringify(
                    {
                        modelVersion,
                        dependencies: {},
                        properties: { 'hvigor.dependency.useNpm': true },
                    },
                    null,
                    2,
                ) + '\n',
            );
        } else {
            const cfgRaw = readTextIfExists(hvigorConfigPath) || '';
            const nextCfg = cfgRaw.replace(/(["']?modelVersion["']?\s*:\s*["'])([^"']+)(["'])/, `$1${modelVersion}$3`);
            if (nextCfg !== cfgRaw) {
                fs.writeFileSync(hvigorConfigPath, nextCfg, 'utf8');
                console.log(`Updated staged hvigor-config modelVersion to ${modelVersion}`);
            }
        }
        if (hvigorRoot) {
            for (const pkg of ['hvigor-ohos-plugin', 'hvigor']) {
                const pkgDir = hvigorPkgDir(hvigorRoot, pkg);
                if (pkgDir) {
                    linkDirJunction(pkgDir, path.join(projectDir, 'node_modules', '@ohos', pkg), false);
                }
            }
        }
        // Point local.properties sdk.dir at the OpenHarmony SDK (versioned view) for OpenHarmony mode.
        ensureStagedManifestDefaults(projectDir);
        // Align staged compileSdkVersion with the selected SDK's version (hvigor requires an exact match).
        const rootProfilePath = path.join(projectDir, 'build-profile.json5');
        const rootRaw = readTextIfExists(rootProfilePath);
        if (rootRaw && /["']compileSdkVersion["']?\s*:/.test(rootRaw)) {
            const formatted = JSON.stringify(formatCompileSdkVersion(dirVersion));
            const nextRoot = rootRaw.replace(/(["']?compileSdkVersion["']?\s*:\s*)([^,\n}]+)/, `$1${formatted}`);
            if (nextRoot !== rootRaw) {
                fs.writeFileSync(rootProfilePath, nextRoot, 'utf8');
                console.log(`Aligned staged compileSdkVersion to ${formatted} for OpenHarmony SDK ${dirVersion}`);
            }
        }
        const localPropsPath = path.join(projectDir, 'local.properties');
        const existing = readTextIfExists(localPropsPath) || '';
        const sdkLine = `sdk.dir=${sdkHome.replace(/\\/g, '/')}`;
        const next = /^\s*sdk\.dir\s*=.*$/m.test(existing)
            ? existing.replace(/^\s*sdk\.dir\s*=.*$/m, sdkLine)
            : `${existing.replace(/\s*$/, '')}${existing.trim() ? '\n' : ''}${sdkLine}\n`;
        fs.writeFileSync(localPropsPath, next, 'utf8');
        console.log(`Set hvigor OpenHarmony sdk.dir=${sdkHome} (OHOS_BASE_SDK_HOME matches)`);

        // Ensure staged abiFilters includes requested ABI, and prebuilt entry/libs .so override CMake duplicates.
        const modProfile = path.join(projectDir, 'entry', 'build-profile.json5');
        const modRaw = readTextIfExists(modProfile);
        if (modRaw) {
            let next = modRaw;
            if (/["']abiFilters["']\s*:\s*\[/.test(next)) {
                // Build/stage exactly one --abi per run: replace abiFilters with just that ABI so
                // CMake does not build a second ABI whose entry/libs/<arch>/*.so was never staged.
                next = next.replace(/(["']abiFilters["']\s*:\s*\[)[^\]]*(\])/, `$1"${abi}"$2`);
            }
            try {
                const obj = JSON.parse(stripJson5Comments(next));
                if (obj.buildOption && !obj.buildOption.nativeLib) {
                    obj.buildOption.nativeLib = { filter: { enableOverride: true } };
                    next = JSON.stringify(obj, null, 2) + '\n';
                }
            } catch {
                // Keep text edits only if not plain JSON.
            }
            if (next !== modRaw) fs.writeFileSync(modProfile, next, 'utf8');
        }
    }
    return sdkHome;
}

function resolveJavaHome(opts) {
    if (opts['java-home']) return path.resolve(opts['java-home']);
    if (process.env.JAVA_HOME) return process.env.JAVA_HOME;
    return '';
}

function findJavaBin(opts) {
    const javaHome = resolveJavaHome(opts);
    if (javaHome) {
        const bin = path.join(javaHome, 'bin', WINDOWS ? 'java.exe' : 'java');
        if (isFile(bin)) return { javaBin: bin, javaHome };
    }
    return { javaBin: 'java', javaHome };
}

function findSignToolJar(opts, testSignDir, sdkRoot, ndkDir) {
    if (opts['sign-tool']) return path.resolve(opts['sign-tool']);
    const kitCandidates = [];
    if (testSignDir) {
        kitCandidates.push(
            path.join(testSignDir, 'hap-sign-tool.jar'),
            path.join(testSignDir, 'dist', 'hap-sign-tool.jar'),
            path.join(testSignDir, '..', 'dist', 'hap-sign-tool.jar'),
        );
    }
    for (const root of [ndkDir ? path.resolve(ndkDir, '..') : null, sdkRoot].filter(Boolean)) {
        kitCandidates.push(
            path.join(root, 'toolchains', 'lib', 'hap-sign-tool.jar'),
            path.join(root, 'default', 'openharmony', 'toolchains', 'lib', 'hap-sign-tool.jar'),
            path.join(root, 'openharmony', 'toolchains', 'lib', 'hap-sign-tool.jar'),
        );
    }
    return firstExistingFile(kitCandidates) || kitCandidates[0] || null;
}

function runJavaJar(javaBin, javaHome, args, env, dryRun, label) {
    const runEnv = { ...env };
    if (javaHome) {
        runEnv.JAVA_HOME = javaHome;
        prependToPath(runEnv, path.join(javaHome, 'bin'));
    }
    runCommand(javaBin, args, {
        env: runEnv,
        dryRun,
        label,
        displayArgs: redactJavaToolArgs(args, dryRun ? '******' : '******'),
    });
}

function signAndVerifyHap(opts, unsignedHap, ctx) {
    const { projectDir, sdkRoot, ndkDir, templateDir, javaBin, javaHome, env, dryRun } = ctx;
    const testSignDir = opts['test-sign'] ? path.resolve(opts['test-sign']) : null;
    const kitDirs = testSignDir
        ? [
              ...new Set(
                  [testSignDir, path.join(testSignDir, 'dist'), path.join(testSignDir, '..', 'dist')].map((p) =>
                      path.resolve(p),
                  ),
              ),
          ]
        : [];

    const keystore =
        (opts.keystore && path.resolve(opts.keystore)) ||
        firstExistingFile([
            ...kitDirs.map((d) => path.join(d, 'OpenHarmony.p12')),
            testSignDir && path.join(testSignDir, 'result', 'OpenHarmony.p12'),
            testSignDir && path.join(testSignDir, 'autosign', 'result', 'OpenHarmony.p12'),
            testSignDir && path.join(testSignDir, 'OpenHarmony.jks'),
        ]);
    const certFile =
        (opts.cert && path.resolve(opts.cert)) ||
        firstExistingFile([
            ...kitDirs.map((d) => path.join(d, 'OpenHarmonyApplication.pem')),
            ...kitDirs.map((d) => path.join(d, 'app1.pem')),
            ...kitDirs.map((d) => path.join(d, 'tools', 'app1.pem')),
            testSignDir && path.join(testSignDir, 'result', 'app1.pem'),
        ]);

    // Public autosign properties (passwords live in the signing kit, never in project JSON).
    const configPaths = [];
    const addCfg = (p) => {
        if (p && !configPaths.includes(p)) configPaths.push(p);
    };
    if (testSignDir) {
        addCfg(path.join(testSignDir, 'autosign.config'));
        addCfg(path.join(testSignDir, 'autosign', 'signHap.config'));
        addCfg(path.join(testSignDir, 'autosign', 'createAppCertAndProfile.config'));
        addCfg(path.resolve(testSignDir, '..', 'autosign', 'signHap.config'));
        addCfg(path.resolve(testSignDir, '..', 'autosign', 'createAppCertAndProfile.config'));
    }
    if (keystore) addCfg(path.join(path.dirname(keystore), 'autosign.config'));
    for (const d of kitDirs) addCfg(path.join(d, 'autosign.config'));

    const props = {};
    for (const cfg of configPaths) {
        const parsed = parsePropertiesText(readTextIfExists(cfg));
        for (const [k, v] of Object.entries(parsed)) {
            if (!Object.hasOwn(props, k)) props[k] = v;
        }
    }
    const localTestCfg =
        (testSignDir && parsePropertiesText(readTextIfExists(path.join(testSignDir, 'autosign.config')))) || {};

    const lookupEnvPwd = (envName, kind) => {
        if (!envName) return undefined;
        const val = process.env[envName];
        if (val === undefined || val === '') {
            if (dryRun) return '******';
            throw new CliError(`Environment variable ${envName} for ${kind} password is not set.`, 1);
        }
        return val;
    };

    const keystorePwd =
        opts['keystore-pwd'] ||
        lookupEnvPwd(opts['keystore-pwd-env'], 'keystore') ||
        props['common.keystorePwd'] ||
        props['keystorePwd'] ||
        (dryRun ? '******' : null);
    const keyPwd =
        opts['key-pwd'] ||
        lookupEnvPwd(opts['key-pwd-env'], 'key') ||
        localTestCfg['app.keypair.keyPwd'] ||
        props['app.keypair.keyPwd'] ||
        props['common.keyPwd'] ||
        keystorePwd ||
        (dryRun ? '******' : null);
    const keyAlias =
        opts['key-alias'] ||
        localTestCfg['app.keypair.keyAlias'] ||
        (testSignDir ? 'openharmony application release' : props['app.keypair.keyAlias']) ||
        'openharmony application release';

    if (!dryRun) {
        if (!keystore || !isFile(keystore)) {
            throw new CliError(`Signing keystore not found (${keystore || 'none'}). Pass --keystore <path> or --test-sign <dir>.`, 1);
        }
        if (!certFile || !isFile(certFile)) {
            throw new CliError(`Signing certificate not found (${certFile || 'none'}). Pass --cert <path>.`, 1);
        }
        if (!keystorePwd) {
            throw new CliError(
                'Keystore password not found. Pass --keystore-pwd-env <ENV>, --keystore-pwd, or provide autosign.config with common.keystorePwd.',
                1,
            );
        }
    }

    // Locate or generate the Provision Profile (.p7b).
    const signWorkDir = path.join(projectDir, 'build', 'test-signing');
    let profileFile = opts.profile ? path.resolve(opts.profile) : null;
    if (!profileFile && testSignDir) {
        const templatePath = firstExistingFile([
            ...kitDirs.map((d) => path.join(d, 'UnsgnedReleasedProfileTemplate.json')),
            ...kitDirs.map((d) => path.join(d, 'UnsignedReleasedProfileTemplate.json')),
        ]);
        const profileCertPem = firstExistingFile(kitDirs.map((d) => path.join(d, 'OpenHarmonyProfileRelease.pem')));
        const profileKeyAlias =
            opts['profile-key-alias'] || localTestCfg['profile.keypair.keyAlias'] || 'openharmony application profile release';
        const profileKeyPwd =
            localTestCfg['profile.keypair.keyPwd'] || props['profile.keypair.keyPwd'] || props['common.keyPwd'] || keyPwd;
        const { bundle } = parseBundleAndAbility(projectDir, templateDir, opts);
        const bundleName = bundle || 'com.example.runeapp';
        const safeBundle = bundleName.replace(/[^A-Za-z0-9_.-]/g, '_');
        const profileJsonPath = path.join(signWorkDir, `${safeBundle}-profile.json`);
        profileFile = path.join(signWorkDir, `${safeBundle}-profile.p7b`);
        const nowSec = Math.floor(Date.now() / 1000);
        if (!dryRun) {
            if (!templatePath || !isFile(templatePath) || !profileCertPem) {
                throw new CliError(
                    `Cannot generate test profile: missing UnsgnedReleasedProfileTemplate.json or OpenHarmonyProfileRelease.pem under ${kitDirs.join(', ')}. Pass --profile explicitly.`,
                    1,
                );
            }
            fs.mkdirSync(signWorkDir, { recursive: true });
            const tmpl = JSON.parse(readTextIfExists(templatePath));
            tmpl.validity = { 'not-before': nowSec - 86400, 'not-after': nowSec + 5 * 365 * 86400 };
            if (tmpl['bundle-info']) tmpl['bundle-info']['bundle-name'] = bundleName;
            fs.writeFileSync(profileJsonPath, JSON.stringify(tmpl, null, 2) + '\n', 'utf8');
        }
        const signToolJar = findSignToolJar(opts, testSignDir, sdkRoot, ndkDir);
        console.log(`${dryRun ? '[dry-run] ' : ''}Generating test Provision Profile for ${bundleName}:`);
        runJavaJar(
            javaBin,
            javaHome,
            [
                '-jar',
                signToolJar || '<hap-sign-tool.jar>',
                'sign-profile',
                '-mode',
                'localSign',
                '-keyAlias',
                profileKeyAlias,
                '-keyPwd',
                profileKeyPwd || (dryRun ? '******' : ''),
                '-profileCertFile',
                profileCertPem || path.join(testSignDir, 'OpenHarmonyProfileRelease.pem'),
                '-inFile',
                profileJsonPath,
                '-signAlg',
                props['common.signAlg'] || 'SHA256withECDSA',
                '-keystoreFile',
                keystore || path.join(testSignDir, 'OpenHarmony.p12'),
                '-keystorePwd',
                keystorePwd || '******',
                '-outFile',
                profileFile,
            ],
            env,
            dryRun,
            'hap-sign-tool sign-profile',
        );
    }

    if (!dryRun && (!profileFile || !isFile(profileFile))) {
        throw new CliError(`Signed Provision Profile not found: ${profileFile || 'none'}. Pass --profile <p7b> or --test-sign <dir>.`, 1);
    }
    if (profileFile === unsignedHap) {
        throw new CliError('profile path collides with unsigned HAP path', 1);
    }

    const signToolJar = findSignToolJar(opts, testSignDir, sdkRoot, ndkDir);
    if (!dryRun && (!signToolJar || !isFile(signToolJar))) {
        throw new CliError(
            `hap-sign-tool.jar not found (looked at ${signToolJar || 'none'}). Pass --sign-tool <path-to-hap-sign-tool.jar>.`,
            1,
        );
    }

    let signedHap = opts['out-hap']
        ? path.resolve(opts['out-hap'])
        : /-unsigned\.hap$/i.test(unsignedHap)
          ? unsignedHap.replace(/-unsigned\.hap$/i, '-signed.hap')
          : unsignedHap.replace(/\.hap$/i, '') + '-signed.hap';
    if (path.resolve(signedHap) === path.resolve(unsignedHap)) {
        signedHap = path.join(path.dirname(signedHap), path.basename(signedHap, '.hap') + '-resigned.hap');
    }
    if (!dryRun) fs.mkdirSync(path.dirname(signedHap), { recursive: true });

    const compatibleVersion = opts['compatible-version'] || ctx.compatibleVersion || '19';
    const signAlg = props['common.signAlg'] || 'SHA256withECDSA';
    const signArgs = [
        '-jar',
        signToolJar || '<hap-sign-tool.jar>',
        'sign-app',
        '-mode',
        'localSign',
        '-keyAlias',
        keyAlias,
        '-appCertFile',
        certFile || '<app-cert.pem>',
        '-profileFile',
        profileFile || '<profile.p7b>',
        '-profileSigned',
        '1',
        '-inFile',
        unsignedHap,
        '-signAlg',
        signAlg,
        '-keystoreFile',
        keystore || '<keystore.p12>',
        '-keystorePwd',
        keystorePwd || '******',
        '-outFile',
        signedHap,
        '-compatibleVersion',
        String(compatibleVersion),
        '-signCode',
        '0',
    ];
    if (keyPwd) signArgs.splice(signArgs.indexOf('-appCertFile'), 0, '-keyPwd', keyPwd);

    console.log(`${dryRun ? '[dry-run] ' : ''}Signing HAP with hap-sign-tool:`);
    runJavaJar(javaBin, javaHome, signArgs, env, dryRun, 'hap-sign-tool sign-app');

    if (!opts['skip-verify']) {
        const verifyDir = path.join(path.dirname(signedHap), 'verify');
        const outCertChain = path.join(verifyDir, `${path.basename(signedHap, '.hap')}-outCertChain.cer`);
        const outProfile = path.join(verifyDir, `${path.basename(signedHap, '.hap')}-outProfile.p7b`);
        if (!dryRun) fs.mkdirSync(verifyDir, { recursive: true });
        console.log(`${dryRun ? '[dry-run] ' : ''}Verifying signed HAP:`);
        runJavaJar(
            javaBin,
            javaHome,
            [
                '-jar',
                signToolJar || '<hap-sign-tool.jar>',
                'verify-app',
                '-inFile',
                signedHap,
                '-outCertChain',
                outCertChain,
                '-outProfile',
                outProfile,
            ],
            env,
            dryRun,
            'hap-sign-tool verify-app',
        );
    }

    if (!dryRun) {
        const st = fs.statSync(signedHap);
        console.log(`Signed HAP ready: ${signedHap} (${st.size} bytes)`);
    }
    return signedHap;
}


function runHvigor(hvigorPath, args, cwd, env, dryRun) {
    if (WINDOWS && /\.(bat|cmd)$/i.test(hvigorPath)) {
        if (dryRun) {
            printCommand(hvigorPath, args, cwd);
            return;
        }
        const cmdLine = `""${hvigorPath}" ${args.map(quoteDisplay).join(' ')}"`;
        const cmdExe =
            process.env.ComSpec ||
            (process.env.SystemRoot ? path.join(process.env.SystemRoot, 'System32', 'cmd.exe') : 'cmd.exe');
        runCommand(cmdExe, ['/d', '/s', '/c', cmdLine], {
            cwd,
            env,
            dryRun,
            label: 'hvigorw',
            verbatim: true,
        });
        return;
    }
    if (!dryRun && !WINDOWS) {
        try {
            fs.accessSync(hvigorPath, fs.constants.X_OK);
        } catch {
            runCommand('sh', [hvigorPath, ...args], { cwd, env, dryRun, label: 'hvigorw (via sh)' });
            return;
        }
    }
    runCommand(hvigorPath, args, { cwd, env, dryRun, label: 'hvigorw' });
}

// Query Cargo's own workspace target_directory and cdylib target name so standalone
// --manifest-path workspaces (whose target/ lives beside their Cargo.toml rather than
// <repo>/target) and packages with a custom [lib] name resolve the exact file Cargo writes.
function resolveCargoMetadata(opts, env) {
    const args = ['metadata', '--no-deps', '--format-version', '1'];
    if (opts['manifest-path']) args.push('--manifest-path', path.resolve(opts['manifest-path']));
    const res = spawnSync('cargo', args, {
        cwd: REPO_ROOT,
        env,
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'pipe'],
    });
    if (res.error || res.status !== 0 || !res.stdout) return null;
    try {
        return JSON.parse(res.stdout);
    } catch {
        return null;
    }
}

function cargoLibTargetStem(meta, opts) {
    if (!meta || !Array.isArray(meta.packages)) return null;
    const manifest = opts['manifest-path'] ? path.resolve(opts['manifest-path']) : null;
    const norm = (p) => (WINDOWS ? path.resolve(p).toLowerCase() : path.resolve(p));
    const pkg =
        (manifest && meta.packages.find((p) => norm(p.manifest_path) === norm(manifest))) ||
        meta.packages.find((p) => p.name === opts.app);
    if (!pkg || !Array.isArray(pkg.targets)) return null;
    const target = pkg.targets.find((t) => Array.isArray(t.crate_types) && t.crate_types.includes('cdylib'));
    return target ? target.name.replace(/-/g, '_') : null;
}

function mergeFlags(...parts) {
    return parts.filter((p) => p && p.trim()).join(' ').trim();
}

function prependToPath(envObj, dir) {
    if (!dir) return;
    const key = Object.keys(envObj).find((k) => k.toLowerCase() === 'path') || 'PATH';
    envObj[key] = envObj[key] ? `${dir}${path.delimiter}${envObj[key]}` : dir;
}

function main() {
    const opts = parseArgs(process.argv.slice(2));
    if (opts.help) {
        process.stdout.write(HELP);
        return;
    }
    const dryRun = Boolean(opts['dry-run']);
    const abiInfo = ABIS[opts.abi];
    const appUnderscored = opts.app.replace(/-/g, '_');
    const profile = opts['release'] ? 'release' : 'debug';

    const repoCargoToml = path.join(REPO_ROOT, 'Cargo.toml');
    if (!dryRun && !isFile(repoCargoToml)) {
        throw new CliError(`repository Cargo.toml not found at ${repoCargoToml}`, 1);
    }

    // 1. Resolve template and staged hvigor project directory.
    const templateDir = opts.template ? path.resolve(opts.template) : path.join(REPO_ROOT, 'ohos', 'template');
    const explicitProject = opts.project ? path.resolve(opts.project) : null;
    const projectDir = explicitProject || path.join(REPO_ROOT, 'target', 'ohos', opts.app);

    if (!dryRun && explicitProject && !isDir(explicitProject)) {
        throw new CliError(`--project directory does not exist: ${explicitProject}`, 1);
    }
    if (!explicitProject) {
        if (isDir(path.join(templateDir, 'entry'))) {
            stageTemplate(templateDir, projectDir, dryRun);
        } else if (isDir(path.join(projectDir, 'entry'))) {
            if (!dryRun) console.log(`note: template ${templateDir} not found; reusing staged project ${projectDir}`);
        } else if (!dryRun) {
            throw new CliError(
                `ArkTS template not found at ${templateDir} (expected ${templateDir}/entry). ` +
                    'Pass --template <dir> or stage an existing project with --project <dir>.',
                1,
            );
        } else {
            console.log(`note: template ${templateDir} not present yet; dry-run assumes staged ${projectDir}/entry.`);
        }
    } else if (!dryRun) {
        console.log(`Staging into existing project (no template copy): ${projectDir}`);
    }

    // 2. Resolve SDK / NDK toolchain paths.
    const sdkRoot = resolveSdkRoot(opts, dryRun);
    const ndkDir = findNdk(sdkRoot, dryRun);
    const sdkDisplay = sdkRoot || '<sdk>';
    const ndkDisplay = ndkDir || path.join(sdkDisplay, 'native');
    const sysroot = path.join(ndkDisplay, 'sysroot');
    const clang = llvmTool(ndkDisplay, 'clang');
    const llvmAr = llvmTool(ndkDisplay, 'llvm-ar');

    if (!dryRun) {
        if (!isFile(clang)) {
            throw new CliError(`NDK clang not found: ${clang} (check --sdk / OHOS_SDK_ROOT layout)`, 1);
        }
        if (!isFile(llvmAr)) {
            throw new CliError(`NDK llvm-ar not found: ${llvmAr} (check OpenHarmony native toolchain install)`, 1);
        }
        if (!isDir(sysroot)) {
            throw new CliError(`NDK sysroot directory not found: ${sysroot}`, 1);
        }
    }
    if (clang.includes(' ')) {
        console.log('warning: NDK path contains spaces; RUSTFLAGS splits on whitespace, prefer an SDK path without spaces.');
    }

    // 3. Build cargo environment (linker + C compiler + sysroot link args, merging RUSTFLAGS).
    const targetUnderscored = abiInfo.rustTarget.replace(/-/g, '_');
    const cargoTargetPrefix = `CARGO_TARGET_${targetUnderscored.toUpperCase()}`;
    const env = { ...process.env };
    const targetLinkFlags = `--target=${abiInfo.clangTriple}`;
    const sysrootLinkFlags = `--sysroot=${sysroot}`;
    const extraRustFlags = `-C link-arg=${targetLinkFlags} -C link-arg=${sysrootLinkFlags} -C link-arg=-fuse-ld=lld`;

    env[`${cargoTargetPrefix}_LINKER`] = clang;
    env[`CC_${abiInfo.rustTarget}`] = clang;
    env[`CC_${targetUnderscored}`] = clang;
    env[`AR_${abiInfo.rustTarget}`] = llvmAr;
    env[`AR_${targetUnderscored}`] = llvmAr;
    env[`CFLAGS_${abiInfo.rustTarget}`] = mergeFlags(env[`CFLAGS_${abiInfo.rustTarget}`], targetLinkFlags, sysrootLinkFlags, '-fuse-ld=lld');
    env[`CFLAGS_${targetUnderscored}`] = mergeFlags(env[`CFLAGS_${targetUnderscored}`], targetLinkFlags, sysrootLinkFlags, '-fuse-ld=lld');

    // Cargo prefers CARGO_TARGET_<TRIPLE>_RUSTFLAGS over RUSTFLAGS, so fold any existing
    // RUSTFLAGS into the target-specific value to avoid dropping user flags.
    const mergedRustFlags = mergeFlags(
        process.env[`${cargoTargetPrefix}_RUSTFLAGS`],
        process.env.RUSTFLAGS,
    );
    const rustFlagsToAdd = mergedRustFlags.includes('--sysroot=') ? '' : extraRustFlags;
    env[`${cargoTargetPrefix}_RUSTFLAGS`] = mergeFlags(mergedRustFlags, rustFlagsToAdd);

    const cargoMeta = dryRun ? null : resolveCargoMetadata(opts, env);
    const targetDir = opts['target-dir']
        ? path.resolve(opts['target-dir'])
        : process.env.CARGO_TARGET_DIR
          ? path.resolve(REPO_ROOT, process.env.CARGO_TARGET_DIR)
          : cargoMeta && cargoMeta.target_directory
            ? path.resolve(cargoMeta.target_directory)
            : path.join(REPO_ROOT, 'target');
    const builtStem = cargoLibTargetStem(cargoMeta, opts) || appUnderscored;
    const builtSo = path.join(targetDir, abiInfo.rustTarget, profile, `lib${builtStem}.so`);

    const cargoArgs = ['build'];
    if (opts['manifest-path']) cargoArgs.push('--manifest-path', path.resolve(opts['manifest-path']));
    else cargoArgs.push('-p', opts.app);
    cargoArgs.push('--target', abiInfo.rustTarget);
    if (opts['release']) cargoArgs.push('--release');
    // Keep Cargo's output directory identical to `builtSo` (notably for --manifest-path workspaces).
    if (!dryRun || opts['target-dir']) cargoArgs.push('--target-dir', targetDir);

    console.log(`${dryRun ? '[dry-run] ' : ''}OpenHarmony ${opts.abi} ${profile} plan for ${opts.app}:`);
    const cargoEnvSummary = {
        [`${cargoTargetPrefix}_LINKER`]: clang,
        [`CC_${abiInfo.rustTarget}`]: clang,
        [`AR_${abiInfo.rustTarget}`]: llvmAr,
        [`CFLAGS_${abiInfo.rustTarget}`]: env[`CFLAGS_${abiInfo.rustTarget}`],
        [`${cargoTargetPrefix}_RUSTFLAGS`]: env[`${cargoTargetPrefix}_RUSTFLAGS`],
    };
    for (const [k, v] of Object.entries(cargoEnvSummary)) console.log(`  env ${k}=${v}`);

    if (!opts['package-only']) {
        try {
            runCommand('cargo', cargoArgs, { cwd: REPO_ROOT, env, dryRun, label: 'cargo build' });
        } catch (err) {
            if (err instanceof CliError) {
                err.message +=
                    `\nHint: verify the target is installed (rustup target add ${abiInfo.rustTarget}) and the NDK clang runs.`;
            }
            throw err;
        }
    }

    const stage = resolveStagePlan(projectDir, templateDir, appUnderscored, abiInfo, opts);
    console.log(`  stage ${builtSo} -> ${stage.dest}` + (stage.runeAppLib ? ` (RUNE_APP_LIB=${stage.runeAppLib})` : ''));
    if (!dryRun) {
        fs.mkdirSync(path.dirname(stage.dest), { recursive: true });
        if (isFile(builtSo)) {
            if (path.resolve(builtSo) !== path.resolve(stage.dest)) {
                fs.copyFileSync(builtSo, stage.dest);
            }
            console.log(`Staged Rust library: ${stage.dest}`);
        } else if (opts['package-only'] && isFile(stage.dest)) {
            console.log(`--package-only: keeping already staged Rust library ${stage.dest}`);
        } else {
            throw new CliError(
                `Expected cdylib not found: ${builtSo}\n` +
                    `Ensure crate '${opts.app}' has [lib] crate-type = ["cdylib"] in Cargo.toml (or pass --lib-dir / pre-stage the .so).`,
                1,
            );
        }
    }

    if (opts['build-only']) {
        console.log(`${dryRun ? '[dry-run] ' : ''}--build-only complete (skipped HAP packaging, install and launch).`);
        return;
    }

    // 4. Package HAP with hvigorw.
    const hvigorw = findHvigorw(projectDir, opts);
    if (!dryRun && !hvigorw) {
        throw new CliError(
            `hvigorw wrapper not found in ${projectDir}, --hvigor-home or $HVIGOR_HOME/bin. ` +
                'Pass --hvigor <path-to-hvigorw> or --hvigor-home <dir>.',
            1,
        );
    }
    if (!dryRun && opts.hvigor && !isFile(hvigorw)) {
        throw new CliError(`--hvigor script not found: ${hvigorw}`, 1);
    }
    const hvigorCmd = hvigorw || path.join(projectDir, WINDOWS ? 'hvigorw.cmd' : 'hvigorw');
    const hvigorRoot = resolveHvigorRoot(hvigorCmd, opts);
    const { api: apiVersion, compatible: compatibleVersion } = readRootSdkVersions(projectDir, templateDir);
    const { javaBin, javaHome } = findJavaBin(opts);
    const hvigorSdkHome = prepareProjectForHvigor(projectDir, hvigorRoot, sdkRoot, apiVersion, opts.abi, dryRun);

    const hvigorEnv = { ...env };
    if (javaHome) {
        hvigorEnv.JAVA_HOME = javaHome;
        prependToPath(hvigorEnv, path.join(javaHome, 'bin'));
    }
    if (sdkRoot) {
        hvigorEnv.OHOS_BASE_SDK_HOME = hvigorSdkHome;
        hvigorEnv.DEVECO_SDK_HOME = sdkRoot;
        hvigorEnv.OHOS_SDK_ROOT = sdkRoot;
        hvigorEnv.HARMONY_SDK_ROOT = sdkRoot;
    } else {
        hvigorEnv.OHOS_BASE_SDK_HOME = hvigorSdkHome;
        hvigorEnv.DEVECO_SDK_HOME = hvigorEnv.DEVECO_SDK_HOME || '<sdk>';
    }
    const modulePaths = [path.join(projectDir, 'node_modules')];
    if (hvigorRoot && isDir(path.join(hvigorRoot, 'node_modules'))) {
        modulePaths.push(path.join(hvigorRoot, 'node_modules'));
    }
    if (hvigorEnv.NODE_PATH) modulePaths.push(hvigorEnv.NODE_PATH);
    hvigorEnv.NODE_PATH = modulePaths.join(path.delimiter);
    if (ndkDir) hvigorEnv.OHOS_NDK_HOME = ndkDir;
    const nodeHome = process.env.NODE_HOME || findDevEcoNodeHome(sdkRoot);
    if (nodeHome && (!process.env.NODE_HOME || process.env.NODE_HOME === nodeHome)) {
        hvigorEnv.NODE_HOME = nodeHome;
        const nodeBin = WINDOWS ? nodeHome : path.join(nodeHome, 'bin');
        prependToPath(hvigorEnv, nodeBin);
    }

    const hvigorArgs = ['assembleHap', '--mode', 'module', '-p', 'product=default', '--no-daemon'];
    const buildProfileRaw =
        readTextIfExists(path.join(projectDir, 'entry', 'build-profile.json5')) ||
        readTextIfExists(path.join(templateDir, 'entry', 'build-profile.json5'));
    if (buildProfileRaw && /["']abiFilters["']/.test(buildProfileRaw) && !buildProfileRaw.includes(`"${opts.abi}"`)) {
        console.log(
            `warning: entry/build-profile.json5 abiFilters omits ${opts.abi}; staged profile sets abiFilters to ["${opts.abi}"] for this build.`,
        );
    }
    console.log(`${dryRun ? '[dry-run] ' : ''}Packaging HAP:`);
    runHvigor(hvigorCmd, hvigorArgs, projectDir, hvigorEnv, dryRun);

    const wantSign = Boolean(opts['test-sign'] || opts.keystore || opts['sign-tool'] || (opts.cert && opts.profile));
    let hapPath = null;
    if (dryRun) {
        hapPath = path.join(projectDir, 'entry', 'build', 'default', 'outputs', 'default', '<app>-default-unsigned.hap');
        if (wantSign) {
            hapPath = signAndVerifyHap(opts, hapPath, {
                projectDir,
                templateDir,
                sdkRoot,
                ndkDir,
                javaBin,
                javaHome,
                env: hvigorEnv,
                compatibleVersion,
                dryRun,
            });
        }
    } else {
        const unsignedOrBuilt = findHap(projectDir, wantSign);
        if (!unsignedOrBuilt) {
            throw new CliError(
                `No .hap found under ${path.join(projectDir, 'entry', 'build', 'default', 'outputs', 'default')}.\n` +
                    'Check the hvigor assembleHap log above for build errors.',
                1,
            );
        }
        hapPath = unsignedOrBuilt;
        if (wantSign) {
            hapPath = signAndVerifyHap(opts, unsignedOrBuilt, {
                projectDir,
                templateDir,
                sdkRoot,
                ndkDir,
                javaBin,
                javaHome,
                env: hvigorEnv,
                compatibleVersion,
                dryRun: false,
            });
        } else if (/unsigned/i.test(hapPath)) {
            console.log(`warning: HAP is unsigned (${hapPath}); hdc install requires a signed HAP (pass --test-sign <dir>).`);
        }
    }

    if (!opts.run) {
        console.log(`${dryRun ? '[dry-run] ' : ''}HAP ready: ${hapPath} (pass --run to install and launch).`);
        return;
    }

    // 5. Install and launch with hdc.
    const hdc = findHdc(sdkRoot, ndkDir) || (dryRun ? 'hdc' : null);
    if (!hdc) {
        throw new CliError(
            'hdc executable not found. Pass HDC=<path-to-hdc>, add sdk/toolchains (or openharmony/toolchains) to PATH.',
            1,
        );
    }
    if (!dryRun && process.env.HDC && !isFile(hdc)) {
        throw new CliError(`HDC path does not point to a file: ${hdc}`, 1);
    }
    const { bundle, ability } = parseBundleAndAbility(projectDir, templateDir, opts);
    if (!dryRun && (!bundle || !ability)) {
        throw new CliError(
            `Could not determine ${!bundle ? 'bundleName (AppScope/app.json5 or --bundle)' : ''} ` +
                `${!ability ? 'ability (module.json5 or --ability)' : ''}`.trim() +
                '. Pass --bundle / --ability explicitly.',
            1,
        );
    }
    const targetArgs = opts.device ? ['-t', opts.device] : [];
    console.log(`${dryRun ? '[dry-run] ' : ''}Install and launch via hdc:`);
    runCommand(hdc, [...targetArgs, 'install', '-r', hapPath], { env, dryRun, label: 'hdc install' });
    runCommand(
        hdc,
        [...targetArgs, 'shell', 'aa', 'start', '-a', ability || '<abilityName>', '-b', bundle || '<bundleName>'],
        { env, dryRun, label: 'hdc aa start' },
    );
}

try {
    main();
} catch (err) {
    console.error(`ohos-run: ${err.message || err}`);
    process.exitCode = err.exitCode || 1;
}
