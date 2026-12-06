#!/usr/bin/env bash
set -euo pipefail

# Packages a release build of twir-desktop with Velopack (`vpk`).
# Requires: `cargo` and `vpk` (`dotnet tool update -g vpk`).
#
# Usage:
#   ./scripts/pack-velopack.sh [version] [output-dir]
# Example:
#   ./scripts/pack-velopack.sh 0.1.0 ./Releases
#
# When S3 is configured, upload the generated directory with:
#   vpk upload s3 --outputDir ./Releases --bucket <BUCKET> --region <REGION> --endpoint <ENDPOINT>

VERSION="${1:-$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')}"
OUT_DIR="${2:-./Releases}"
PACK_DIR="./target/velopack-stage"

cargo build --release

rm -rf "$PACK_DIR"
mkdir -p "$PACK_DIR" "$OUT_DIR"

OS="$(uname -s)"
case "$OS" in
  Linux*)
    cp target/release/twir-desktop "$PACK_DIR/twir-desktop"
    vpk "[linux]" pack \
      --packId TwirDesktop \
      --packVersion "$VERSION" \
      --packDir "$PACK_DIR" \
      --mainExe twir-desktop \
      --packTitle "Twir Desktop" \
      --outputDir "$OUT_DIR"
    ;;
  Darwin*)
    cp target/release/twir-desktop "$PACK_DIR/twir-desktop"
    vpk "[osx]" pack \
      --packId TwirDesktop \
      --packVersion "$VERSION" \
      --packDir "$PACK_DIR" \
      --mainExe twir-desktop \
      --packTitle "Twir Desktop" \
      --outputDir "$OUT_DIR"
    ;;
  MINGW*|MSYS*|CYGWIN*)
    cp target/release/twir-desktop.exe "$PACK_DIR/twir-desktop.exe"
    vpk "[win]" pack \
      --packId TwirDesktop \
      --packVersion "$VERSION" \
      --packDir "$PACK_DIR" \
      --mainExe twir-desktop.exe \
      --packTitle "Twir Desktop" \
      --outputDir "$OUT_DIR"
    ;;
  *)
    echo "Unsupported OS: $OS" >&2
    exit 1
    ;;
esac

echo "Velopack release v$VERSION packaged into $OUT_DIR"
