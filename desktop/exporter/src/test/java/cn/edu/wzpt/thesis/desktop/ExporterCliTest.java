package cn.edu.wzpt.thesis.desktop;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Base64;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

import static org.assertj.core.api.Assertions.assertThat;

class ExporterCliTest {
    private static final byte[] ONE_BY_ONE_PNG = Base64.getDecoder().decode(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=");

    private static Path baselineTemplate() {
        return Path.of("..", "..", "refs", "人工智能学院毕业设计文档_模板_工程化_v5.docx").toAbsolutePath().normalize();
    }

    @Test
    void exportsValidWorkspaceWithReferencedAssets(@TempDir Path tempDir) throws IOException {
        Path workspace = createValidWorkspace(tempDir, true);
        Path output = tempDir.resolve("out").resolve("thesis.docx");
        ByteArrayOutputStream errBytes = new ByteArrayOutputStream();

        int code = ExporterCli.run(new String[]{
                "--workspace", workspace.toString(),
                "--version", "versions/v1.json",
                "--template", baselineTemplate().toString(),
                "--output", output.toString()
        }, new PrintStream(errBytes, true, StandardCharsets.UTF_8));

        assertThat(code).isEqualTo(0);
        assertThat(errBytes.toString(StandardCharsets.UTF_8)).isBlank();
        assertThat(output).isRegularFile();

        byte[] docxBytes = Files.readAllBytes(output);
        String documentXml = readZipEntry(docxBytes, "word/document.xml");
        assertThat(documentXml)
                .contains("桌面版结构化论文测试")
                .contains("张三（学号：2023123456）")
                .contains("系统总体架构")
                .contains("毕业设计小结")
                .doesNotContain("<w:sdt");
    }

    @Test
    void exportsViaUtf8StdinJsonWithUnicodePaths(@TempDir Path tempDir) throws IOException {
        Path workspace = createValidWorkspace(tempDir, true);
        Path output = tempDir.resolve("中文输出目录").resolve("导出测试论文.docx");
        ByteArrayOutputStream errBytes = new ByteArrayOutputStream();
        String payload = new tools.jackson.databind.ObjectMapper().writeValueAsString(java.util.Map.of(
                "workspace", workspace.toString(),
                "version", "versions/v1.json",
                "template", baselineTemplate().toString(),
                "output", output.toString()
        ));

        int code = ExporterCli.run(
                new String[]{"--stdin-json"},
                new ByteArrayInputStream(payload.getBytes(StandardCharsets.UTF_8)),
                new PrintStream(errBytes, true, StandardCharsets.UTF_8)
        );

        assertThat(code).isEqualTo(0);
        assertThat(errBytes.toString(StandardCharsets.UTF_8)).isBlank();
        assertThat(output).isRegularFile();
    }

    @Test
    void returnsExitCode2WithStructuredValidationErrorsWhenAssetMissing(@TempDir Path tempDir) throws IOException {
        Path workspace = createValidWorkspace(tempDir, false);
        Path output = tempDir.resolve("missing-asset.docx");
        ByteArrayOutputStream errBytes = new ByteArrayOutputStream();

        int code = ExporterCli.run(new String[]{
                "--workspace", workspace.toString(),
                "--version", "versions/v1.json",
                "--template", baselineTemplate().toString(),
                "--output", output.toString()
        }, new PrintStream(errBytes, true, StandardCharsets.UTF_8));

        assertThat(code).isEqualTo(2);
        assertThat(output).doesNotExist();
        assertThat(errBytes.toString(StandardCharsets.UTF_8))
                .contains("\"code\":\"VALIDATION_ERROR\"")
                .contains("图片资源不存在：asset_arch1");
    }

    @Test
    void rejectsPathTraversalInVersionAndAssetManifest(@TempDir Path tempDir) throws IOException {
        Path workspace = createValidWorkspace(tempDir, true);
        Path output = tempDir.resolve("traversal.docx");
        ByteArrayOutputStream errBytes = new ByteArrayOutputStream();

        int versionCode = ExporterCli.run(new String[]{
                "--workspace", workspace.toString(),
                "--version", "../workspace.json",
                "--template", baselineTemplate().toString(),
                "--output", output.toString()
        }, new PrintStream(errBytes, true, StandardCharsets.UTF_8));

        assertThat(versionCode).isEqualTo(3);
        assertThat(errBytes.toString(StandardCharsets.UTF_8)).contains("IO_OR_FORMAT_ERROR");

        Files.writeString(workspace.resolve("workspace.json"), """
                {
                  "workspaceVersion": 1,
                  "assets": {
                    "asset_arch1": {
                      "file": "../outside.png",
                      "originalName": "outside.png",
                      "mediaType": "image/png"
                    }
                  }
                }
                """, StandardCharsets.UTF_8);
        errBytes.reset();

        int assetCode = ExporterCli.run(new String[]{
                "--workspace", workspace.toString(),
                "--version", "versions/v1.json",
                "--template", baselineTemplate().toString(),
                "--output", output.toString()
        }, new PrintStream(errBytes, true, StandardCharsets.UTF_8));

        assertThat(assetCode).isEqualTo(3);
        assertThat(errBytes.toString(StandardCharsets.UTF_8)).contains("图片资源路径越界");
    }

    private Path createValidWorkspace(Path root, boolean includeAssetFile) throws IOException {
        Path workspace = root.resolve("ws");
        Files.createDirectories(workspace.resolve("versions"));
        Files.createDirectories(workspace.resolve("assets"));

        if (includeAssetFile) {
            Files.write(workspace.resolve("assets/asset_arch1.png"), ONE_BY_ONE_PNG);
        }

        Files.writeString(workspace.resolve("workspace.json"), """
                {
                  "workspaceVersion": 1,
                  "nextVersionNo": 2,
                  "activeVersionNo": 1,
                  "versions": [
                    { "versionNo": 1, "file": "versions/v1.json", "status": "DRAFT" }
                  ],
                  "assets": {
                    "asset_arch1": {
                      "file": "assets/asset_arch1.png",
                      "originalName": "architecture.png",
                      "mediaType": "image/png",
                      "width": 1,
                      "height": 1,
                      "sizeBytes": 68
                    }
                  }
                }
                """, StandardCharsets.UTF_8);

        Files.writeString(workspace.resolve("versions/v1.json"), """
                {
                  "schemaVersion": 2,
                  "metadata": {
                    "title": "桌面版结构化论文测试",
                    "students": [{ "name": "张三", "studentId": "2023123456" }],
                    "className": "软件技术2301",
                    "major": "软件技术",
                    "advisor": { "name": "李老师", "title": "副教授" },
                    "submission": { "year": 2026, "month": 5 }
                  },
                  "frontMatter": {
                    "foreword": { "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "前言正文。" }] }] },
                    "abstractText": { "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "摘要正文。" }] }] },
                    "keywords": ["结构化文档", "桌面端"]
                  },
                  "body": {
                    "type": "doc",
                    "content": [
                      { "type": "heading", "attrs": { "id": "sec_intro", "level": 1 }, "content": [{ "type": "text", "text": "绪论" }] },
                      {
                        "type": "paragraph",
                        "content": [
                          { "type": "text", "text": "系统结构如" },
                          { "type": "crossReference", "attrs": { "targetId": "fig_arch1", "display": "label" } },
                          { "type": "text", "text": "所示。" }
                        ]
                      },
                      { "type": "figure", "attrs": { "id": "fig_arch1", "assetId": "asset_arch1", "caption": "系统总体架构" } },
                      { "type": "heading", "attrs": { "id": "sec_summary", "level": 1 }, "content": [{ "type": "text", "text": "毕业设计小结" }] },
                      { "type": "paragraph", "content": [{ "type": "text", "text": "小结正文。" }] }
                    ]
                  },
                  "backMatter": {
                    "acknowledgements": { "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "致谢正文。" }] }] },
                    "references": []
                  },
                  "assets": []
                }
                """, StandardCharsets.UTF_8);
        return workspace;
    }

    private String readZipEntry(byte[] docxBytes, String entryName) throws IOException {
        try (ZipInputStream input = new ZipInputStream(new ByteArrayInputStream(docxBytes))) {
            ZipEntry entry;
            while ((entry = input.getNextEntry()) != null) {
                if (entryName.equals(entry.getName())) {
                    return new String(input.readAllBytes(), StandardCharsets.UTF_8);
                }
            }
        }
        throw new IllegalArgumentException("Missing zip entry: " + entryName);
    }
}
