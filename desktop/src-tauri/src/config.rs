use crate::workspace::{
    canonicalize_clean, generate_id, now_iso, read_prefs, resolve_subdir_file, write_atomic,
    write_json_atomic, ImportedTemplateEntry,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};

const MAX_TEMPLATE_BYTES: u64 = 50 * 1024 * 1024;
const MAX_TEMPLATE_NAME_CHARS: usize = 80;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub config_version: u32,
    pub default_template_id: String,
    pub templates: Vec<TemplateConfig>,
    pub exporter: ExporterConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateConfig {
    pub id: String,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExporterConfig {
    pub jre_dir: String,
    pub jar_path: String,
    #[serde(default = "default_timeout_seconds")]
    pub timeout_seconds: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateSummary {
    pub id: String,
    pub name: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateItem {
    pub id: String,
    pub name: String,
    pub source: String,
    pub file_name: String,
    pub is_active: bool,
    pub imported_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub app_version: String,
    pub active_template_id: String,
    pub default_template: TemplateSummary,
    pub templates: Vec<TemplateItem>,
}

#[derive(Debug, Clone)]
pub struct ResolvedTemplate {
    pub id: String,
    pub name: String,
    pub source: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ResolvedExporter {
    pub java_bin: PathBuf,
    pub jar_path: PathBuf,
    pub timeout_seconds: u64,
}

fn default_timeout_seconds() -> u64 {
    60
}

pub fn resolve_contained_path(root: &Path, relative: &str, label: &str) -> Result<PathBuf, String> {
    let trimmed = relative.trim();
    if trimmed.is_empty() {
        return Err(format!("配置项 {label} 不能为空"));
    }
    let rel_path = Path::new(trimmed);
    if rel_path.is_absolute() {
        return Err(format!("配置项 {label} 必须为相对路径：{trimmed}"));
    }
    for component in rel_path.components() {
        match component {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("配置项 {label} 包含非法路径片段：{trimmed}"));
            }
        }
    }

    let canonical_root = canonicalize_clean(root)
        .map_err(|err| format!("无法访问程序资源目录（{}）：{err}", root.display()))?;
    let joined = canonical_root.join(rel_path);
    let canonical_target = canonicalize_clean(&joined)
        .map_err(|_| format!("找不到{label}：{}", joined.display()))?;

    if !canonical_target.starts_with(&canonical_root) {
        return Err(format!("{label}路径越界：{trimmed}"));
    }
    Ok(canonical_target)
}

fn file_name_of(path_str: &str) -> String {
    Path::new(path_str)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path_str)
        .to_string()
}

fn resolve_imported_entry(data_dir: &Path, entry: &ImportedTemplateEntry) -> Option<PathBuf> {
    let path = resolve_subdir_file(data_dir, "templates", &entry.file).ok()?;
    if path.is_file() {
        Some(path)
    } else {
        None
    }
}

impl AppConfig {
    pub fn load(resource_dir: &Path) -> Result<Self, String> {
        let config_path = resolve_contained_path(resource_dir, "config/app.json", "配置文件")?;
        let raw = fs::read_to_string(&config_path)
            .map_err(|err| format!("无法读取配置文件 config/app.json：{err}"))?;
        let config: AppConfig = serde_json::from_str(&raw)
            .map_err(|err| format!("配置文件 config/app.json 格式无效：{err}"))?;

        if config.config_version != 1 {
            return Err(format!(
                "不支持的配置文件版本：{}（当前仅支持版本 1）",
                config.config_version
            ));
        }
        if config.templates.is_empty() {
            return Err("配置文件 config/app.json 未定义任何学校模板".to_string());
        }
        // Validate default built-in template exists at load time so misconfiguration is surfaced immediately.
        config.resolve_builtin_template(resource_dir, None)?;
        Ok(config)
    }

    pub fn resolve_builtin_template(
        &self,
        resource_dir: &Path,
        template_id: Option<&str>,
    ) -> Result<ResolvedTemplate, String> {
        let target_id = template_id
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .unwrap_or(self.default_template_id.as_str());

        let entry = self
            .templates
            .iter()
            .find(|item| item.id == target_id)
            .ok_or_else(|| format!("配置中找不到指定内置模板：{target_id}"))?;

        let path = resolve_contained_path(resource_dir, &entry.path, "学校 DOCX 模板")?;
        if !path.is_file() {
            return Err(format!("学校 DOCX 模板不是有效文件：{}", path.display()));
        }

        Ok(ResolvedTemplate {
            id: entry.id.clone(),
            name: entry.name.clone(),
            source: "builtin".to_string(),
            path,
        })
    }

    pub fn resolve_template(
        &self,
        resource_dir: &Path,
        data_dir: &Path,
        prefs_path: &Path,
        template_id: Option<&str>,
    ) -> Result<ResolvedTemplate, String> {
        let prefs = read_prefs(prefs_path);
        let requested = template_id
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string);

        if let Some(target_id) = requested {
            if let Ok(builtin) = self.resolve_builtin_template(resource_dir, Some(&target_id)) {
                return Ok(builtin);
            }
            if let Some(entry) = prefs.imported_templates.iter().find(|t| t.id == target_id) {
                let path = resolve_imported_entry(data_dir, entry)
                    .ok_or_else(|| format!("已导入模板文件丢失：{}", entry.name))?;
                return Ok(ResolvedTemplate {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    source: "imported".to_string(),
                    path,
                });
            }
            return Err(format!("找不到指定的模板：{target_id}"));
        }

        if let Some(selected_id) = prefs.selected_template_id.as_deref() {
            if let Ok(builtin) = self.resolve_builtin_template(resource_dir, Some(selected_id)) {
                return Ok(builtin);
            }
            if let Some(entry) = prefs.imported_templates.iter().find(|t| t.id == selected_id) {
                if let Some(path) = resolve_imported_entry(data_dir, entry) {
                    return Ok(ResolvedTemplate {
                        id: entry.id.clone(),
                        name: entry.name.clone(),
                        source: "imported".to_string(),
                        path,
                    });
                }
            }
        }

        self.resolve_builtin_template(resource_dir, None)
    }

    pub fn resolve_exporter(&self, resource_dir: &Path) -> Result<ResolvedExporter, String> {
        let jre_dir = resolve_contained_path(resource_dir, &self.exporter.jre_dir, "内嵌 JRE 目录")?;
        let java_name = if cfg!(target_os = "windows") {
            "java.exe"
        } else {
            "java"
        };
        let java_bin = jre_dir.join("bin").join(java_name);
        if !java_bin.is_file() {
            return Err(format!("内嵌 JRE 缺少可执行文件：{}", java_bin.display()));
        }

        let jar_path = resolve_contained_path(resource_dir, &self.exporter.jar_path, "导出器 JAR")?;
        if !jar_path.is_file() {
            return Err(format!("导出器 JAR 不是有效文件：{}", jar_path.display()));
        }

        let timeout_seconds = self.exporter.timeout_seconds.clamp(5, 600);
        Ok(ResolvedExporter {
            java_bin,
            jar_path,
            timeout_seconds,
        })
    }

    pub fn to_app_info(
        &self,
        app_version: &str,
        resource_dir: &Path,
        data_dir: &Path,
        prefs_path: &Path,
    ) -> Result<AppInfo, String> {
        let active = self.resolve_template(resource_dir, data_dir, prefs_path, None)?;
        let prefs = read_prefs(prefs_path);
        let mut templates = Vec::new();

        for tpl in &self.templates {
            resolve_contained_path(resource_dir, &tpl.path, "学校 DOCX 模板")?;
            templates.push(TemplateItem {
                id: tpl.id.clone(),
                name: tpl.name.clone(),
                source: "builtin".to_string(),
                file_name: file_name_of(&tpl.path),
                is_active: tpl.id == active.id,
                imported_at: None,
            });
        }

        for entry in &prefs.imported_templates {
            if resolve_imported_entry(data_dir, entry).is_none() {
                continue;
            }
            templates.push(TemplateItem {
                id: entry.id.clone(),
                name: entry.name.clone(),
                source: "imported".to_string(),
                file_name: entry.original_file_name.clone(),
                is_active: entry.id == active.id,
                imported_at: Some(entry.imported_at.clone()),
            });
        }

        Ok(AppInfo {
            app_version: app_version.to_string(),
            active_template_id: active.id.clone(),
            default_template: TemplateSummary {
                id: active.id,
                name: active.name,
                source: active.source,
            },
            templates,
        })
    }

    pub fn import_template(
        &self,
        data_dir: &Path,
        prefs_path: &Path,
        source_file: &Path,
        custom_name: Option<&str>,
    ) -> Result<ImportedTemplateEntry, String> {
        if !source_file.is_file() {
            return Err(format!("找不到所选模板文件：{}", source_file.display()));
        }
        let is_docx = source_file
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("docx"))
            .unwrap_or(false);
        if !is_docx {
            return Err("仅支持导入 .docx 格式的 Word 模板文件".to_string());
        }

        let metadata =
            fs::metadata(source_file).map_err(|err| format!("无法读取模板文件信息：{err}"))?;
        if metadata.len() == 0 {
            return Err("模板文件内容为空".to_string());
        }
        if metadata.len() > MAX_TEMPLATE_BYTES {
            return Err("模板文件体积不能超过 50MB".to_string());
        }

        let bytes = fs::read(source_file).map_err(|err| format!("无法读取模板文件：{err}"))?;
        if bytes.len() < 4 || bytes[0..4] != [0x50, 0x4B, 0x03, 0x04] {
            return Err("所选文件不是有效的 .docx 压缩包格式，请确认未直接改后缀".to_string());
        }

        let original_file_name = source_file
            .file_name()
            .and_then(|s| s.to_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("template.docx")
            .to_string();

        let fallback_name = source_file
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("导入模板");

        let display_name = custom_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback_name)
            .to_string();

        if display_name.chars().count() > MAX_TEMPLATE_NAME_CHARS {
            return Err(format!("模板名称不能超过 {MAX_TEMPLATE_NAME_CHARS} 字"));
        }

        let mut prefs = read_prefs(prefs_path);
        let mut id = generate_id("tpl_");
        while self.templates.iter().any(|t| t.id == id)
            || prefs.imported_templates.iter().any(|t| t.id == id)
        {
            id = generate_id("tpl_");
        }

        let rel_file = format!("templates/{id}.docx");
        let target_path = resolve_subdir_file(data_dir, "templates", &rel_file)?;
        write_atomic(&target_path, &bytes)?;

        let entry = ImportedTemplateEntry {
            id: id.clone(),
            name: display_name,
            file: rel_file,
            original_file_name,
            imported_at: now_iso(),
        };

        prefs.imported_templates.push(entry.clone());
        prefs.selected_template_id = Some(id);
        write_json_atomic(prefs_path, &prefs)?;

        Ok(entry)
    }

    pub fn select_template(
        &self,
        resource_dir: &Path,
        data_dir: &Path,
        prefs_path: &Path,
        template_id: &str,
    ) -> Result<(), String> {
        let resolved = self.resolve_template(resource_dir, data_dir, prefs_path, Some(template_id))?;
        let mut prefs = read_prefs(prefs_path);
        prefs.selected_template_id = Some(resolved.id);
        write_json_atomic(prefs_path, &prefs)
    }

    pub fn delete_imported_template(
        &self,
        data_dir: &Path,
        prefs_path: &Path,
        template_id: &str,
    ) -> Result<(), String> {
        if self.templates.iter().any(|t| t.id == template_id) {
            return Err("内置模板不可删除".to_string());
        }

        let mut prefs = read_prefs(prefs_path);
        let Some(index) = prefs
            .imported_templates
            .iter()
            .position(|t| t.id == template_id)
        else {
            return Err("找不到要删除的导入模板".to_string());
        };

        let removed = prefs.imported_templates.remove(index);
        if prefs.selected_template_id.as_deref() == Some(template_id) {
            prefs.selected_template_id = None;
        }
        write_json_atomic(prefs_path, &prefs)?;

        if let Ok(path) = resolve_subdir_file(data_dir, "templates", &removed.file) {
            let _ = fs::remove_file(path);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn write_sample_config(dir: &Path) {
        fs::create_dir_all(dir.join("config")).unwrap();
        fs::create_dir_all(dir.join("templates")).unwrap();
        fs::write(dir.join("templates/v5.docx"), b"PK\x03\x04builtin").unwrap();
        fs::write(
            dir.join("config/app.json"),
            r#"{
              "configVersion": 1,
              "defaultTemplateId": "ai_v5",
              "templates": [{ "id": "ai_v5", "name": "测试内置模板", "path": "templates/v5.docx" }],
              "exporter": { "jreDir": "runtime/jre", "jarPath": "runtime/thesis-exporter.jar", "timeoutSeconds": 60 }
            }"#,
        )
        .unwrap();
    }

    #[test]
    fn loads_valid_config_and_rejects_traversal() {
        let dir = tempdir().unwrap();
        write_sample_config(dir.path());

        let cfg = AppConfig::load(dir.path()).unwrap();
        let resolved = cfg.resolve_builtin_template(dir.path(), None).unwrap();
        assert_eq!(resolved.id, "ai_v5");
        assert!(resolved.path.ends_with("templates/v5.docx"));

        let traversal = resolve_contained_path(dir.path(), "../outside.docx", "模板");
        assert!(traversal.is_err());

        let abs = resolve_contained_path(dir.path(), "/etc/passwd", "模板");
        assert!(abs.is_err());
    }

    #[test]
    fn fails_honestly_when_template_missing() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("config")).unwrap();
        fs::write(
            dir.path().join("config/app.json"),
            r#"{
              "configVersion": 1,
              "defaultTemplateId": "ai_v5",
              "templates": [{ "id": "ai_v5", "name": "缺失模板", "path": "templates/missing.docx" }],
              "exporter": { "jreDir": "runtime/jre", "jarPath": "runtime/thesis-exporter.jar" }
            }"#,
        )
        .unwrap();

        let err = AppConfig::load(dir.path()).unwrap_err();
        assert!(err.contains("找不到学校 DOCX 模板"));
    }

    #[test]
    fn imports_switches_and_deletes_external_templates_safely() {
        let res_dir = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let src_dir = tempdir().unwrap();
        write_sample_config(res_dir.path());

        let prefs_path = data_dir.path().join("user-prefs.json");
        let cfg = AppConfig::load(res_dir.path()).unwrap();

        // Rejects non-docx and invalid magic.
        let fake_txt = src_dir.path().join("bad.txt");
        fs::write(&fake_txt, b"PK\x03\x04").unwrap();
        assert!(cfg.import_template(data_dir.path(), &prefs_path, &fake_txt, None).is_err());

        let fake_docx = src_dir.path().join("bad.docx");
        fs::write(&fake_docx, b"not-a-zip").unwrap();
        assert!(cfg.import_template(data_dir.path(), &prefs_path, &fake_docx, None).is_err());

        // Imports valid .docx and switches active template to it.
        let v6_src = src_dir.path().join("学院模板_v6.docx");
        fs::write(&v6_src, b"PK\x03\x04valid-docx-payload").unwrap();
        let imported = cfg
            .import_template(data_dir.path(), &prefs_path, &v6_src, Some("人工智能学院 v6"))
            .unwrap();

        let info = cfg.to_app_info("0.1.0", res_dir.path(), data_dir.path(), &prefs_path).unwrap();
        assert_eq!(info.active_template_id, imported.id);
        assert_eq!(info.templates.len(), 2);
        assert_eq!(info.templates[0].source, "builtin");
        assert!(!info.templates[0].is_active);
        assert_eq!(info.templates[1].source, "imported");
        assert!(info.templates[1].is_active);

        // Switch back to built-in template.
        cfg.select_template(res_dir.path(), data_dir.path(), &prefs_path, "ai_v5").unwrap();
        let active = cfg.resolve_template(res_dir.path(), data_dir.path(), &prefs_path, None).unwrap();
        assert_eq!(active.id, "ai_v5");
        assert_eq!(active.source, "builtin");

        // Cannot delete built-in template.
        assert!(cfg.delete_imported_template(data_dir.path(), &prefs_path, "ai_v5").is_err());

        // Switch to imported then delete it -> falls back cleanly to built-in default.
        cfg.select_template(res_dir.path(), data_dir.path(), &prefs_path, &imported.id).unwrap();
        cfg.delete_imported_template(data_dir.path(), &prefs_path, &imported.id).unwrap();
        assert!(!data_dir.path().join(&imported.file).exists());

        let after_delete = cfg.to_app_info("0.1.0", res_dir.path(), data_dir.path(), &prefs_path).unwrap();
        assert_eq!(after_delete.active_template_id, "ai_v5");
        assert_eq!(after_delete.templates.len(), 1);
    }
}
