mod config;
mod exporter;
mod workspace;

use config::{AppConfig, AppInfo};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use tauri::http::{header, Response, StatusCode};
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Manager, State};
use workspace::{
    CleanupAssetsResult, ImportedAsset, LoadedVersion, RecentWorkspaceView, SaveVersionResult,
    VersionMeta, WorkspaceState,
};

struct AppState {
    resource_dir: PathBuf,
    data_dir: PathBuf,
    prefs_path: PathBuf,
    active_workspace: Mutex<Option<PathBuf>>,
    last_exported_path: Mutex<Option<PathBuf>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportResult {
    output_path: String,
}

impl AppState {
    fn current_workspace(&self) -> Result<PathBuf, String> {
        self.active_workspace
            .lock()
            .map_err(|_| "应用状态锁异常".to_string())?
            .clone()
            .ok_or_else(|| "尚未打开论文工作区".to_string())
    }

    fn set_workspace(&self, path: Option<PathBuf>) -> Result<(), String> {
        let mut guard = self
            .active_workspace
            .lock()
            .map_err(|_| "应用状态锁异常".to_string())?;
        *guard = path;
        Ok(())
    }

    fn set_last_exported(&self, path: PathBuf) {
        if let Ok(mut guard) = self.last_exported_path.lock() {
            *guard = Some(path);
        }
    }

    fn is_last_exported(&self, path: &Path) -> bool {
        self.last_exported_path
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|p| p == path))
            .unwrap_or(false)
    }
}

fn resolve_resource_dir(app: &AppHandle) -> Result<PathBuf, String> {
    #[cfg(debug_assertions)]
    {
        let dev_resources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../resources");
        if dev_resources.join("config/app.json").is_file() {
            return Ok(dev_resources);
        }
    }
    app.path()
        .resource_dir()
        .map_err(|err| format!("无法定位程序资源目录：{err}"))
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| "image.png".to_string())
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[tauri::command]
fn get_app_info(app: AppHandle, state: State<'_, AppState>) -> Result<AppInfo, String> {
    let cfg = AppConfig::load(&state.resource_dir)?;
    let version = app.package_info().version.to_string();
    cfg.to_app_info(&version, &state.resource_dir, &state.data_dir, &state.prefs_path)
}

#[tauri::command]
fn import_template(
    app: AppHandle,
    state: State<'_, AppState>,
    file_path: String,
    name: Option<String>,
) -> Result<AppInfo, String> {
    let cfg = AppConfig::load(&state.resource_dir)?;
    cfg.import_template(
        &state.data_dir,
        &state.prefs_path,
        Path::new(file_path.trim()),
        name.as_deref(),
    )?;
    let version = app.package_info().version.to_string();
    cfg.to_app_info(&version, &state.resource_dir, &state.data_dir, &state.prefs_path)
}

#[tauri::command]
fn select_template(
    app: AppHandle,
    state: State<'_, AppState>,
    template_id: String,
) -> Result<AppInfo, String> {
    let cfg = AppConfig::load(&state.resource_dir)?;
    cfg.select_template(
        &state.resource_dir,
        &state.data_dir,
        &state.prefs_path,
        template_id.trim(),
    )?;
    let version = app.package_info().version.to_string();
    cfg.to_app_info(&version, &state.resource_dir, &state.data_dir, &state.prefs_path)
}

#[tauri::command]
fn delete_imported_template(
    app: AppHandle,
    state: State<'_, AppState>,
    template_id: String,
) -> Result<AppInfo, String> {
    let cfg = AppConfig::load(&state.resource_dir)?;
    cfg.delete_imported_template(&state.data_dir, &state.prefs_path, template_id.trim())?;
    let version = app.package_info().version.to_string();
    cfg.to_app_info(&version, &state.resource_dir, &state.data_dir, &state.prefs_path)
}

#[tauri::command]
fn list_recent_workspaces(state: State<'_, AppState>) -> Vec<RecentWorkspaceView> {
    workspace::list_recent_workspaces(&state.prefs_path)
}

#[tauri::command]
fn remove_recent_workspace(state: State<'_, AppState>, path: String) -> Result<(), String> {
    workspace::remove_recent_workspace(&state.prefs_path, &path)
}

#[tauri::command]
fn create_workspace(
    state: State<'_, AppState>,
    dir_path: String,
) -> Result<WorkspaceState, String> {
    let (canonical, ws_state) = workspace::create_workspace(Path::new(&dir_path))?;
    state.set_workspace(Some(canonical.clone()))?;
    let title = workspace::extract_document_title(&ws_state.current_version.document);
    let _ = workspace::touch_recent_workspace(&state.prefs_path, &canonical, &title);
    Ok(ws_state)
}

#[tauri::command]
fn open_workspace(state: State<'_, AppState>, dir_path: String) -> Result<WorkspaceState, String> {
    let (canonical, ws_state) = workspace::open_workspace(Path::new(&dir_path))?;
    state.set_workspace(Some(canonical.clone()))?;
    let title = workspace::extract_document_title(&ws_state.current_version.document);
    let _ = workspace::touch_recent_workspace(&state.prefs_path, &canonical, &title);
    Ok(ws_state)
}

#[tauri::command]
fn close_workspace(state: State<'_, AppState>) -> Result<(), String> {
    state.set_workspace(None)
}

#[tauri::command]
fn load_version(state: State<'_, AppState>, version_no: u32) -> Result<LoadedVersion, String> {
    let ws = state.current_workspace()?;
    workspace::load_version(&ws, version_no)
}

#[tauri::command]
fn save_version(
    state: State<'_, AppState>,
    version_no: u32,
    document: Value,
) -> Result<SaveVersionResult, String> {
    let ws = state.current_workspace()?;
    let (result, title) = workspace::save_version(&ws, version_no, document)?;
    let _ = workspace::touch_recent_workspace(&state.prefs_path, &ws, &title);
    Ok(result)
}

#[tauri::command]
fn create_version(
    state: State<'_, AppState>,
    source_version_no: u32,
    remark: Option<String>,
) -> Result<VersionMeta, String> {
    let ws = state.current_workspace()?;
    workspace::create_version(&ws, source_version_no, remark)
}

#[tauri::command]
fn set_version_status(
    state: State<'_, AppState>,
    version_no: u32,
    status: String,
) -> Result<Vec<VersionMeta>, String> {
    let ws = state.current_workspace()?;
    workspace::set_version_status(&ws, version_no, &status)
}

#[tauri::command]
fn delete_version(
    state: State<'_, AppState>,
    version_no: u32,
) -> Result<Vec<VersionMeta>, String> {
    let ws = state.current_workspace()?;
    workspace::delete_version(&ws, version_no)
}

#[tauri::command]
fn import_asset(
    state: State<'_, AppState>,
    request: Request<'_>,
) -> Result<ImportedAsset, String> {
    let ws = state.current_workspace()?;
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("图片上传请求必须发送原始二进制数据".to_string());
    };
    let encoded_name = request
        .headers()
        .get("x-file-name")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image.png");
    let file_name = percent_decode(encoded_name);
    workspace::import_asset(&ws, &file_name, bytes)
}

#[tauri::command]
fn cleanup_unused_assets(state: State<'_, AppState>) -> Result<CleanupAssetsResult, String> {
    let ws = state.current_workspace()?;
    workspace::cleanup_unused_assets(&ws)
}

#[tauri::command]
async fn export_docx(
    state: State<'_, AppState>,
    version_no: u32,
    output_path: String,
    template_id: Option<String>,
) -> Result<ExportResult, String> {
    let trimmed_output = output_path.trim();
    if trimmed_output.is_empty() {
        return Err("未指定导出文件路径".to_string());
    }
    let output_buf = PathBuf::from(trimmed_output);
    let ws = state.current_workspace()?;
    let cfg = AppConfig::load(&state.resource_dir)?;
    let template = cfg.resolve_template(
        &state.resource_dir,
        &state.data_dir,
        &state.prefs_path,
        template_id.as_deref(),
    )?;
    let resolved_exporter = cfg.resolve_exporter(&state.resource_dir)?;
    let version_rel = workspace::resolve_version_relative_path(&ws, version_no)?;

    let out_clone = output_buf.clone();
    tauri::async_runtime::spawn_blocking(move || {
        exporter::run_exporter(
            &resolved_exporter,
            &ws,
            &version_rel,
            &template.path,
            &out_clone,
        )
    })
    .await
    .map_err(|err| format!("导出任务执行异常：{err}"))??;

    state.set_last_exported(output_buf.clone());
    Ok(ExportResult {
        output_path: output_buf.to_string_lossy().to_string(),
    })
}

#[tauri::command]
fn reveal_exported_file(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let target = PathBuf::from(path.trim());
    if !state.is_last_exported(&target) || !target.is_file() {
        return Err("无法定位导出的文件".to_string());
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg("-R")
            .arg(&target)
            .spawn()
            .map_err(|err| format!("无法打开访达：{err}"))?;
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg("/select,")
            .arg(&target)
            .spawn()
            .map_err(|err| format!("无法打开资源管理器：{err}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(parent) = target.parent() {
            Command::new("xdg-open")
                .arg(parent)
                .spawn()
                .map_err(|err| format!("无法打开文件管理器：{err}"))?;
        }
    }
    Ok(())
}

fn empty_response(status: StatusCode) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .body(Vec::new())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .register_uri_scheme_protocol("thesis-asset", |ctx, request| {
            if request.method() != "GET" {
                return empty_response(StatusCode::METHOD_NOT_ALLOWED);
            }
            let asset_id = request.uri().path().trim_start_matches('/');
            if !workspace::is_valid_asset_id(asset_id) {
                return empty_response(StatusCode::BAD_REQUEST);
            }
            let state = ctx.app_handle().state::<AppState>();
            let Ok(ws) = state.current_workspace() else {
                return empty_response(StatusCode::NOT_FOUND);
            };
            match workspace::read_asset(&ws, asset_id) {
                Ok((bytes, media_type)) => Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, media_type)
                    .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
                    .body(bytes)
                    .unwrap_or_else(|_| empty_response(StatusCode::INTERNAL_SERVER_ERROR)),
                Err(_) => empty_response(StatusCode::NOT_FOUND),
            }
        })
        .setup(|app| {
            let resource_dir = resolve_resource_dir(app.handle())?;
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|err| format!("无法获取用户数据目录：{err}"))?;
            let prefs_path = data_dir.join("user-prefs.json");
            app.manage(AppState {
                resource_dir,
                data_dir,
                prefs_path,
                active_workspace: Mutex::new(None),
                last_exported_path: Mutex::new(None),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_info,
            import_template,
            select_template,
            delete_imported_template,
            list_recent_workspaces,
            remove_recent_workspace,
            create_workspace,
            open_workspace,
            close_workspace,
            load_version,
            save_version,
            create_version,
            set_version_status,
            delete_version,
            import_asset,
            cleanup_unused_assets,
            export_docx,
            reveal_exported_file,
        ])
        .run(tauri::generate_context!())
        .expect("启动毕业设计文档编辑器失败");
}
