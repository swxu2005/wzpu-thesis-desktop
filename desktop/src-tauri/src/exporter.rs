use crate::config::ResolvedExporter;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Serialize)]
struct CliExportRequest<'a> {
    workspace: &'a str,
    version: &'a str,
    template: &'a str,
    output: &'a str,
}

#[derive(Debug, Deserialize)]
struct CliErrorPayload {
    code: String,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    errors: Vec<String>,
}

pub fn run_exporter(
    exporter: &ResolvedExporter,
    workspace_dir: &Path,
    version_rel: &str,
    template_path: &Path,
    output_path: &Path,
) -> Result<(), String> {
    let jar_dir = exporter
        .jar_path
        .parent()
        .ok_or_else(|| format!("无法定位导出器目录：{}", exporter.jar_path.display()))?;
    let jar_name = exporter
        .jar_path
        .file_name()
        .ok_or_else(|| format!("无效的导出器文件名：{}", exporter.jar_path.display()))?;

    let payload = serde_json::to_vec(&CliExportRequest {
        workspace: &workspace_dir.to_string_lossy(),
        version: version_rel,
        template: &template_path.to_string_lossy(),
        output: &output_path.to_string_lossy(),
    })
    .map_err(|err| format!("构造导出参数失败：{err}"))?;

    // Pass only pure-ASCII arguments to java.exe and send all Unicode paths over UTF-8 stdin,
    // avoiding Windows ANSI codepage (CP_ACP) mangling of Chinese filenames in java.exe argv.
    let mut cmd = Command::new(&exporter.java_bin);
    cmd.current_dir(jar_dir)
        .arg("-Djava.awt.headless=true")
        .arg("-Dfile.encoding=UTF-8")
        .arg("-jar")
        .arg(jar_name)
        .arg("--stdin-json")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|err| format!("无法启动 DOCX 导出程序（{}）：{err}", exporter.java_bin.display()))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&payload)
            .map_err(|err| format!("传递导出参数失败：{err}"))?;
    }

    // Drain stdout/stderr on background threads so large output never deadlocks pipe buffers.
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });

    let deadline = Instant::now() + Duration::from_secs(exporter.timeout_seconds);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_handle.join();
                    let _ = stderr_handle.join();
                    return Err(format!(
                        "导出 Word 超时（超过 {} 秒），已中止导出任务",
                        exporter.timeout_seconds
                    ));
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("等待导出进程结束失败：{err}"));
            }
        }
    };

    let _stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    if status.success() {
        return Ok(());
    }

    let stderr_text = String::from_utf8_lossy(&stderr).trim().to_string();
    Err(parse_cli_error(&stderr_text, status.code()))
}

fn parse_cli_error(stderr_text: &str, exit_code: Option<i32>) -> String {
    for line in stderr_text.lines().rev() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        if let Ok(payload) = serde_json::from_str::<CliErrorPayload>(trimmed) {
            return match payload.code.as_str() {
                "VALIDATION_ERROR" if !payload.errors.is_empty() => {
                    format!("论文内容未满足导出要求：\n{}", payload.errors.join("\n"))
                }
                _ => payload
                    .message
                    .filter(|m| !m.trim().is_empty())
                    .unwrap_or_else(|| "导出 Word 失败".to_string()),
            };
        }
    }

    if !stderr_text.is_empty() {
        format!("导出 Word 失败：{stderr_text}")
    } else {
        format!(
            "导出 Word 失败（退出码：{}）",
            exit_code.map_or_else(|| "未知".to_string(), |c| c.to_string())
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::workspace;
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;
    use tempfile::tempdir;

    #[test]
    fn parses_structured_validation_and_io_errors() {
        let validation = parse_cli_error(
            r#"{"code":"VALIDATION_ERROR","errors":["题目不能为空","致谢不能为空"]}"#,
            Some(2),
        );
        assert!(validation.contains("题目不能为空"));
        assert!(validation.contains("致谢不能为空"));

        let io_err = parse_cli_error(
            r#"some jvm notice
{"code":"IO_OR_FORMAT_ERROR","message":"找不到 DOCX 模板"}"#,
            Some(3),
        );
        assert_eq!(io_err, "找不到 DOCX 模板");
    }

    #[test]
    fn end_to_end_workspace_copy_and_export_with_trimmed_jre() {
        let resources_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../resources");
        let cfg = AppConfig::load(&resources_dir).expect("desktop/resources/config/app.json must load");
        let template = cfg
            .resolve_builtin_template(&resources_dir, None)
            .expect("v5 template must exist");
        let resolved_exporter = cfg
            .resolve_exporter(&resources_dir)
            .expect("trimmed JRE and thesis-exporter.jar must exist");

        let root = tempdir().unwrap();
        let ws_origin = root.path().join("thesis_a");
        fs::create_dir(&ws_origin).unwrap();

        let (ws, _) = workspace::create_workspace(&ws_origin).unwrap();

        // Valid 1x1 PNG image bytes
        let png_bytes: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00,
            0x00, 0xB5, 0x1C, 0x0C, 0x02, 0x00, 0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, 0x54, 0x78,
            0xDA, 0x63, 0x64, 0xF8, 0x0F, 0x00, 0x01, 0x05, 0x01, 0x02, 0x27, 0x18, 0xE3, 0x66,
            0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let asset = workspace::import_asset(&ws, "系统架构图.png", png_bytes).unwrap();

        let full_doc = json!({
            "schemaVersion": 2,
            "metadata": {
                "title": "本地桌面版毕业设计文档编辑器端到端测试",
                "students": [
                    { "name": "张三", "studentId": "2023123456" },
                    { "name": "李四", "studentId": "2023123457" }
                ],
                "className": "人工智能2301",
                "major": "人工智能技术应用",
                "advisor": { "name": "王老师", "title": "教授" },
                "submission": { "year": 2026, "month": 5 }
            },
            "frontMatter": {
                "foreword": { "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "前言正文内容。" }] }] },
                "abstractText": { "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "摘要正文内容。" }] }] },
                "keywords": ["桌面端", "Tauri", "结构化排版"]
            },
            "body": {
                "type": "doc",
                "content": [
                    { "type": "heading", "attrs": { "id": "sec_intro", "level": 1 }, "content": [{ "type": "text", "text": "绪论" }] },
                    { "type": "heading", "attrs": { "id": "sec_arch", "level": 2 }, "content": [{ "type": "text", "text": "系统架构" }] },
                    {
                        "type": "paragraph",
                        "content": [
                            { "type": "text", "text": "系统架构如" },
                            { "type": "crossReference", "attrs": { "targetId": "fig_arch", "display": "label" } },
                            { "type": "text", "text": "所示，公式为" },
                            { "type": "inlineFormula", "attrs": { "latex": "x^2", "omml": "<m:oMath xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"><m:sSup><m:e><m:r><m:t>x</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup></m:oMath>" } },
                            { "type": "text", "text": "，参见" },
                            { "type": "citation", "attrs": { "referenceId": "ref_1" } },
                            { "type": "text", "text": "。" }
                        ]
                    },
                    { "type": "figure", "attrs": { "id": "fig_arch", "assetId": asset.asset_id, "caption": "离线架构图" } },
                    { "type": "heading", "attrs": { "id": "sec_summary", "level": 1 }, "content": [{ "type": "text", "text": "毕业设计小结" }] },
                    { "type": "paragraph", "content": [{ "type": "text", "text": "小结内容。" }] }
                ]
            },
            "backMatter": {
                "acknowledgements": { "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "感谢指导教师悉心指导。" }] }] },
                "references": [{
                    "id": "ref_1", "type": "M", "authors": ["陈明"], "title": "桌面应用工程实践",
                    "source": null, "place": "北京", "publisher": "清华大学出版社",
                    "year": 2026, "volume": null, "issue": null, "pages": null
                }]
            },
            "assets": []
        });

        workspace::save_version(&ws, 1, full_doc).unwrap();
        let v2 = workspace::create_version(&ws, 1, Some("终稿版".into())).unwrap();
        workspace::set_version_status(&ws, v2.version_no, "FINAL").unwrap();

        // Copy workspace folder to a brand-new location to verify portability.
        let ws_copied = root.path().join("migrated_copy");
        fs::create_dir_all(ws_copied.join("versions")).unwrap();
        fs::create_dir_all(ws_copied.join("assets")).unwrap();
        fs::copy(ws.join("workspace.json"), ws_copied.join("workspace.json")).unwrap();
        for entry in fs::read_dir(ws.join("versions")).unwrap() {
            let p = entry.unwrap().path();
            fs::copy(&p, ws_copied.join("versions").join(p.file_name().unwrap())).unwrap();
        }
        for entry in fs::read_dir(ws.join("assets")).unwrap() {
            let p = entry.unwrap().path();
            fs::copy(&p, ws_copied.join("assets").join(p.file_name().unwrap())).unwrap();
        }

        let (copied_canonical, opened) = workspace::open_workspace(&ws_copied).unwrap();
        assert_eq!(opened.active_version_no, 2);
        assert_eq!(opened.current_version.meta.status, "FINAL");

        let version_rel = workspace::resolve_version_relative_path(&copied_canonical, 2).unwrap();
        let output_docx = root.path().join("导出测试论文.docx");
        run_exporter(
            &resolved_exporter,
            &copied_canonical,
            &version_rel,
            &template.path,
            &output_docx,
        )
        .expect("end-to-end export with trimmed JRE must succeed");

        let meta = fs::metadata(&output_docx).unwrap();
        assert!(meta.len() > 10_000, "exported DOCX should be non-trivial size");
    }
}
