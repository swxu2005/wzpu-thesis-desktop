package cn.edu.wzpt.thesis.validation;

import cn.edu.wzpt.thesis.model.ThesisDocument;
import cn.edu.wzpt.thesis.model.ThesisDocument.Node;
import cn.edu.wzpt.thesis.model.ThesisDocument.RichTextDocument;

import java.io.ByteArrayInputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Base64;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import javax.xml.XMLConstants;
import javax.xml.parsers.DocumentBuilderFactory;
import org.w3c.dom.Document;
import org.w3c.dom.Element;
import org.w3c.dom.NamedNodeMap;

public class ThesisValidator {
    public static final int MAX_TABLE_ROWS = 500;
    public static final int MAX_TABLE_COLUMNS = 50;
    public static final int MAX_LIST_DEPTH = 10;
    public static final int MAX_NODE_DEPTH = 64;
    private static final int MAX_OMML_LENGTH = 100_000;
    private static final int MAX_OMML_ELEMENTS = 2_000;
    private static final String OMML_NS = "http://schemas.openxmlformats.org/officeDocument/2006/math";
    private static final String WML_NS = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    private static final String XML_NS = "http://www.w3.org/XML/1998/namespace";
    private static final String XMLNS_NS = "http://www.w3.org/2000/xmlns/";
    private static final Set<String> ALLOWED_WML_STYLE_ELEMENTS = Set.of(
            "rPr", "rFonts", "b", "bCs", "i", "iCs", "sz", "szCs", "color");

    public void validateForExport(ThesisDocument thesis) {
        List<String> errors = new ArrayList<>();
        if (thesis == null) {
            throw new ThesisValidationException(List.of("论文数据不能为空"));
        }
        if (thesis.schemaVersion() != 2) {
            errors.add("schemaVersion 必须为 2");
        }
        validateMetadata(thesis.metadata(), errors);
        validateFrontMatter(thesis.frontMatter(), errors);
        validateBody(thesis, errors);
        if (thesis.backMatter() == null || isEmpty(thesis.backMatter().acknowledgements())) {
            errors.add("致谢不能为空");
        } else {
            validateTextBlocks(thesis.backMatter().acknowledgements().content(), errors);
            if (thesis.backMatter().references() != null
                    && thesis.backMatter().references().stream().anyMatch(Objects::isNull)) {
                errors.add("参考文献条目不能为空");
            }
        }
        if (!errors.isEmpty()) {
            throw new ThesisValidationException(errors);
        }
    }

    private void validateMetadata(ThesisDocument.Metadata metadata, List<String> errors) {
        if (metadata == null) {
            errors.add("metadata 不能为空");
            return;
        }
        requireText(metadata.title(), "题目", errors);
        requireText(metadata.className(), "班级", errors);
        requireText(metadata.major(), "专业", errors);
        List<ThesisDocument.Student> students = metadata.students();
        if (students == null || students.isEmpty() || students.size() > 2) {
            errors.add("作者人数必须为 1—2 人");
        } else {
            for (int index = 0; index < students.size(); index++) {
                ThesisDocument.Student student = students.get(index);
                if (student == null) {
                    errors.add("作者 " + (index + 1) + " 不能为空");
                    continue;
                }
                requireText(student.name(), "作者 " + (index + 1) + " 姓名", errors);
                requireText(student.studentId(), "作者 " + (index + 1) + " 学号", errors);
            }
        }
        if (metadata.advisor() == null) {
            errors.add("指导教师不能为空");
        } else {
            requireText(metadata.advisor().name(), "指导教师姓名", errors);
            requireText(metadata.advisor().title(), "指导教师职称", errors);
        }
        if (metadata.submission() == null
                || metadata.submission().year() < 2000
                || metadata.submission().month() < 1
                || metadata.submission().month() > 12) {
            errors.add("提交年月不合法");
        }
    }

    private void validateFrontMatter(ThesisDocument.FrontMatter frontMatter, List<String> errors) {
        if (frontMatter == null) {
            errors.add("frontMatter 不能为空");
            return;
        }
        if (isEmpty(frontMatter.foreword())) {
            errors.add("前言不能为空");
        } else {
            validateTextBlocks(frontMatter.foreword().content(), errors);
        }
        if (isEmpty(frontMatter.abstractText())) {
            errors.add("摘要不能为空");
        } else {
            validateTextBlocks(frontMatter.abstractText().content(), errors);
        }
        if (frontMatter.keywords() == null || frontMatter.keywords().stream().noneMatch(this::hasText)) {
            errors.add("关键词不能为空");
        } else if (frontMatter.keywords().stream().anyMatch(keyword -> !hasText(keyword))) {
            errors.add("关键词条目不能为空");
        }
    }

    private void validateBody(ThesisDocument thesis, List<String> errors) {
        RichTextDocument body = thesis.body();
        if (isEmpty(body)) {
            errors.add("正文不能为空");
            return;
        }
        List<Node> headings = body.content().stream()
                .filter(Objects::nonNull)
                .filter(node -> "heading".equals(node.type()))
                .toList();
        if (headings.stream().noneMatch(node -> node.headingLevel() == 1)) {
            errors.add("正文至少需要一个一级标题");
        }
        int previousLevel = 0;
        for (Node heading : headings) {
            int level = heading.headingLevel();
            if (level < 1 || level > 4) {
                errors.add("标题级别必须为 1—4");
            } else if (previousLevel > 0 && level > previousLevel + 1) {
                errors.add("标题层级不能跳级");
            }
            previousLevel = level;
        }
        Node lastChapter = headings.stream()
                .filter(node -> node.headingLevel() == 1)
                .reduce((first, second) -> second)
                .orElse(null);
        if (lastChapter != null && !"毕业设计小结".equals(textOf(lastChapter).trim())) {
            errors.add("最后一章标题必须为“毕业设计小结”");
        }
        Map<String, ThesisDocument.Asset> assets = uniqueAssets(thesis.assets(), errors);
        Set<String> references = uniqueReferences(thesis.backMatter(), errors);
        Set<String> targets = new HashSet<>();
        for (Node node : body.content()) {
            validateBodyBlock(node, assets, targets, errors);
        }
        for (Node node : body.content()) {
            validateInlineTargets(node, targets, references, errors);
        }
    }

    private void validateTextBlocks(List<Node> nodes, List<String> errors) {
        for (Node node : nodes) {
            if (node == null || node.type() == null) {
                errors.add("正文节点类型不能为空");
                continue;
            }
            if (!"paragraph".equals(node.type())) {
                errors.add("此区域只支持段落节点：" + node.type());
                continue;
            }
            validateInline(node.children(), errors);
        }
    }

    private Map<String, ThesisDocument.Asset> uniqueAssets(
            List<ThesisDocument.Asset> assetList,
            List<String> errors
    ) {
        java.util.LinkedHashMap<String, ThesisDocument.Asset> assets = new java.util.LinkedHashMap<>();
        if (assetList == null) {
            return assets;
        }
        for (ThesisDocument.Asset asset : assetList) {
            if (asset == null || !hasText(asset.id()) || !hasText(asset.fileName())
                    || !List.of("image/png", "image/jpeg").contains(asset.mediaType())
                    || !hasText(asset.dataBase64())) {
                errors.add("图片资源字段不完整或格式不受支持");
                continue;
            }
            try {
                Base64.getDecoder().decode(asset.dataBase64());
            } catch (IllegalArgumentException exception) {
                errors.add("图片资源不是合法 Base64：" + asset.id());
            }
            if (assets.put(asset.id(), asset) != null) {
                errors.add("图片资源 ID 重复：" + asset.id());
            }
        }
        return assets;
    }

    private Set<String> uniqueReferences(ThesisDocument.BackMatter backMatter, List<String> errors) {
        Set<String> ids = new HashSet<>();
        if (backMatter == null || backMatter.references() == null) {
            return ids;
        }
        for (ThesisDocument.Reference reference : backMatter.references()) {
            if (reference == null) {
                continue;
            }
            if (!validId(reference.id(), "ref_")
                    || !List.of("M", "C", "N", "J", "D", "R", "S", "P").contains(reference.type())
                    || reference.authors() == null || reference.authors().stream().noneMatch(this::hasText)
                    || !hasText(reference.title())) {
                errors.add("结构化参考文献字段不完整：" + reference.id());
            }
            if (hasText(reference.id()) && !ids.add(reference.id())) {
                errors.add("参考文献 ID 重复：" + reference.id());
            }
        }
        return ids;
    }

    private void validateBodyBlock(
            Node node,
            Map<String, ThesisDocument.Asset> assets,
            Set<String> targets,
            List<String> errors
    ) {
        if (node == null || node.type() == null) {
            errors.add("正文节点类型不能为空");
            return;
        }
        switch (node.type()) {
            case "heading" -> {
                validateStableTarget(node, "sec_", targets, errors);
                validateInline(node.children(), errors);
            }
            case "paragraph" -> validateInline(node.children(), assets, errors);
            case "codeBlock" -> {
                if (node.children().stream().anyMatch(child -> child == null || !"text".equals(child.type()))) {
                    errors.add("代码块只支持文本节点");
                } else {
                    validateInline(node.children(), errors);
                }
            }
            case "figure" -> {
                validateStableTarget(node, "fig_", targets, errors);
                requireAttribute(node, "caption", "图片题名", errors);
                String assetId = node.attribute("assetId");
                if (!hasText(assetId) || !assets.containsKey(assetId)) {
                    errors.add("图片资源不存在：" + assetId);
                }
            }
            case "formulaBlock" -> validateFormula(node, errors);
            case "bulletList", "orderedList" -> validateList(node, assets, errors, 1);
            case "table" -> {
                validateStableTarget(node, "tbl_", targets, errors);
                requireAttribute(node, "caption", "表格题名", errors);
                if (node.children().isEmpty()) {
                    errors.add("表格至少需要一行");
                    break;
                }
                if (node.children().size() > MAX_TABLE_ROWS) {
                    errors.add("表格行数不能超过 " + MAX_TABLE_ROWS);
                    break;
                }
                Node firstRow = node.children().getFirst();
                if (firstRow == null || !"tableRow".equals(firstRow.type()) || firstRow.children().isEmpty()) {
                    errors.add("表格只能包含非空 tableRow 节点");
                    break;
                }
                int columns = 0;
                boolean invalidColumns = false;
                for (Node cell : firstRow.children()) {
                    int span = cell == null ? 1 : cell.integerAttribute("colspan", 1);
                    if (span < 1 || span > MAX_TABLE_COLUMNS || columns + span > MAX_TABLE_COLUMNS) {
                        errors.add("表格列数必须在 1—" + MAX_TABLE_COLUMNS + " 之间");
                        invalidColumns = true;
                        break;
                    }
                    columns += span;
                }
                if (invalidColumns || columns < 1) {
                    break;
                }
                int totalRows = node.children().size();
                int[] rowSpans = new int[columns];
                for (int rowIndex = 0; rowIndex < totalRows; rowIndex++) {
                    Node row = node.children().get(rowIndex);
                    if (row == null || !"tableRow".equals(row.type()) || row.children().isEmpty()) {
                        errors.add("表格只能包含非空 tableRow 节点");
                        continue;
                    }
                    boolean[] occupied = new boolean[columns];
                    for (int column = 0; column < columns; column++) occupied[column] = rowSpans[column] > 0;
                    int[] nextRowSpans = new int[columns];
                    for (int column = 0; column < columns; column++) nextRowSpans[column] = Math.max(0, rowSpans[column] - 1);
                    int nextColumn = 0;
                    for (Node cell : row.children()) {
                        if (cell == null || !"tableCell".equals(cell.type()) || cell.children().isEmpty()) {
                            errors.add("表格行只能包含非空 tableCell 节点");
                            continue;
                        }
                        int colspan = cell.integerAttribute("colspan", 1);
                        int rowspan = cell.integerAttribute("rowspan", 1);
                        String textAlign = cell.attribute("textAlign");
                        if (textAlign != null && !Set.of("left", "center", "right").contains(textAlign)) {
                            errors.add("表格单元格包含无效的对齐方式");
                        }
                        while (nextColumn < columns && occupied[nextColumn]) nextColumn++;
                        if (colspan < 1 || rowspan < 1 || colspan > MAX_TABLE_COLUMNS
                                || rowIndex + rowspan > totalRows || nextColumn + colspan > columns) {
                            errors.add("表格包含无效的合并单元格");
                            continue;
                        }
                        for (int column = nextColumn; column < nextColumn + colspan; column++) {
                            if (occupied[column]) errors.add("表格合并单元格发生重叠");
                            occupied[column] = true;
                            if (rowspan > 1) nextRowSpans[column] = rowspan - 1;
                        }
                        nextColumn += colspan;
                        for (Node cellParagraph : cell.children()) {
                            if (cellParagraph == null || !"paragraph".equals(cellParagraph.type())) {
                                errors.add("表格单元格只支持段落节点");
                            } else {
                                validateInline(cellParagraph.children(), assets, errors);
                            }
                        }
                    }
                    for (boolean filled : occupied) if (!filled) {
                        errors.add("表格每行的有效列数必须一致");
                        break;
                    }
                    rowSpans = nextRowSpans;
                }
            }
            default -> errors.add("不支持的正文节点类型：" + node.type());
        }
    }

    private void validateList(Node list, Map<String, ThesisDocument.Asset> assets, List<String> errors, int depth) {
        if (depth > MAX_LIST_DEPTH) {
            errors.add("列表嵌套层级不能超过 " + MAX_LIST_DEPTH);
            return;
        }
        if (list.children().isEmpty() || list.children().stream().anyMatch(item -> item == null || !"listItem".equals(item.type()))) {
            errors.add("列表只能包含非空 listItem 节点");
            return;
        }
        if ("orderedList".equals(list.type())) {
            String format = list.attribute("format");
            if (!List.of("parentheses", "circled").contains(format)) errors.add("有序列表编号格式不受支持");
            if (list.integerAttribute("start", 0) < 1) errors.add("有序列表起始编号必须大于 0");
            if ("circled".equals(format) && list.integerAttribute("start", 1) + list.children().size() - 1 > 50) {
                errors.add("带圈数字有序列表最多编号到 50");
            }
        }
        for (Node item : list.children()) {
            if (item.children().isEmpty()) {
                errors.add("列表项不能为空");
                continue;
            }
            for (Node child : item.children()) {
                if (child == null) {
                    errors.add("列表项内容不能为空");
                } else if ("paragraph".equals(child.type())) {
                    validateInline(child.children(), assets, errors);
                } else if (List.of("bulletList", "orderedList").contains(child.type())) {
                    validateList(child, assets, errors, depth + 1);
                } else {
                    errors.add("列表项只支持段落或下级列表");
                }
            }
        }
    }

    private void validateFormula(Node node, List<String> errors) {
        if (!hasText(node.attribute("latex"))) errors.add("LaTeX 公式不能为空");
        String omml = node.attribute("omml");
        if (!hasText(omml)) {
            errors.add("公式缺少可编辑的 Word 公式数据");
        } else {
            String error = validateOmmlXml(omml);
            if (error != null) errors.add(error);
        }
    }

    public static String validateOmmlXml(String omml) {
        if (omml == null || omml.isBlank()) return "公式缺少可编辑的 Word 公式数据";
        if (omml.length() > MAX_OMML_LENGTH) return "公式 OMML 数据超出长度限制";
        try {
            DocumentBuilderFactory factory = DocumentBuilderFactory.newInstance();
            factory.setNamespaceAware(true);
            factory.setXIncludeAware(false);
            factory.setExpandEntityReferences(false);
            factory.setFeature(XMLConstants.FEATURE_SECURE_PROCESSING, true);
            factory.setFeature("http://apache.org/xml/features/disallow-doctype-decl", true);
            factory.setFeature("http://xml.org/sax/features/external-general-entities", false);
            factory.setFeature("http://xml.org/sax/features/external-parameter-entities", false);
            factory.setFeature("http://apache.org/xml/features/nonvalidating/load-external-dtd", false);
            Document doc = factory.newDocumentBuilder()
                    .parse(new ByteArrayInputStream(omml.getBytes(StandardCharsets.UTF_8)));
            Element root = doc.getDocumentElement();
            if (root == null || !OMML_NS.equals(root.getNamespaceURI()) || !"oMath".equals(root.getLocalName())) {
                return "公式 OMML 根节点必须为 m:oMath";
            }
            int[] elementCount = {0};
            return validateOmmlNode(root, 1, elementCount);
        } catch (Exception exception) {
            return "公式 OMML 包含非法或不安全的 XML 内容";
        }
    }

    private static String validateOmmlNode(org.w3c.dom.Node node, int depth, int[] elementCount) {
        if (depth > MAX_NODE_DEPTH) return "公式 OMML 嵌套层级过深";
        short type = node.getNodeType();
        if (type == org.w3c.dom.Node.TEXT_NODE || type == org.w3c.dom.Node.CDATA_SECTION_NODE) {
            return null;
        }
        if (type != org.w3c.dom.Node.ELEMENT_NODE) {
            return "公式 OMML 包含不允许的 XML 节点";
        }
        if (++elementCount[0] > MAX_OMML_ELEMENTS) {
            return "公式 OMML 元素数量超出限制";
        }
        String ns = node.getNamespaceURI();
        String localName = node.getLocalName();
        boolean isMath = OMML_NS.equals(ns);
        boolean isAllowedWml = WML_NS.equals(ns) && ALLOWED_WML_STYLE_ELEMENTS.contains(localName);
        if (!isMath && !isAllowedWml) {
            return "公式 OMML 包含不允许的元素：" + node.getNodeName();
        }
        NamedNodeMap attrs = node.getAttributes();
        if (attrs != null) {
            for (int i = 0; i < attrs.getLength(); i++) {
                org.w3c.dom.Node attr = attrs.item(i);
                String attrNs = attr.getNamespaceURI();
                if (XMLNS_NS.equals(attrNs)) continue;
                boolean allowedAttr = OMML_NS.equals(attrNs)
                        || (XML_NS.equals(attrNs) && "space".equals(attr.getLocalName()))
                        || (isAllowedWml && WML_NS.equals(attrNs));
                if (!allowedAttr) {
                    return "公式 OMML 包含不允许的属性：" + attr.getNodeName();
                }
            }
        }
        for (org.w3c.dom.Node child = node.getFirstChild(); child != null; child = child.getNextSibling()) {
            String error = validateOmmlNode(child, depth + 1, elementCount);
            if (error != null) return error;
        }
        return null;
    }

    private void validateInlineTargets(
            Node node,
            Set<String> targets,
            Set<String> references,
            List<String> errors
    ) {
        validateInlineTargets(node, targets, references, errors, 1);
    }

    private void validateInlineTargets(
            Node node,
            Set<String> targets,
            Set<String> references,
            List<String> errors,
            int depth
    ) {
        if (node == null) {
            return;
        }
        if (depth > MAX_NODE_DEPTH) {
            errors.add("论文内容嵌套层级过深");
            return;
        }
        if ("crossReference".equals(node.type()) && !targets.contains(node.attribute("targetId"))) {
            errors.add("交叉引用目标不存在：" + node.attribute("targetId"));
        }
        if ("citation".equals(node.type()) && !references.contains(node.attribute("referenceId"))) {
            errors.add("正文引文目标不存在：" + node.attribute("referenceId"));
        }
        node.children().forEach(child -> validateInlineTargets(child, targets, references, errors, depth + 1));
    }

    private void validateInline(List<Node> nodes, List<String> errors) {
        validateInline(nodes, null, errors);
    }

    private void validateInline(List<Node> nodes, Map<String, ThesisDocument.Asset> assets, List<String> errors) {
        for (Node child : nodes) {
            List<String> supported = assets == null
                    ? List.of("text", "crossReference", "citation")
                    : List.of("text", "crossReference", "citation", "inlineFormula");
            if (child == null || !supported.contains(child.type())
                    || !child.children().isEmpty()) {
                errors.add("段落包含不受支持的行内节点");
            } else if ("text".equals(child.type()) && child.text() == null) {
                errors.add("文本节点缺少 text");
            } else if ("text".equals(child.type()) && child.marks() != null
                    && child.marks().stream().anyMatch(mark -> mark == null || !"code".equals(mark.type()))) {
                errors.add("文本节点只支持 code 标记");
            } else if ("crossReference".equals(child.type())
                    && !List.of("label", "page").contains(child.attribute("display"))) {
                errors.add("交叉引用 display 必须为 label 或 page");
            } else if ("inlineFormula".equals(child.type())) {
                validateFormula(child, errors);
            }
        }
    }

    private void validateStableTarget(Node node, String prefix, Set<String> targets, List<String> errors) {
        String id = node.attribute("id");
        if (!validId(id, prefix)) {
            errors.add("节点 ID 不合法：" + id);
        } else if (!targets.add(id)) {
            errors.add("节点 ID 重复：" + id);
        }
    }

    private boolean validId(String id, String prefix) {
        return id != null && id.matches(prefix + "[A-Za-z0-9_]{1,35}");
    }

    private void requireAttribute(Node node, String name, String label, List<String> errors) {
        if (!hasText(node.attribute(name))) {
            errors.add(label + "不能为空");
        }
    }

    private boolean isEmpty(RichTextDocument document) {
        return document == null
                || !"doc".equals(document.type())
                || document.content() == null
                || document.content().stream().allMatch(node -> textOf(node).isBlank());
    }

    private String textOf(Node node) {
        return textOf(node, 1);
    }

    private String textOf(Node node, int depth) {
        if (node == null || depth > MAX_NODE_DEPTH) {
            return "";
        }
        String ownText = node.text() == null ? "" : node.text();
        return ownText + node.children().stream().map(child -> textOf(child, depth + 1)).reduce("", String::concat);
    }

    private void requireText(String value, String label, List<String> errors) {
        if (!hasText(value)) {
            errors.add(label + "不能为空");
        }
    }

    private boolean hasText(String value) {
        return value != null && !value.isBlank();
    }
}
