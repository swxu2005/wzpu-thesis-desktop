#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "Usage: $0 <target-repo-dir>" >&2
  echo "Example: $0 ../wzpu-thesis-desktop-ci" >&2
  exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DESKTOP_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
ROOT_DIR="$(cd "${DESKTOP_DIR}/.." && pwd)"
TARGET_DIR="$1"

mkdir -p "${TARGET_DIR}"
TARGET_DIR="$(cd "${TARGET_DIR}" && pwd)"

if [[ "${TARGET_DIR}" == "${ROOT_DIR}" || "${TARGET_DIR}" == "${ROOT_DIR}/"* ]]; then
  echo "ERROR: Target directory must be outside the main repository (${ROOT_DIR})." >&2
  exit 1
fi

# Clean previous exported files while preserving .git/ so remotes and history stay intact.
find "${TARGET_DIR}" -mindepth 1 -maxdepth 1 ! -name ".git" -exec rm -rf {} +

mkdir -p "${TARGET_DIR}/.github/workflows" \
         "${TARGET_DIR}/common" \
         "${TARGET_DIR}/refs" \
         "${TARGET_DIR}/desktop"

# 1. Minimal root pom.xml registering ONLY desktop-required Maven modules.
cat > "${TARGET_DIR}/pom.xml" <<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<project xmlns="http://maven.apache.org/POM/4.0.0"
         xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
         xsi:schemaLocation="http://maven.apache.org/POM/4.0.0 https://maven.apache.org/xsd/maven-4.0.0.xsd">
    <modelVersion>4.0.0</modelVersion>

    <parent>
        <groupId>org.springframework.boot</groupId>
        <artifactId>spring-boot-starter-parent</artifactId>
        <version>4.2.0</version>
        <relativePath/>
    </parent>

    <groupId>cn.edu.wzpt</groupId>
    <artifactId>thesis-system-parent</artifactId>
    <version>0.1.0-SNAPSHOT</version>
    <packaging>pom</packaging>

    <properties>
        <java.version>21</java.version>
        <docx4j.version>11.5.14</docx4j.version>
    </properties>

    <modules>
        <module>common/thesis-core</module>
        <module>desktop/exporter</module>
    </modules>
</project>
XML

# 2. Minimal .gitignore
cat > "${TARGET_DIR}/.gitignore" <<'EOF'
.DS_Store
target/
node_modules/
dist/
/desktop/resources/runtime/
/desktop/resources/templates/*.docx
/desktop/src-tauri/target/
/desktop/src-tauri/gen/
EOF

# 3. Copy ONLY common/thesis-core and common/editor-core (no build outputs or China mirror lockfiles)
rsync -a --exclude 'target/' --exclude '.DS_Store' \
  "${ROOT_DIR}/common/thesis-core" "${TARGET_DIR}/common/"
rsync -a --exclude 'node_modules/' --exclude 'package-lock.json' --exclude '.DS_Store' \
  "${ROOT_DIR}/common/editor-core" "${TARGET_DIR}/common/"

# 4. Copy ONLY the baseline DOCX template(s) declared in desktop/resources/config/app.json
python3 - "${DESKTOP_DIR}/resources/config/app.json" "${ROOT_DIR}/refs" "${TARGET_DIR}/refs" <<'PY'
import json, pathlib, shutil, sys
cfg = json.loads(pathlib.Path(sys.argv[1]).read_text("utf-8"))
refs_src = pathlib.Path(sys.argv[2])
refs_dst = pathlib.Path(sys.argv[3])
for tpl in cfg.get("templates", []):
    name = pathlib.Path(tpl["path"]).name
    src = refs_src / name
    if not src.is_file():
        raise SystemExit(f"Missing baseline template in refs/: {src}")
    shutil.copy2(src, refs_dst / name)
PY

# 5. Copy desktop/ source (excluding local build artifacts and npmmirror package-lock.json)
rsync -a \
  --exclude 'exporter/target/' \
  --exclude 'frontend/node_modules/' \
  --exclude 'frontend/dist/' \
  --exclude 'frontend/package-lock.json' \
  --exclude 'src-tauri/target/' \
  --exclude 'src-tauri/gen/' \
  --exclude 'resources/runtime/' \
  --exclude 'resources/templates/*.docx' \
  --exclude '.DS_Store' \
  "${DESKTOP_DIR}/" "${TARGET_DIR}/desktop/"

# 6. Install GitHub Actions workflow
cp -f "${SCRIPT_DIR}/github-build-desktop.yml" "${TARGET_DIR}/.github/workflows/build-desktop.yml"

echo "Standalone desktop build repo prepared at: ${TARGET_DIR}"
echo "Total size (excluding .git):"
du -sh --exclude=.git "${TARGET_DIR}" 2>/dev/null || du -sh "${TARGET_DIR}"
echo "Top-level contents:"
ls -la "${TARGET_DIR}"
