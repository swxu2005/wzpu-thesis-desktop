use chrono::{Datelike, Local};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_IMAGE_DIMENSION: u32 = 8_192;
pub const MAX_IMAGE_PIXELS: u64 = 25_000_000;
const MAX_RECENT_WORKSPACES: usize = 20;
const MAX_REMARK_CHARS: usize = 500;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);
static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceManifest {
    pub workspace_version: u32,
    pub next_version_no: u32,
    pub active_version_no: u32,
    pub versions: Vec<VersionMeta>,
    #[serde(default)]
    pub assets: BTreeMap<String, AssetMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionMeta {
    pub version_no: u32,
    pub file: String,
    pub status: String,
    #[serde(default)]
    pub remark: Option<String>,
    pub created_at: String,
    pub last_saved_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetMeta {
    pub file: String,
    pub original_name: String,
    pub media_type: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedVersion {
    pub meta: VersionMeta,
    pub document: Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceState {
    pub workspace_path: String,
    pub active_version_no: u32,
    pub versions: Vec<VersionMeta>,
    pub current_version: LoadedVersion,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveVersionResult {
    pub last_saved_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedAsset {
    pub asset_id: String,
    pub media_type: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupAssetsResult {
    pub removed_count: usize,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedTemplateEntry {
    pub id: String,
    pub name: String,
    pub file: String,
    pub original_file_name: String,
    pub imported_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UserPrefs {
    #[serde(default)]
    pub recent_workspaces: Vec<RecentWorkspaceEntry>,
    #[serde(default)]
    pub selected_template_id: Option<String>,
    #[serde(default)]
    pub imported_templates: Vec<ImportedTemplateEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentWorkspaceEntry {
    pub path: String,
    pub title: String,
    pub last_opened_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentWorkspaceView {
    pub path: String,
    pub title: String,
    pub last_opened_at: String,
    pub exists: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    pub media_type: &'static str,
    pub ext: &'static str,
    pub width: u32,
    pub height: u32,
}

pub fn now_iso() -> String {
    Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

pub fn is_valid_asset_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.len() < 2 || bytes.len() > 40 {
        return false;
    }
    if !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

fn to_base36(mut value: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if value == 0 {
        return "0".to_string();
    }
    let mut chars = Vec::new();
    while value > 0 {
        chars.push(DIGITS[(value % 36) as usize] as char);
        value /= 36;
    }
    chars.into_iter().rev().collect()
}

pub fn generate_id(prefix: &str) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(millis);
    hasher.write_u64(seq);
    let random = to_base36(hasher.finish());
    let suffix = &random[..random.len().min(6)];
    format!("{prefix}{}{suffix}", to_base36(millis))
}

pub fn write_atomic(target: &Path, data: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("无效的目标文件路径：{}", target.display()))?;
    fs::create_dir_all(parent)
        .map_err(|err| format!("无法创建目录 {}：{err}", parent.display()))?;

    let pid = std::process::id();
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(".thesis-tmp-{pid}-{seq}.tmp");
    let tmp_path = parent.join(tmp_name);

    let write_result = (|| -> Result<(), String> {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp_path)
            .map_err(|err| format!("无法创建临时文件：{err}"))?;
        file.write_all(data)
            .map_err(|err| format!("写入文件失败：{err}"))?;
        file.sync_all()
            .map_err(|err| format!("刷新文件到磁盘失败：{err}"))?;
        drop(file);
        fs::rename(&tmp_path, target)
            .map_err(|err| format!("保存文件 {} 失败：{err}", target.display()))?;
        Ok(())
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_result
}

pub fn write_json_atomic<T: Serialize>(target: &Path, value: &T) -> Result<(), String> {
    let bytes =
        serde_json::to_vec_pretty(value).map_err(|err| format!("序列化 JSON 失败：{err}"))?;
    write_atomic(target, &bytes)
}

pub fn resolve_subdir_file(
    workspace_dir: &Path,
    subdir: &str,
    relative_file: &str,
) -> Result<PathBuf, String> {
    let rel = Path::new(relative_file);
    if rel.is_absolute() {
        return Err(format!("文件路径越界：{relative_file}"));
    }
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(name) => parts.push(name),
            _ => return Err(format!("文件路径包含非法片段：{relative_file}")),
        }
    }
    if parts.len() != 2 || parts[0] != subdir {
        return Err(format!("文件必须位于 {subdir}/ 目录下：{relative_file}"));
    }
    Ok(workspace_dir.join(parts[0]).join(parts[1]))
}

pub fn inspect_image(bytes: &[u8]) -> Result<ImageInfo, String> {
    if bytes.is_empty() {
        return Err("图片文件内容为空".to_string());
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("图片体积不能超过 10MB".to_string());
    }

    let info = if bytes.len() >= 24 && bytes[0..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    {
        if &bytes[12..16] != b"IHDR" {
            return Err("PNG 文件头损坏，缺少 IHDR 信息".to_string());
        }
        let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        ImageInfo {
            media_type: "image/png",
            ext: "png",
            width,
            height,
        }
    } else if bytes.len() >= 4 && bytes[0..3] == [0xFF, 0xD8, 0xFF] {
        let (width, height) = parse_jpeg_dimensions(bytes)?;
        ImageInfo {
            media_type: "image/jpeg",
            ext: "jpg",
            width,
            height,
        }
    } else {
        return Err("仅支持 PNG 或 JPEG 格式的图片文件".to_string());
    };

    if info.width < 1
        || info.height < 1
        || info.width > MAX_IMAGE_DIMENSION
        || info.height > MAX_IMAGE_DIMENSION
        || (info.width as u64) * (info.height as u64) > MAX_IMAGE_PIXELS
    {
        return Err(format!(
            "图片分辨率超出允许范围（{}×{}，上限 8192×8192 且总像素不超过 2500 万）",
            info.width, info.height
        ));
    }

    Ok(info)
}

fn parse_jpeg_dimensions(bytes: &[u8]) -> Result<(u32, u32), String> {
    let mut pos = 2usize;
    while pos < bytes.len() {
        while pos < bytes.len() && bytes[pos] != 0xFF {
            pos += 1;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;

        // Standalone markers without payload length.
        if marker == 0x00 || marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
            if marker == 0xD9 {
                break;
            }
            continue;
        }

        if pos + 2 > bytes.len() {
            break;
        }
        let segment_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if segment_len < 2 || pos + segment_len > bytes.len() {
            return Err("JPEG 文件结构损坏".to_string());
        }

        let is_sof = matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        );
        if is_sof {
            if segment_len < 7 {
                return Err("JPEG 帧头长度无效".to_string());
            }
            let height = u16::from_be_bytes([bytes[pos + 3], bytes[pos + 4]]) as u32;
            let width = u16::from_be_bytes([bytes[pos + 5], bytes[pos + 6]]) as u32;
            return Ok((width, height));
        }

        if marker == 0xDA {
            break;
        }
        pos += segment_len;
    }
    Err("无法从 JPEG 文件中读取有效尺寸信息".to_string())
}

fn initial_thesis_document() -> Value {
    let now = Local::now();
    let intro_id = generate_id("sec_");
    let summary_id = generate_id("sec_");
    json!({
        "schemaVersion": 2,
        "metadata": {
            "title": "",
            "students": [
                { "name": "", "studentId": "" }
            ],
            "className": "",
            "major": "",
            "advisor": { "name": "", "title": "" },
            "submission": {
                "year": now.year(),
                "month": now.month()
            }
        },
        "frontMatter": {
            "foreword": { "type": "doc", "content": [{ "type": "paragraph", "content": [] }] },
            "abstractText": { "type": "doc", "content": [{ "type": "paragraph", "content": [] }] },
            "keywords": []
        },
        "body": {
            "type": "doc",
            "content": [
                {
                    "type": "heading",
                    "attrs": { "id": intro_id, "level": 1 },
                    "content": [{ "type": "text", "text": "绪论" }]
                },
                { "type": "paragraph", "content": [] },
                {
                    "type": "heading",
                    "attrs": { "id": summary_id, "level": 1 },
                    "content": [{ "type": "text", "text": "毕业设计小结" }]
                },
                { "type": "paragraph", "content": [] }
            ]
        },
        "backMatter": {
            "acknowledgements": { "type": "doc", "content": [{ "type": "paragraph", "content": [] }] },
            "references": []
        },
        "assets": []
    })
}

fn sorted_versions(versions: &[VersionMeta]) -> Vec<VersionMeta> {
    let mut list = versions.to_vec();
    list.sort_by(|a, b| b.version_no.cmp(&a.version_no));
    list
}

pub fn extract_document_title(doc: &Value) -> String {
    doc.pointer("/metadata/title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("未命名毕业设计")
        .to_string()
}

pub fn read_manifest(workspace_dir: &Path) -> Result<WorkspaceManifest, String> {
    let manifest_path = workspace_dir.join("workspace.json");
    if !manifest_path.is_file() {
        return Err("所选文件夹不是有效的论文工作区（缺少 workspace.json）".to_string());
    }
    let raw = fs::read_to_string(&manifest_path)
        .map_err(|err| format!("无法读取 workspace.json：{err}"))?;
    let manifest: WorkspaceManifest = serde_json::from_str(&raw)
        .map_err(|err| format!("workspace.json 格式损坏：{err}"))?;
    if manifest.workspace_version != 1 {
        return Err(format!(
            "不支持的工作区版本：{}（当前支持版本 1）",
            manifest.workspace_version
        ));
    }
    if manifest.versions.is_empty() {
        return Err("工作区中没有任何论文版本".to_string());
    }
    for version in &manifest.versions {
        resolve_subdir_file(workspace_dir, "versions", &version.file)?;
    }
    for (asset_id, meta) in &manifest.assets {
        if !is_valid_asset_id(asset_id) {
            return Err(format!("工作区存在非法图片 ID：{asset_id}"));
        }
        resolve_subdir_file(workspace_dir, "assets", &meta.file)?;
    }
    Ok(manifest)
}

fn read_version_doc(workspace_dir: &Path, meta: &VersionMeta) -> Result<Value, String> {
    let path = resolve_subdir_file(workspace_dir, "versions", &meta.file)?;
    if !path.is_file() {
        return Err(format!("缺少版本文件：{}", meta.file));
    }
    let raw =
        fs::read_to_string(&path).map_err(|err| format!("无法读取版本文件 {}：{err}", meta.file))?;
    serde_json::from_str(&raw).map_err(|err| format!("版本文件 {} JSON 格式无效：{err}", meta.file))
}

fn is_ignored_os_file(name: &std::ffi::OsStr) -> bool {
    matches!(
        name.to_str(),
        Some(".DS_Store" | "Thumbs.db" | "desktop.ini")
    )
}

pub fn canonicalize_clean(path: &Path) -> std::io::Result<PathBuf> {
    let canonical = fs::canonicalize(path)?;
    #[cfg(windows)]
    {
        let text = canonical.to_string_lossy();
        if let Some(stripped) = text.strip_prefix(r"\\?\") {
            if let Some(unc) = stripped.strip_prefix(r"UNC\") {
                return Ok(PathBuf::from(format!(r"\\{unc}")));
            }
            return Ok(PathBuf::from(stripped));
        }
    }
    Ok(canonical)
}

pub fn create_workspace(dir: &Path) -> Result<(PathBuf, WorkspaceState), String> {
    if !dir.is_dir() {
        return Err(format!("所选目录不存在：{}", dir.display()));
    }
    let canonical = canonicalize_clean(dir)
        .map_err(|err| format!("无法访问所选目录 {}：{err}", dir.display()))?;

    if canonical.join("workspace.json").exists() {
        return Err("该目录已是论文工作区，请选择“打开已有工作区”".to_string());
    }

    let entries = fs::read_dir(&canonical).map_err(|err| format!("无法读取目录内容：{err}"))?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("读取目录项失败：{err}"))?;
        if !is_ignored_os_file(&entry.file_name()) {
            return Err(
                "所选目录非空，请选择空文件夹或在目标位置新建一个专用子文件夹作为论文工作区"
                    .to_string(),
            );
        }
    }

    fs::create_dir_all(canonical.join("versions"))
        .map_err(|err| format!("无法创建 versions 目录：{err}"))?;
    fs::create_dir_all(canonical.join("assets"))
        .map_err(|err| format!("无法创建 assets 目录：{err}"))?;

    let now = now_iso();
    let v1_meta = VersionMeta {
        version_no: 1,
        file: "versions/v1.json".to_string(),
        status: "DRAFT".to_string(),
        remark: Some("初始版本".to_string()),
        created_at: now.clone(),
        last_saved_at: now,
    };
    let doc = initial_thesis_document();
    write_json_atomic(&canonical.join(&v1_meta.file), &doc)?;

    let manifest = WorkspaceManifest {
        workspace_version: 1,
        next_version_no: 2,
        active_version_no: 1,
        versions: vec![v1_meta.clone()],
        assets: BTreeMap::new(),
    };
    write_json_atomic(&canonical.join("workspace.json"), &manifest)?;

    let state = WorkspaceState {
        workspace_path: canonical.to_string_lossy().to_string(),
        active_version_no: 1,
        versions: sorted_versions(&manifest.versions),
        current_version: LoadedVersion {
            meta: v1_meta,
            document: doc,
        },
    };
    Ok((canonical, state))
}

pub fn open_workspace(dir: &Path) -> Result<(PathBuf, WorkspaceState), String> {
    if !dir.is_dir() {
        return Err(format!("工作区文件夹不存在：{}", dir.display()));
    }
    let canonical = canonicalize_clean(dir)
        .map_err(|err| format!("无法访问工作区目录 {}：{err}", dir.display()))?;
    let mut manifest = read_manifest(&canonical)?;

    let active_meta = manifest
        .versions
        .iter()
        .find(|v| v.version_no == manifest.active_version_no)
        .cloned()
        .or_else(|| {
            manifest
                .versions
                .iter()
                .max_by_key(|v| v.version_no)
                .cloned()
        })
        .ok_or_else(|| "工作区中没有任何可用版本".to_string())?;

    if manifest.active_version_no != active_meta.version_no {
        manifest.active_version_no = active_meta.version_no;
        write_json_atomic(&canonical.join("workspace.json"), &manifest)?;
    }

    let document = read_version_doc(&canonical, &active_meta)?;
    let state = WorkspaceState {
        workspace_path: canonical.to_string_lossy().to_string(),
        active_version_no: active_meta.version_no,
        versions: sorted_versions(&manifest.versions),
        current_version: LoadedVersion {
            meta: active_meta,
            document,
        },
    };
    Ok((canonical, state))
}

pub fn load_version(workspace_dir: &Path, version_no: u32) -> Result<LoadedVersion, String> {
    let mut manifest = read_manifest(workspace_dir)?;
    let meta = manifest
        .versions
        .iter()
        .find(|v| v.version_no == version_no)
        .cloned()
        .ok_or_else(|| format!("找不到第 {version_no} 版"))?;
    let document = read_version_doc(workspace_dir, &meta)?;
    if manifest.active_version_no != version_no {
        manifest.active_version_no = version_no;
        write_json_atomic(&workspace_dir.join("workspace.json"), &manifest)?;
    }
    Ok(LoadedVersion { meta, document })
}

pub fn save_version(
    workspace_dir: &Path,
    version_no: u32,
    mut document: Value,
) -> Result<(SaveVersionResult, String), String> {
    let mut manifest = read_manifest(workspace_dir)?;
    let version = manifest
        .versions
        .iter_mut()
        .find(|v| v.version_no == version_no)
        .ok_or_else(|| format!("找不到第 {version_no} 版"))?;

    if version.status == "FINAL" {
        return Err("终稿版本已锁定只读，如需修改请先取消终稿或基于此版本创建新版本".to_string());
    }

    let Some(obj) = document.as_object_mut() else {
        return Err("论文数据必须是 JSON 对象".to_string());
    };
    obj.insert("assets".to_string(), json!([]));

    let target_path = resolve_subdir_file(workspace_dir, "versions", &version.file)?;
    write_json_atomic(&target_path, &document)?;

    let saved_at = now_iso();
    version.last_saved_at = saved_at.clone();
    manifest.active_version_no = version_no;
    write_json_atomic(&workspace_dir.join("workspace.json"), &manifest)?;

    let title = extract_document_title(&document);
    Ok((
        SaveVersionResult {
            last_saved_at: saved_at,
        },
        title,
    ))
}

pub fn create_version(
    workspace_dir: &Path,
    source_version_no: u32,
    remark: Option<String>,
) -> Result<VersionMeta, String> {
    let normalized_remark = match remark {
        Some(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > MAX_REMARK_CHARS {
                return Err(format!("版本备注不能超过 {MAX_REMARK_CHARS} 字"));
            } else {
                Some(trimmed.to_string())
            }
        }
        None => None,
    };

    let mut manifest = read_manifest(workspace_dir)?;
    let source = manifest
        .versions
        .iter()
        .find(|v| v.version_no == source_version_no)
        .cloned()
        .ok_or_else(|| format!("源版本第 {source_version_no} 版不存在"))?;

    let source_doc = read_version_doc(workspace_dir, &source)?;
    let max_existing = manifest
        .versions
        .iter()
        .map(|v| v.version_no)
        .max()
        .unwrap_or(0);
    let new_no = manifest.next_version_no.max(max_existing + 1);
    let new_file = format!("versions/v{new_no}.json");
    let now = now_iso();

    let new_meta = VersionMeta {
        version_no: new_no,
        file: new_file.clone(),
        status: "DRAFT".to_string(),
        remark: normalized_remark,
        created_at: now.clone(),
        last_saved_at: now,
    };

    let target_path = resolve_subdir_file(workspace_dir, "versions", &new_file)?;
    write_json_atomic(&target_path, &source_doc)?;

    manifest.next_version_no = new_no + 1;
    manifest.active_version_no = new_no;
    manifest.versions.push(new_meta.clone());
    write_json_atomic(&workspace_dir.join("workspace.json"), &manifest)?;

    Ok(new_meta)
}

pub fn set_version_status(
    workspace_dir: &Path,
    version_no: u32,
    status: &str,
) -> Result<Vec<VersionMeta>, String> {
    if status != "DRAFT" && status != "FINAL" {
        return Err(format!("无效的版本状态：{status}"));
    }

    let mut manifest = read_manifest(workspace_dir)?;
    if !manifest.versions.iter().any(|v| v.version_no == version_no) {
        return Err(format!("找不到第 {version_no} 版"));
    }

    let now = now_iso();
    for version in &mut manifest.versions {
        if version.version_no == version_no {
            version.status = status.to_string();
            version.last_saved_at = now.clone();
        } else if status == "FINAL" && version.status == "FINAL" {
            version.status = "DRAFT".to_string();
        }
    }

    write_json_atomic(&workspace_dir.join("workspace.json"), &manifest)?;
    Ok(sorted_versions(&manifest.versions))
}

pub fn delete_version(workspace_dir: &Path, version_no: u32) -> Result<Vec<VersionMeta>, String> {
    let mut manifest = read_manifest(workspace_dir)?;
    if manifest.versions.len() <= 1 {
        return Err("不能删除工作区内唯一剩余的论文版本".to_string());
    }

    let index = manifest
        .versions
        .iter()
        .position(|v| v.version_no == version_no)
        .ok_or_else(|| format!("找不到第 {version_no} 版"))?;
    let removed = manifest.versions.remove(index);

    if manifest.active_version_no == version_no {
        manifest.active_version_no = manifest
            .versions
            .iter()
            .map(|v| v.version_no)
            .max()
            .unwrap_or(1);
    }

    // Update manifest first so it never references a missing file on crash.
    write_json_atomic(&workspace_dir.join("workspace.json"), &manifest)?;

    if let Ok(path) = resolve_subdir_file(workspace_dir, "versions", &removed.file) {
        let _ = fs::remove_file(path);
    }

    Ok(sorted_versions(&manifest.versions))
}

pub fn import_asset(
    workspace_dir: &Path,
    file_name: &str,
    bytes: &[u8],
) -> Result<ImportedAsset, String> {
    let info = inspect_image(bytes)?;
    let mut manifest = read_manifest(workspace_dir)?;

    let mut asset_id = generate_id("asset_");
    while manifest.assets.contains_key(&asset_id) {
        asset_id = generate_id("asset_");
    }

    let rel_file = format!("assets/{asset_id}.{}", info.ext);
    let target_path = resolve_subdir_file(workspace_dir, "assets", &rel_file)?;
    write_atomic(&target_path, bytes)?;

    let clean_name = Path::new(file_name)
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{asset_id}.{}", info.ext));

    let size_bytes = bytes.len() as u64;
    manifest.assets.insert(
        asset_id.clone(),
        AssetMeta {
            file: rel_file,
            original_name: clean_name,
            media_type: info.media_type.to_string(),
            width: info.width,
            height: info.height,
            size_bytes,
        },
    );
    write_json_atomic(&workspace_dir.join("workspace.json"), &manifest)?;

    Ok(ImportedAsset {
        asset_id,
        media_type: info.media_type.to_string(),
        width: info.width,
        height: info.height,
        size_bytes,
    })
}

pub fn read_asset(workspace_dir: &Path, asset_id: &str) -> Result<(Vec<u8>, String), String> {
    if !is_valid_asset_id(asset_id) {
        return Err("无效的图片 ID".to_string());
    }
    let manifest = read_manifest(workspace_dir)?;
    let meta = manifest
        .assets
        .get(asset_id)
        .ok_or_else(|| "图片资源不存在".to_string())?;
    let path = resolve_subdir_file(workspace_dir, "assets", &meta.file)?;
    let bytes = fs::read(&path).map_err(|_| "无法读取图片文件".to_string())?;
    Ok((bytes, meta.media_type.clone()))
}

fn collect_referenced_assets(value: &Value, out: &mut HashSet<String>, depth: usize) {
    if depth > 64 {
        return;
    }
    if let Some(obj) = value.as_object() {
        if obj.get("type").and_then(Value::as_str) == Some("figure") {
            if let Some(asset_id) = obj
                .get("attrs")
                .and_then(|a| a.get("assetId"))
                .and_then(Value::as_str)
            {
                if !asset_id.is_empty() {
                    out.insert(asset_id.to_string());
                }
            }
        }
        if let Some(children) = obj.get("content").and_then(Value::as_array) {
            for child in children {
                collect_referenced_assets(child, out, depth + 1);
            }
        }
    }
}

pub fn cleanup_unused_assets(workspace_dir: &Path) -> Result<CleanupAssetsResult, String> {
    let mut manifest = read_manifest(workspace_dir)?;
    let mut referenced = HashSet::new();

    for version in &manifest.versions {
        let doc = read_version_doc(workspace_dir, version)?;
        if let Some(body) = doc.get("body") {
            collect_referenced_assets(body, &mut referenced, 0);
        }
    }

    let unused_ids: Vec<String> = manifest
        .assets
        .keys()
        .filter(|id| !referenced.contains(*id))
        .cloned()
        .collect();

    if unused_ids.is_empty() {
        return Ok(CleanupAssetsResult {
            removed_count: 0,
            freed_bytes: 0,
        });
    }

    let mut files_to_delete = Vec::new();
    for id in &unused_ids {
        if let Some(meta) = manifest.assets.remove(id) {
            if let Ok(path) = resolve_subdir_file(workspace_dir, "assets", &meta.file) {
                files_to_delete.push(path);
            }
        }
    }

    write_json_atomic(&workspace_dir.join("workspace.json"), &manifest)?;

    let mut freed_bytes = 0u64;
    for path in files_to_delete {
        if let Ok(metadata) = fs::metadata(&path) {
            freed_bytes = freed_bytes.saturating_add(metadata.len());
        }
        let _ = fs::remove_file(path);
    }

    Ok(CleanupAssetsResult {
        removed_count: unused_ids.len(),
        freed_bytes,
    })
}

pub fn resolve_version_relative_path(
    workspace_dir: &Path,
    version_no: u32,
) -> Result<String, String> {
    let manifest = read_manifest(workspace_dir)?;
    let version = manifest
        .versions
        .iter()
        .find(|v| v.version_no == version_no)
        .ok_or_else(|| format!("找不到第 {version_no} 版"))?;
    let path = resolve_subdir_file(workspace_dir, "versions", &version.file)?;
    if !path.is_file() {
        return Err(format!("版本文件不存在：{}", version.file));
    }
    Ok(version.file.clone())
}

pub fn read_prefs(prefs_path: &Path) -> UserPrefs {
    let Ok(raw) = fs::read_to_string(prefs_path) else {
        return UserPrefs::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn list_recent_workspaces(prefs_path: &Path) -> Vec<RecentWorkspaceView> {
    let prefs = read_prefs(prefs_path);
    prefs
        .recent_workspaces
        .into_iter()
        .map(|entry| {
            let exists = Path::new(&entry.path).join("workspace.json").is_file();
            RecentWorkspaceView {
                path: entry.path,
                title: entry.title,
                last_opened_at: entry.last_opened_at,
                exists,
            }
        })
        .collect()
}

pub fn touch_recent_workspace(
    prefs_path: &Path,
    workspace_dir: &Path,
    title: &str,
) -> Result<(), String> {
    let mut prefs = read_prefs(prefs_path);
    let path_str = workspace_dir.to_string_lossy().to_string();
    prefs.recent_workspaces.retain(|item| item.path != path_str);
    prefs.recent_workspaces.insert(
        0,
        RecentWorkspaceEntry {
            path: path_str,
            title: title.to_string(),
            last_opened_at: now_iso(),
        },
    );
    prefs.recent_workspaces.truncate(MAX_RECENT_WORKSPACES);
    write_json_atomic(prefs_path, &prefs)
}

pub fn remove_recent_workspace(prefs_path: &Path, target_path: &str) -> Result<(), String> {
    let mut prefs = read_prefs(prefs_path);
    prefs
        .recent_workspaces
        .retain(|item| item.path != target_path);
    write_json_atomic(prefs_path, &prefs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sample_png() -> Vec<u8> {
        // Minimal valid 1x1 PNG header + IHDR
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&120u32.to_be_bytes());
        bytes.extend_from_slice(&80u32.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes.extend_from_slice(&[0; 4]); // CRC placeholder
        bytes
    }

    fn sample_jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00];
        bytes.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B, 0x08]);
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&[0x01, 0x01, 0x11, 0x00, 0xFF, 0xD9]);
        bytes
    }

    #[test]
    fn creates_opens_and_guards_non_empty_workspace_dir() {
        let dir = tempdir().unwrap();
        let ws = dir.path().join("my-thesis");
        fs::create_dir(&ws).unwrap();

        // Non-empty directory is rejected.
        fs::write(ws.join("notes.txt"), b"hello").unwrap();
        assert!(create_workspace(&ws).is_err());
        fs::remove_file(ws.join("notes.txt")).unwrap();

        // OS metadata file alone is allowed.
        fs::write(ws.join(".DS_Store"), b"mac").unwrap();
        let (canonical, state) = create_workspace(&ws).unwrap();
        assert_eq!(state.active_version_no, 1);
        assert_eq!(state.versions.len(), 1);
        assert!(canonical.join("workspace.json").is_file());
        assert!(canonical.join("versions/v1.json").is_file());
        assert!(canonical.join("assets").is_dir());

        // Creating again on existing workspace fails with clear message.
        let err = create_workspace(&ws).unwrap_err();
        assert!(err.contains("已是论文工作区"));

        let (_, opened) = open_workspace(&ws).unwrap();
        assert_eq!(opened.active_version_no, 1);
    }

    #[test]
    fn enforces_unique_final_readonly_save_and_single_version_delete_guard() {
        let dir = tempdir().unwrap();
        let (ws, state) = create_workspace(dir.path()).unwrap();

        // Cannot delete sole version.
        assert!(delete_version(&ws, 1).is_err());

        // Create v2 and set v1 FINAL.
        let v2 = create_version(&ws, 1, Some("第二版修改".into())).unwrap();
        assert_eq!(v2.version_no, 2);

        let list = set_version_status(&ws, 1, "FINAL").unwrap();
        assert_eq!(list.iter().filter(|v| v.status == "FINAL").count(), 1);

        // Saving FINAL version is rejected.
        assert!(save_version(&ws, 1, state.current_version.document.clone()).is_err());

        // Setting v2 FINAL automatically downgrades v1 to DRAFT.
        let list = set_version_status(&ws, 2, "FINAL").unwrap();
        assert_eq!(
            list.iter().find(|v| v.version_no == 2).unwrap().status,
            "FINAL"
        );
        assert_eq!(
            list.iter().find(|v| v.version_no == 1).unwrap().status,
            "DRAFT"
        );

        // Saving v1 now succeeds and updates title.
        let mut doc = state.current_version.document;
        doc["metadata"]["title"] = json!("测试论文题目");
        let (_, title) = save_version(&ws, 1, doc).unwrap();
        assert_eq!(title, "测试论文题目");

        // Deleting v2 leaves v1 active.
        let remaining = delete_version(&ws, 2).unwrap();
        assert_eq!(remaining.len(), 1);
        assert!(!ws.join("versions/v2.json").exists());
    }

    #[test]
    fn validates_image_magic_dimensions_and_cleans_unreferenced_assets() {
        let dir = tempdir().unwrap();
        let (ws, state) = create_workspace(dir.path()).unwrap();

        // Spoofed/invalid bytes rejected.
        assert!(import_asset(&ws, "fake.png", b"not-an-image").is_err());
        // Oversized dimensions rejected.
        assert!(import_asset(&ws, "huge.jpg", &sample_jpeg(9000, 9000)).is_err());

        // Valid PNG & JPEG succeed.
        let png = import_asset(&ws, "arch.png", &sample_png()).unwrap();
        assert_eq!(png.media_type, "image/png");
        assert_eq!((png.width, png.height), (120, 80));

        let jpg = import_asset(&ws, "photo.jpg", &sample_jpeg(640, 480)).unwrap();
        assert_eq!(jpg.media_type, "image/jpeg");
        assert_eq!((jpg.width, jpg.height), (640, 480));

        // Reference only png in v1.
        let mut doc = state.current_version.document;
        doc["body"]["content"].as_array_mut().unwrap().push(json!({
            "type": "figure",
            "attrs": { "id": "fig_1", "assetId": png.asset_id, "caption": "架构图" }
        }));
        save_version(&ws, 1, doc).unwrap();

        // Cleanup removes unreferenced jpg and keeps referenced png.
        let cleaned = cleanup_unused_assets(&ws).unwrap();
        assert_eq!(cleaned.removed_count, 1);
        assert!(cleaned.freed_bytes > 0);
        assert!(read_asset(&ws, &png.asset_id).is_ok());
        assert!(read_asset(&ws, &jpg.asset_id).is_err());
    }

    #[test]
    fn blocks_path_traversal_in_manifest_and_asset_id() {
        let dir = tempdir().unwrap();
        let (ws, _) = create_workspace(dir.path()).unwrap();

        assert!(!is_valid_asset_id("../secret"));
        assert!(!is_valid_asset_id("asset/foo"));
        assert!(read_asset(&ws, "../workspace.json").is_err());

        // Corrupt workspace.json with traversal version path.
        let bad_manifest = r#"{
          "workspaceVersion": 1,
          "nextVersionNo": 2,
          "activeVersionNo": 1,
          "versions": [{
            "versionNo": 1,
            "file": "../outside.json",
            "status": "DRAFT",
            "createdAt": "2026-12-31T00:00:00+08:00",
            "lastSavedAt": "2026-12-31T00:00:00+08:00"
          }],
          "assets": {}
        }"#;
        fs::write(ws.join("workspace.json"), bad_manifest).unwrap();
        assert!(read_manifest(&ws).is_err());
    }

    #[test]
    fn manages_recent_workspaces_list() {
        let dir = tempdir().unwrap();
        let prefs = dir.path().join("user-prefs.json");
        let ws_dir = dir.path().join("ws1");
        fs::create_dir(&ws_dir).unwrap();
        let (ws, _) = create_workspace(&ws_dir).unwrap();

        touch_recent_workspace(&prefs, &ws, "毕业论文 A").unwrap();
        let list = list_recent_workspaces(&prefs);
        assert_eq!(list.len(), 1);
        assert!(list[0].exists);
        assert_eq!(list[0].title, "毕业论文 A");

        remove_recent_workspace(&prefs, &list[0].path).unwrap();
        assert!(list_recent_workspaces(&prefs).is_empty());
    }
}
