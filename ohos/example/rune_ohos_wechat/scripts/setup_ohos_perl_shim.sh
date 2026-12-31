#!/usr/bin/env bash
# Prepares the pure-Perl module shim and make.exe shim used when openssl-src builds
# OpenSSL for OpenHarmony on Windows with Git-for-Windows' MSYS Perl.
#
# Required: STRAWBERRY_PERL_LIB (the lib/ directory of a Strawberry Perl install,
# which ships ExtUtils, Locale::Maketext::Simple and Pod::Usage).
# Optional: WECHAT_OHOS_PERL_SHIM / WECHAT_OHOS_MAKE_SHIM (output dirs, default
# under ./target).
set -euo pipefail
cd "$(dirname "$0")/.."
SHIM="${WECHAT_OHOS_PERL_SHIM:-$PWD/target/ohos-perl-shim}"
MAKE_SHIM="${WECHAT_OHOS_MAKE_SHIM:-$PWD/target/ohos-bin}"
STRAWBERRY_PERL_LIB="${STRAWBERRY_PERL_LIB:?set STRAWBERRY_PERL_LIB to Strawberry Perl's perl/lib dir}"
mkdir -p "$SHIM/ExtUtils" "$SHIM/Locale/Maketext" "$SHIM/Pod" "$MAKE_SHIM"
cp "$STRAWBERRY_PERL_LIB/Locale/Maketext/Simple.pm" "$SHIM/Locale/Maketext/Simple.pm"
cp -r "$STRAWBERRY_PERL_LIB/ExtUtils/"* "$SHIM/ExtUtils/"
cp -r "$STRAWBERRY_PERL_LIB/Pod/"* "$SHIM/Pod/"
cp "${STRAWBERRY_PERL_LIB%/lib}/c/bin/gmake.exe" "$MAKE_SHIM/make.exe"
echo "perl shim: $SHIM ; make shim: $MAKE_SHIM/make.exe"
