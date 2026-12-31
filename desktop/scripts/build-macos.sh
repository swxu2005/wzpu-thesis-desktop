#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DESKTOP_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

SKIP_RUNTIME=0
if [[ "${1:-}" == "--skip-runtime" ]]; then
  SKIP_RUNTIME=1
  shift
fi

if [[ "${SKIP_RUNTIME}" -eq 0 ]]; then
  "${SCRIPT_DIR}/build-runtime.sh"
fi

echo "[build-macos] Building Tauri macOS bundle (.app / .dmg)..."
(
  cd "${DESKTOP_DIR}/src-tauri"
  "${DESKTOP_DIR}/frontend/node_modules/.bin/tauri" build "$@"
)

echo "[build-macos] Build complete. Bundles:"
ls -lh "${DESKTOP_DIR}/src-tauri/target/release/bundle/macos/" 2>/dev/null || true
ls -lh "${DESKTOP_DIR}/src-tauri/target/release/bundle/dmg/" 2>/dev/null || true
