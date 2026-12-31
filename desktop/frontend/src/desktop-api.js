import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open, save } from "@tauri-apps/plugin-dialog";

const ASSET_ID_RE = /^[A-Za-z][A-Za-z0-9_]{1,39}$/;
const IS_WINDOWS = typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent || "");

async function callCommand(name, args) {
  try {
    return await invoke(name, args);
  } catch (error) {
    if (error instanceof Error) throw error;
    throw new Error(typeof error === "string" ? error : "操作失败");
  }
}

export function thesisAssetUrl(assetId) {
  const value = String(assetId || "");
  if (!ASSET_ID_RE.test(value)) return "";
  return IS_WINDOWS
    ? `http://thesis-asset.localhost/${value}`
    : `thesis-asset://localhost/${value}`;
}

export function sanitizeFileName(name) {
  const cleaned = String(name || "未命名毕业设计")
    .trim()
    .replace(/[\\/:*?"<>|\x00-\x1F]+/g, "_")
    .replace(/\.+$/, "");
  return cleaned || "未命名毕业设计";
}

export function formatExportFileName(metadata) {
  const title = String(metadata?.title || "").trim() || "未命名毕业设计";
  const authors = (metadata?.students || [])
    .map(item => String(item?.name || "").trim())
    .filter(Boolean);
  const raw = authors.length ? `${title}-${authors.join("、")}` : title;
  return sanitizeFileName(raw);
}

export function getAppInfo() {
  return callCommand("get_app_info");
}

export function importTemplate(filePath, name = null) {
  return callCommand("import_template", { filePath, name });
}

export function selectTemplate(templateId) {
  return callCommand("select_template", { templateId });
}

export function deleteImportedTemplate(templateId) {
  return callCommand("delete_imported_template", { templateId });
}

export function listRecentWorkspaces() {
  return callCommand("list_recent_workspaces");
}

export function removeRecentWorkspace(path) {
  return callCommand("remove_recent_workspace", { path });
}

export function createWorkspace(dirPath) {
  return callCommand("create_workspace", { dirPath });
}

export function openWorkspace(dirPath) {
  return callCommand("open_workspace", { dirPath });
}

export function closeWorkspace() {
  return callCommand("close_workspace");
}

export function loadVersion(versionNo) {
  return callCommand("load_version", { versionNo });
}

export function saveVersion(versionNo, document) {
  return callCommand("save_version", { versionNo, document });
}

export function createVersion(sourceVersionNo, remark) {
  return callCommand("create_version", { sourceVersionNo, remark: remark || null });
}

export function setVersionStatus(versionNo, status) {
  return callCommand("set_version_status", { versionNo, status });
}

export function deleteVersion(versionNo) {
  return callCommand("delete_version", { versionNo });
}

export async function importAsset(file) {
  const buffer = await file.arrayBuffer();
  try {
    return await invoke("import_asset", new Uint8Array(buffer), {
      headers: {
        "x-file-name": encodeURIComponent(file.name || "image.png")
      }
    });
  } catch (error) {
    if (error instanceof Error) throw error;
    throw new Error(typeof error === "string" ? error : "图片导入失败");
  }
}

export function cleanupUnusedAssets() {
  return callCommand("cleanup_unused_assets");
}

export function exportDocx(versionNo, outputPath, templateId = null) {
  return callCommand("export_docx", { versionNo, outputPath, templateId });
}

export function revealExportedFile(path) {
  return callCommand("reveal_exported_file", { path });
}

export async function pickWorkspaceDirectory(title) {
  const selected = await open({
    directory: true,
    multiple: false,
    title
  });
  return typeof selected === "string" ? selected : null;
}

export async function pickTemplateDocxFile() {
  const selected = await open({
    directory: false,
    multiple: false,
    title: "选择学校工程化 Word 模板（.docx）",
    filters: [{ name: "Word 模板", extensions: ["docx"] }]
  });
  return typeof selected === "string" ? selected : null;
}

export async function pickExportDocxPath(metadata) {
  const selected = await save({
    title: "导出 Word 文档",
    defaultPath: `${formatExportFileName(metadata)}.docx`,
    filters: [{ name: "Word 文档", extensions: ["docx"] }]
  });
  return typeof selected === "string" ? selected : null;
}

export function currentAppWindow() {
  return getCurrentWindow();
}
