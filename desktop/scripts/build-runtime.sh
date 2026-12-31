#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DESKTOP_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
ROOT_DIR="$(cd "${DESKTOP_DIR}/.." && pwd)"

SKIP_MVN=0
if [[ "${1:-}" == "--skip-mvn" ]]; then
  SKIP_MVN=1
fi

if [[ "${SKIP_MVN}" -eq 0 ]]; then
  echo "[1/4] Building desktop/exporter..."
  mvn -f "${ROOT_DIR}/pom.xml" -pl desktop/exporter -am package
else
  echo "[1/4] Skipping Maven build (--skip-mvn)..."
fi

EXPORTER_JAR="${DESKTOP_DIR}/exporter/target/thesis-exporter.jar"
TEMPLATE_SRC="${ROOT_DIR}/refs/人工智能学院毕业设计文档_模板_工程化_v5.docx"
RESOURCES_DIR="${DESKTOP_DIR}/resources"
RUNTIME_DIR="${RESOURCES_DIR}/runtime"
TEMPLATES_DIR="${RESOURCES_DIR}/templates"

if [[ ! -f "${EXPORTER_JAR}" ]]; then
  echo "ERROR: Missing ${EXPORTER_JAR}" >&2
  exit 1
fi
if [[ ! -f "${TEMPLATE_SRC}" ]]; then
  echo "ERROR: Missing baseline template ${TEMPLATE_SRC}" >&2
  exit 1
fi

echo "[2/4] Copying template and exporter JAR into desktop/resources/..."
mkdir -p "${TEMPLATES_DIR}" "${RUNTIME_DIR}"
cp -f "${TEMPLATE_SRC}" "${TEMPLATES_DIR}/"
cp -f "${EXPORTER_JAR}" "${RUNTIME_DIR}/thesis-exporter.jar"

echo "[3/4] Detecting JDK modules with jdeps..."
MODULES="$(jdeps --ignore-missing-deps --multi-release 21 --print-module-deps "${EXPORTER_JAR}")"
if [[ -z "${MODULES}" ]]; then
  echo "ERROR: jdeps returned empty module list" >&2
  exit 1
fi
MODULES="${MODULES},jdk.charsets"
echo "Resolved modules: ${MODULES}"

echo "[4/4] Building trimmed JRE with jlink..."
rm -rf "${RUNTIME_DIR}/jre"
jlink \
  --add-modules "${MODULES}" \
  --strip-debug \
  --no-man-pages \
  --no-header-files \
  --compress=zip-6 \
  --output "${RUNTIME_DIR}/jre"

# jlink emits read-only legal/* files (0444), which causes incremental tauri-build copies to fail.
chmod -R u+w "${RUNTIME_DIR}/jre"

echo "Done. Runtime footprint:"
du -sh "${RUNTIME_DIR}/jre" "${RUNTIME_DIR}/thesis-exporter.jar"
