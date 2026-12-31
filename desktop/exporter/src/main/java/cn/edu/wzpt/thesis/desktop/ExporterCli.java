package cn.edu.wzpt.thesis.desktop;

import cn.edu.wzpt.thesis.export.DocxExportService;
import cn.edu.wzpt.thesis.model.ThesisDocument;
import cn.edu.wzpt.thesis.model.ThesisDocument.Node;
import cn.edu.wzpt.thesis.validation.ThesisValidationException;
import cn.edu.wzpt.thesis.validation.ThesisValidator;
import tools.jackson.core.JacksonException;
import tools.jackson.databind.ObjectMapper;

import java.io.IOException;
import java.io.InputStream;
import java.io.PrintStream;
import java.nio.ByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.Base64;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.regex.Pattern;

public final class ExporterCli {
    private static final int EXIT_OK = 0;
    private static final int EXIT_EXPORT_ERROR = 1;
    private static final int EXIT_VALIDATION_ERROR = 2;
    private static final int EXIT_IO_OR_FORMAT_ERROR = 3;
    private static final Pattern ASSET_ID_PATTERN = Pattern.compile("^[A-Za-z][A-Za-z0-9_]{1,39}$");
    private static final ObjectMapper JSON = new ObjectMapper();

    private ExporterCli() {}

    public static void main(String[] args) {
        System.exit(run(args, System.in, System.err));
    }

    static int run(String[] args, PrintStream err) {
        return run(args, InputStream.nullInputStream(), err);
    }

    static int run(String[] args, InputStream in, PrintStream err) {
        try {
            CliOptions options = parseArgs(args, in);
            export(options);
            return EXIT_OK;
        } catch (ThesisValidationException exception) {
            writeError(err, Map.of("code", "VALIDATION_ERROR", "errors", exception.errors()));
            return EXIT_VALIDATION_ERROR;
        } catch (IllegalArgumentException | IOException | JacksonException exception) {
            writeError(err, Map.of("code", "IO_OR_FORMAT_ERROR", "message", safeMessage(exception)));
            return EXIT_IO_OR_FORMAT_ERROR;
        } catch (Exception exception) {
            writeError(err, Map.of("code", "EXPORT_ERROR", "message", safeMessage(exception)));
            return EXIT_EXPORT_ERROR;
        }
    }

    private static void export(CliOptions options) throws IOException {
        Path workspaceDir = options.workspace().toAbsolutePath().normalize();
        if (!Files.isDirectory(workspaceDir)) {
            throw new IllegalArgumentException("工作区目录不存在：" + workspaceDir);
        }

        Path versionsDir = workspaceDir.resolve("versions").normalize();
        Path versionPath = workspaceDir.resolve(options.version()).normalize();
        if (!versionPath.startsWith(versionsDir) || !Files.isRegularFile(versionPath)) {
            throw new IllegalArgumentException("版本文件不存在或路径越界：" + options.version());
        }

        Path workspaceMetaPath = workspaceDir.resolve("workspace.json");
        if (!Files.isRegularFile(workspaceMetaPath)) {
            throw new IllegalArgumentException("工作区缺少 workspace.json");
        }

        Path templatePath = options.template().toAbsolutePath().normalize();
        if (!Files.isRegularFile(templatePath)) {
            throw new IllegalArgumentException("找不到 DOCX 模板：" + templatePath);
        }

        WorkspaceManifest manifest = JSON.readValue(Files.readString(workspaceMetaPath, StandardCharsets.UTF_8),
                WorkspaceManifest.class);
        ThesisDocument raw = JSON.readValue(Files.readString(versionPath, StandardCharsets.UTF_8),
                ThesisDocument.class);

        List<ThesisDocument.Asset> assets = loadReferencedAssets(workspaceDir, manifest, raw);
        ThesisDocument thesis = new ThesisDocument(
                raw.schemaVersion(),
                raw.metadata(),
                raw.frontMatter(),
                raw.body(),
                raw.backMatter(),
                assets
        );

        byte[] docxBytes = new DocxExportService(templatePath.toString(), new ThesisValidator()).export(thesis);
        writeAtomically(options.output().toAbsolutePath().normalize(), docxBytes);
    }

    private static List<ThesisDocument.Asset> loadReferencedAssets(
            Path workspaceDir,
            WorkspaceManifest manifest,
            ThesisDocument thesis
    ) throws IOException {
        Set<String> referencedIds = new LinkedHashSet<>();
        if (thesis.body() != null && thesis.body().content() != null) {
            collectAssetIds(thesis.body().content(), referencedIds, 0);
        }
        Map<String, WorkspaceAsset> assetIndex = manifest != null && manifest.assets() != null
                ? manifest.assets()
                : Map.of();
        Path assetsDir = workspaceDir.resolve("assets").normalize();
        List<ThesisDocument.Asset> result = new ArrayList<>();

        for (String assetId : referencedIds) {
            if (!ASSET_ID_PATTERN.matcher(assetId).matches()) {
                continue;
            }
            WorkspaceAsset entry = assetIndex.get(assetId);
            if (entry == null || entry.file() == null || entry.file().isBlank()) {
                continue;
            }
            Path assetPath = workspaceDir.resolve(entry.file()).normalize();
            if (!assetPath.startsWith(assetsDir)) {
                throw new IllegalArgumentException("图片资源路径越界：" + assetId);
            }
            if (!Files.isRegularFile(assetPath)) {
                continue;
            }
            byte[] bytes = Files.readAllBytes(assetPath);
            String fileName = entry.originalName() != null && !entry.originalName().isBlank()
                    ? entry.originalName()
                    : assetPath.getFileName().toString();
            result.add(new ThesisDocument.Asset(
                    assetId,
                    fileName,
                    entry.mediaType(),
                    Base64.getEncoder().encodeToString(bytes)
            ));
        }
        return result;
    }

    private static void collectAssetIds(List<Node> nodes, Set<String> assetIds, int depth) {
        if (nodes == null || depth > ThesisValidator.MAX_NODE_DEPTH) {
            return;
        }
        for (Node node : nodes) {
            if (node == null) {
                continue;
            }
            if ("figure".equals(node.type())) {
                String assetId = node.attribute("assetId");
                if (assetId != null && !assetId.isBlank()) {
                    assetIds.add(assetId);
                }
            }
            if (node.content() != null && !node.content().isEmpty()) {
                collectAssetIds(node.content(), assetIds, depth + 1);
            }
        }
    }

    private static void writeAtomically(Path target, byte[] data) throws IOException {
        Path parent = target.getParent();
        if (parent == null) {
            throw new IllegalArgumentException("无效的输出路径：" + target);
        }
        Files.createDirectories(parent);
        Path tempFile = Files.createTempFile(parent, ".thesis-export-", ".tmp");
        try {
            try (FileChannel channel = FileChannel.open(tempFile,
                    StandardOpenOption.WRITE, StandardOpenOption.TRUNCATE_EXISTING)) {
                ByteBuffer buffer = ByteBuffer.wrap(data);
                while (buffer.hasRemaining()) {
                    channel.write(buffer);
                }
                channel.force(true);
            }
            try {
                Files.move(tempFile, target, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
            } catch (AtomicMoveNotSupportedException ignored) {
                Files.move(tempFile, target, StandardCopyOption.REPLACE_EXISTING);
            }
        } finally {
            Files.deleteIfExists(tempFile);
        }
    }

    private static CliOptions parseArgs(String[] args, InputStream in) throws IOException {
        if (args == null || args.length == 0) {
            throw new IllegalArgumentException("缺少命令行参数，需要 --stdin-json 或 --workspace --version --template --output");
        }
        if (args.length == 1 && "--stdin-json".equals(args[0])) {
            String raw = new String(in.readAllBytes(), StandardCharsets.UTF_8);
            if (raw.isBlank()) {
                throw new IllegalArgumentException("标准输入缺少导出参数 JSON");
            }
            CliRequest req = JSON.readValue(raw, CliRequest.class);
            if (req == null) {
                throw new IllegalArgumentException("导出参数 JSON 不能为空");
            }
            String workspace = requireValue(req.workspace(), "workspace");
            String version = requireValue(req.version(), "version");
            String template = requireValue(req.template(), "template");
            String output = requireValue(req.output(), "output");
            return new CliOptions(Path.of(workspace), version, Path.of(template), Path.of(output));
        }
        Map<String, String> values = new LinkedHashMap<>();
        for (int index = 0; index < args.length; index++) {
            String flag = args[index];
            if (!flag.startsWith("--") || index + 1 >= args.length) {
                throw new IllegalArgumentException("无效参数：" + flag);
            }
            values.put(flag, args[++index]);
        }
        String workspace = requireValue(values.get("--workspace"), "--workspace");
        String version = requireValue(values.get("--version"), "--version");
        String template = requireValue(values.get("--template"), "--template");
        String output = requireValue(values.get("--output"), "--output");
        return new CliOptions(Path.of(workspace), version, Path.of(template), Path.of(output));
    }

    private static String requireValue(String value, String name) {
        if (value == null || value.isBlank()) {
            throw new IllegalArgumentException("缺少必要参数：" + name);
        }
        return value;
    }

    private static void writeError(PrintStream err, Map<String, Object> payload) {
        try {
            err.println(JSON.writeValueAsString(payload));
        } catch (JacksonException ignored) {
            err.println("{\"code\":\"EXPORT_ERROR\",\"message\":\"导出失败\"}");
        }
    }

    private static String safeMessage(Throwable throwable) {
        String message = throwable.getMessage();
        return message == null || message.isBlank() ? throwable.getClass().getSimpleName() : message;
    }

    private record CliOptions(Path workspace, String version, Path template, Path output) {}

    private record CliRequest(String workspace, String version, String template, String output) {}

    private record WorkspaceManifest(Map<String, WorkspaceAsset> assets) {}

    private record WorkspaceAsset(String file, String originalName, String mediaType) {}
}
