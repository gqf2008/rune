"""Cross-compile rune_ohos_wechat for OpenHarmony (aarch64-unknown-linux-ohos).

Usage:
    python scripts/ohos_cross.py check  [extra cargo args]
    python scripts/ohos_cross.py build --release --lib

Environment:
    RUNE_OHOS_NDK            OHOS NDK root (required; contains llvm/bin/clang and sysroot)
    RUNE_OHOS_TC             Rust toolchain directory (optional; defaults to cargo/rustc
                             on PATH). When set, RUNE_OHOS_TOOLCHAIN names the toolchain
                             to activate (default: the 1.99.1 stable toolchain name).
    WECHAT_OHOS_TARGET_DIR   cargo target dir (default: target)
    WECHAT_OHOS_PERL_SHIM    pure-Perl module dir added via PERL5OPT (optional)
    WECHAT_OHOS_MAKE_SHIM    dir holding a `make.exe` copy of GNU make put first on PATH
    RUNE_OHOS_MAKE           make program name for openssl-src (optional; e.g. gmake)

Notes:
- OpenSSL (vendored by openssl-src for SQLCipher and wechat-profile) is configured
  and built with GNU make + a Cygwin/MSYS Perl. Configure needs Locale::Maketext::Simple,
  ExtUtils::MakeMaker and Pod::Usage, which Git-for-Windows' bundled Perl lacks; the
  shim dir (prepared by scripts/setup_ohos_perl_shim.sh) supplies them through PERL5OPT
  (PERL5LIB gets mangled by the MSYS make). A `make.exe` copy of GNU make must be
  first on PATH.
- Builds against the Rune fork with target_env = "ohos" support (../../../crates/rune).
"""
import datetime
import os
import subprocess
import sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NDK = os.environ.get("RUNE_OHOS_NDK", "")
if not NDK:
    sys.exit("RUNE_OHOS_NDK is not set (path to the OpenHarmony NDK root)")
NDK = NDK.replace("\\", "/").rstrip("/")

TC = os.environ.get("RUNE_OHOS_TC", "").replace("\\", "/").rstrip("/")
TARGET_DIR = os.environ.get("WECHAT_OHOS_TARGET_DIR", "target")
PERL_SHIM = os.environ.get("WECHAT_OHOS_PERL_SHIM", "")
MAKE_SHIM = os.environ.get("WECHAT_OHOS_MAKE_SHIM", "")

if TC:
    cargo = f"{TC}/bin/cargo.exe" if os.name == "nt" else f"{TC}/bin/cargo"
    rustc = f"{TC}/bin/rustc.exe" if os.name == "nt" else f"{TC}/bin/rustc"
else:
    cargo, rustc = "cargo", "rustc"

env = dict(os.environ)
env.update({
    "RUSTC": rustc,
    "CARGO": cargo,
    "CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_LINKER": f"{NDK}/llvm/bin/clang",
    "CC_aarch64_unknown_linux_ohos": f"{NDK}/llvm/bin/clang",
    "AR_aarch64_unknown_linux_ohos": f"{NDK}/llvm/bin/llvm-ar",
    "RANLIB_aarch64_unknown_linux_ohos": f"{NDK}/llvm/bin/llvm-ranlib",
    "CFLAGS_aarch64_unknown_linux_ohos": f"--target=aarch64-linux-ohos --sysroot={NDK}/sysroot -fuse-ld=lld",
    "CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_RUSTFLAGS": f"-C link-arg=--target=aarch64-linux-ohos -C link-arg=--sysroot={NDK}/sysroot -C link-arg=-fuse-ld=lld",
})
if TC:
    env["RUSTUP_TOOLCHAIN"] = os.environ.get(
        "RUNE_OHOS_TOOLCHAIN", "1.99.1-x86_64-pc-windows-msvc"
    )
    path_parts = [f"{TC}/bin"]
else:
    path_parts = []
path_parts.append(f"{NDK}/llvm/bin")
if MAKE_SHIM:
    path_parts.append(MAKE_SHIM)
path_parts.append(env.get("PATH", ""))
env["PATH"] = os.pathsep.join(path_parts)
if PERL_SHIM:
    env["PERL5OPT"] = f"-I{PERL_SHIM}"
if os.environ.get("RUNE_OHOS_MAKE"):
    env["MAKE"] = os.environ["RUNE_OHOS_MAKE"]

if __name__ == "__main__":
    args = sys.argv[1:] or ["check"]
    if args[0] in ("check", "build", "test") and "--target-dir" not in args:
        args = [args[0], "--target-dir", TARGET_DIR, "-j", "4"] + args[1:]
    cmd = [cargo] + args + ["--target", "aarch64-unknown-linux-ohos"]
    print("start:", datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"), "cmd:", " ".join(cmd), flush=True)
    rc = subprocess.run(cmd, cwd=REPO, env=env).returncode
    print("end:", datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"), "rc:", rc, flush=True)
    sys.exit(rc)
