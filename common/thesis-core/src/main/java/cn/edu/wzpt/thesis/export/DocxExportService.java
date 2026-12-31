package cn.edu.wzpt.thesis.export;

import cn.edu.wzpt.thesis.model.ThesisDocument;
import cn.edu.wzpt.thesis.model.ThesisDocument.Node;
import cn.edu.wzpt.thesis.model.ThesisDocument.RichTextDocument;
import cn.edu.wzpt.thesis.validation.ThesisValidator;
import org.docx4j.math.CTOMath;
import org.docx4j.TraversalUtil;
import org.docx4j.XmlUtils;
import org.docx4j.model.table.TblFactory;
import org.docx4j.openpackaging.packages.WordprocessingMLPackage;
import org.docx4j.openpackaging.parts.Part;
import org.docx4j.openpackaging.parts.WordprocessingML.BinaryPartAbstractImage;
import org.docx4j.openpackaging.parts.WordprocessingML.FooterPart;
import org.docx4j.openpackaging.parts.WordprocessingML.HeaderPart;
import org.docx4j.openpackaging.parts.WordprocessingML.NumberingDefinitionsPart;
import org.docx4j.wml.*;

import java.io.ByteArrayOutputStream;
import java.io.ByteArrayInputStream;
import java.math.BigInteger;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Base64;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import javax.imageio.ImageIO;
import javax.imageio.ImageReader;
import javax.imageio.stream.ImageInputStream;

public class DocxExportService {
    private static final String NBSP_EMPTY_AUTHOR = "\u00A0".repeat(12);
    private static final String COVER_TITLE_PADDING = "\u2007";
    private static final int COVER_TITLE_LINE_WIDTH = 34;
    private static final long MAX_IMAGE_WIDTH_EMU = 5_277_600L;
    private static final int MAX_IMAGE_DIMENSION = 8_192;
    private static final long MAX_IMAGE_PIXELS = 25_000_000L;
    private static final int TABLE_WIDTH_DXA = 8_310;
    private static final BigInteger HEADING_NUM_ID = BigInteger.valueOf(100);
    private final Path templatePath;
    private final ThesisValidator validator;
    private final ObjectFactory factory = new ObjectFactory();

    public DocxExportService(
            String templatePath,
            ThesisValidator validator
    ) {
        this.templatePath = Path.of(templatePath).toAbsolutePath().normalize();
        this.validator = validator;
    }

    public byte[] export(ThesisDocument thesis) {
        validator.validateForExport(thesis);
        if (!Files.isRegularFile(templatePath)) {
            throw new IllegalStateException("找不到 DOCX 模板：" + templatePath);
        }
        try {
            WordprocessingMLPackage document = WordprocessingMLPackage.load(templatePath.toFile());
            TemplateStyles styles = resolveStyles(document);
            installHeadingNumbering(document);
            document.getMainDocumentPart().getDocumentSettingsPart().getJaxbElement()
                    .setUpdateFields(factory.createBooleanDefaultTrue());
            ExportContext context = new ExportContext(document, thesis, styles);
            Map<String, SdtElement> controls = findControls(document);
            fillMetadata(controls, thesis.metadata());
            replaceTextBlock(controls, "front.foreword", thesis.frontMatter().foreword(), styles.body());
            replaceTextBlock(controls, "front.abstract", thesis.frontMatter().abstractText(), styles.body());
            replaceText(controls, "front.keywords", String.join("；", thesis.frontMatter().keywords()));
            setRunFonts(controls.get("front.keywords"), "Times New Roman", "宋体");
            replaceBody(controls, thesis.body(), context);
            replaceTextBlock(controls, "back.acknowledgements", thesis.backMatter().acknowledgements(), styles.body());
            replaceReferences(controls, thesis.backMatter().references(), context);
            removeContentControls(document);

            ByteArrayOutputStream output = new ByteArrayOutputStream();
            document.save(output);
            return output.toByteArray();
        } catch (Exception exception) {
            throw new IllegalStateException("生成 DOCX 失败", exception);
        }
    }

    private TemplateStyles resolveStyles(WordprocessingMLPackage document) throws Exception {
        Map<String, Style> styles = new LinkedHashMap<>();
        for (Style style : document.getMainDocumentPart().getStyleDefinitionsPart().getContents().getStyle()) {
            if (style.getName() != null && styles.put(style.getName().getVal(), style) != null) {
                throw new IllegalStateException("模板样式名称重复：" + style.getName().getVal());
            }
        }
        return new TemplateStyles(
                requiredStyle(styles, "Thesis Body", "paragraph"),
                requiredStyle(styles, "Thesis Figure", "paragraph"),
                requiredStyle(styles, "Thesis Figure Caption", "paragraph"),
                requiredStyle(styles, "Thesis Table Caption", "paragraph"),
                requiredStyle(styles, "Thesis Table Text", "paragraph"),
                requiredStyle(styles, "Thesis Reference", "paragraph"),
                requiredStyle(styles, "Table Grid", "table"),
                Map.of(
                        1, requiredStyle(styles, "heading 1", "paragraph"),
                        2, requiredStyle(styles, "heading 2", "paragraph"),
                        3, requiredStyle(styles, "heading 3", "paragraph"),
                        4, requiredStyle(styles, "heading 4", "paragraph")
                )
        );
    }

    private String requiredStyle(Map<String, Style> styles, String name, String type) {
        Style style = styles.get(name);
        if (style == null) {
            throw new IllegalStateException("模板缺少样式：" + name);
        }
        if (!type.equals(style.getType())) {
            throw new IllegalStateException("模板样式类型错误：" + name + " 应为 " + type);
        }
        return style.getStyleId();
    }

    private void installHeadingNumbering(WordprocessingMLPackage document) throws Exception {
        String xml = """
                <w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
                  <w:abstractNum w:abstractNumId="100">
                    <w:multiLevelType w:val="multilevel"/>
                    <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:suff w:val="space"/><w:lvlText w:val="第%1章"/><w:lvlJc w:val="center"/></w:lvl>
                    <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:suff w:val="space"/><w:lvlText w:val="%1.%2"/><w:lvlJc w:val="left"/></w:lvl>
                    <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:suff w:val="space"/><w:lvlText w:val="%1.%2.%3"/><w:lvlJc w:val="left"/></w:lvl>
                    <w:lvl w:ilvl="3"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:suff w:val="space"/><w:lvlText w:val="%1.%2.%3.%4"/><w:lvlJc w:val="left"/></w:lvl>
                  </w:abstractNum>
                  <w:num w:numId="100"><w:abstractNumId w:val="100"/></w:num>
                </w:numbering>
                """;
        NumberingDefinitionsPart part = new NumberingDefinitionsPart();
        part.setJaxbElement((Numbering) XmlUtils.unwrap(XmlUtils.unmarshalString(xml)));
        document.getMainDocumentPart().addTargetPart(part);
    }

    private void fillMetadata(Map<String, SdtElement> controls, ThesisDocument.Metadata metadata) {
        CoverTitle title = splitCoverTitle(metadata.title());
        replaceText(controls, "meta.title", centerCoverTitleLine(title.line1()));
        replaceText(controls, "meta.title.line2", centerCoverTitleLine(title.line2()));
        replaceText(controls, "meta.student1.full_info", studentInfo(metadata.students().getFirst()));
        replaceText(controls, "meta.student2.full_info", metadata.students().size() == 2
                ? studentInfo(metadata.students().get(1)) : NBSP_EMPTY_AUTHOR);
        replaceText(controls, "meta.className", metadata.className());
        replaceText(controls, "meta.major", metadata.major());
        replaceText(controls, "meta.advisor.name", metadata.advisor().name());
        replaceText(controls, "meta.advisor.title", metadata.advisor().title());
        replaceText(controls, "meta.submission.year", Integer.toString(metadata.submission().year()));
        replaceText(controls, "meta.submission.month", Integer.toString(metadata.submission().month()));
    }

    private String studentInfo(ThesisDocument.Student student) {
        return student.name() + "（学号：" + student.studentId() + "）";
    }

    private CoverTitle splitCoverTitle(String value) {
        String title = value.strip().replaceAll("\\s+", " ");
        if (displayWidth(title) <= COVER_TITLE_LINE_WIDTH) {
            return new CoverTitle(title, "");
        }

        int bestOffset = -1;
        int bestScore = Integer.MAX_VALUE;
        for (int offset = title.offsetByCodePoints(0, 1); offset < title.length();
             offset = title.offsetByCodePoints(offset, 1)) {
            String line1 = title.substring(0, offset).stripTrailing();
            String line2 = title.substring(offset).stripLeading();
            int width1 = displayWidth(line1);
            int width2 = displayWidth(line2);
            if (line1.isEmpty() || line2.isEmpty()
                    || width1 > COVER_TITLE_LINE_WIDTH || width2 > COVER_TITLE_LINE_WIDTH) {
                continue;
            }
            boolean wordBoundary = Character.isWhitespace(title.codePointBefore(offset))
                    || Character.isWhitespace(title.codePointAt(offset));
            int score = Math.abs(width1 - width2) * 10 + (wordBoundary ? 0 : 3);
            if (score < bestScore) {
                bestOffset = offset;
                bestScore = score;
            }
        }
        if (bestOffset < 0) {
            throw new IllegalStateException("题目过长，封面最多容纳两行，每行约 17 个汉字");
        }
        return new CoverTitle(
                title.substring(0, bestOffset).stripTrailing(),
                title.substring(bestOffset).stripLeading()
        );
    }

    private String centerCoverTitleLine(String value) {
        int remaining = COVER_TITLE_LINE_WIDTH - displayWidth(value);
        int leftPadding = remaining / 2;
        return COVER_TITLE_PADDING.repeat(leftPadding) + value
                + COVER_TITLE_PADDING.repeat(remaining - leftPadding);
    }

    private Map<String, SdtElement> findControls(WordprocessingMLPackage document) {
        Map<String, SdtElement> controls = new LinkedHashMap<>();
        new TraversalUtil(document.getMainDocumentPart().getContent(), new TraversalUtil.CallbackImpl() {
            @Override
            public List<Object> apply(Object object) {
                Object value = XmlUtils.unwrap(object);
                if (value instanceof SdtElement control && control.getSdtPr() != null
                        && control.getSdtPr().getTag() != null) {
                    String tag = control.getSdtPr().getTag().getVal();
                    if (controls.put(tag, control) != null) {
                        throw new IllegalStateException("模板内容控件 tag 重复：" + tag);
                    }
                }
                return null;
            }
        });
        return controls;
    }

    private void replaceText(Map<String, SdtElement> controls, String tag, String value) {
        List<Text> texts = findText(requiredControl(controls, tag));
        if (texts.isEmpty()) {
            throw new IllegalStateException("内容控件没有文本节点：" + tag);
        }
        texts.getFirst().setValue(value);
        texts.subList(1, texts.size()).forEach(text -> text.setValue(""));
    }

    private void replaceTextBlock(Map<String, SdtElement> controls, String tag, RichTextDocument richText, String style) {
        List<Object> content = blockContent(controls, tag);
        content.clear();
        richText.content().forEach(node -> content.add(paragraph(textOf(node), style)));
    }

    private void replaceBody(Map<String, SdtElement> controls, RichTextDocument body, ExportContext context)
            throws Exception {
        List<Object> content = blockContent(controls, "body.main");
        content.clear();
        for (Node node : body.content()) {
            switch (node.type()) {
                case "heading" -> content.add(heading(node, context));
                case "paragraph" -> content.add(inlineParagraph(node, context.styles().body(), context));
                case "codeBlock" -> addCodeBlock(content, node, context);
                case "formulaBlock" -> addFormulaBlock(content, node, context);
                case "bulletList", "orderedList" -> addList(content, node, context);
                case "figure" -> addFigure(content, node, context);
                case "table" -> addTable(content, node, context);
                default -> throw new IllegalStateException("不支持的正文节点类型：" + node.type());
            }
        }
    }

    private P heading(Node node, ExportContext context) {
        P paragraph = paragraph("", context.styles().headings().get(node.headingLevel()));
        PPrBase.NumPr numbering = factory.createPPrBaseNumPr();
        PPrBase.NumPr.Ilvl level = factory.createPPrBaseNumPrIlvl();
        level.setVal(BigInteger.valueOf(node.headingLevel() - 1L));
        PPrBase.NumPr.NumId numberId = factory.createPPrBaseNumPrNumId();
        numberId.setVal(HEADING_NUM_ID);
        numbering.setIlvl(level);
        numbering.setNumId(numberId);
        paragraph.getPPr().setNumPr(numbering);
        if (node.headingLevel() == 1) {
            paragraph.getPPr().setPageBreakBefore(factory.createBooleanDefaultTrue());
        }
        addBookmark(paragraph, context.target(node.attribute("id")).bookmark(), context.nextBookmarkId(),
                List.of(run(textOf(node))));
        return paragraph;
    }

    private P inlineParagraph(Node node, String style, ExportContext context) throws Exception {
        P paragraph = paragraph("", style);
        for (Node child : node.children()) {
            switch (child.type()) {
                case "text" -> paragraph.getContent().add(child.hasMark("code") ? codeRun(child.text(), true) : run(child.text()));
                case "crossReference" -> {
                    Target target = context.target(child.attribute("targetId"));
                    boolean page = "page".equals(child.attribute("display"));
                    String instruction = page
                            ? " PAGEREF " + target.bookmark() + " \\h "
                            : " REF " + target.bookmark() + (target.heading() ? " \\n \\h " : " \\h ");
                    paragraph.getContent().add(field(instruction, page ? "1" : target.label()));
                }
                case "citation" -> {
                    String referenceId = child.attribute("referenceId");
                    paragraph.getContent().add(field(" REF " + bookmarkName(referenceId) + " \\h \\* MERGEFORMAT ",
                            "[" + context.citationNumber(referenceId) + "]", true));
                }
                case "inlineFormula" -> paragraph.getContent().add(formula(child));
                default -> throw new IllegalStateException("不支持的行内节点类型：" + child.type());
            }
        }
        return paragraph;
    }

    private void addFormulaBlock(List<Object> content, Node node, ExportContext context) throws Exception {
        P paragraph = paragraph("", context.styles().body());
        Jc alignment = factory.createJc();
        alignment.setVal(JcEnumeration.CENTER);
        paragraph.getPPr().setJc(alignment);
        PPrBase.Ind indentation = factory.createPPrBaseInd();
        indentation.setFirstLine(BigInteger.ZERO);
        paragraph.getPPr().setInd(indentation);
        paragraph.getContent().add(formula(node));
        content.add(paragraph);
    }

    private Object formula(Node node) throws Exception {
        String omml = node.attribute("omml");
        String error = ThesisValidator.validateOmmlXml(omml);
        if (error != null) {
            throw new IllegalStateException(error);
        }
        Object value = XmlUtils.unmarshalString(omml);
        if (!(XmlUtils.unwrap(value) instanceof CTOMath)) {
            throw new IllegalStateException("公式不是有效的 Word OMML 数据");
        }
        return value;
    }

    private void addList(List<Object> content, Node list, ExportContext context) throws Exception {
        int number = list.integerAttribute("start", 1);
        for (Node item : list.children()) {
            boolean firstParagraph = true;
            for (Node child : item.children()) {
                if ("paragraph".equals(child.type())) {
                    P paragraph = inlineParagraph(child, context.styles().body(), context);
                    if (firstParagraph) {
                        String marker = "bulletList".equals(list.type()) ? "• " : orderedListMarker(number++, list.attribute("format"));
                        paragraph.getContent().addFirst(run(marker));
                        firstParagraph = false;
                    }
                    content.add(paragraph);
                } else {
                    addList(content, child, context);
                }
            }
        }
    }

    private String orderedListMarker(int number, String format) {
        if (!"circled".equals(format)) return "（" + number + "）";
        if (number <= 20) return new String(Character.toChars(0x2460 + number - 1));
        if (number <= 35) return new String(Character.toChars(0x3251 + number - 21));
        return new String(Character.toChars(0x32B1 + number - 36));
    }

    private void addCodeBlock(List<Object> content, Node node, ExportContext context) {
        for (String line : textOf(node).split("\\n", -1)) {
            P paragraph = paragraph("", context.styles().body());
            PPr properties = paragraph.getPPr();
            PPrBase.Ind indentation = factory.createPPrBaseInd();
            indentation.setFirstLine(BigInteger.ZERO);
            indentation.setFirstLineChars(BigInteger.ZERO);
            properties.setInd(indentation);
            CTShd shading = factory.createCTShd();
            shading.setFill("F3F6F4");
            properties.setShd(shading);
            paragraph.getContent().add(codeRun(line.isEmpty() ? " " : line, false));
            content.add(paragraph);
        }
    }

    private R codeRun(String value, boolean shaded) {
        R result = run(value);
        RPr properties = factory.createRPr();
        RFonts fonts = factory.createRFonts();
        fonts.setAscii("Times New Roman");
        fonts.setHAnsi("Times New Roman");
        fonts.setEastAsia("Times New Roman");
        properties.setRFonts(fonts);
        if (shaded) {
            CTShd shading = factory.createCTShd();
            shading.setFill("E8EEEA");
            properties.setShd(shading);
        }
        result.setRPr(properties);
        return result;
    }

    private void addFigure(List<Object> content, Node node, ExportContext context) throws Exception {
        ThesisDocument.Asset asset = context.asset(node.attribute("assetId"));
        byte[] imageBytes = Base64.getDecoder().decode(asset.dataBase64());
        int[] dimensions = readImageDimensions(imageBytes, asset.mediaType(), asset.id());
        BinaryPartAbstractImage imagePart = BinaryPartAbstractImage.createImagePart(
                context.document(), imageBytes);
        long width = Math.min(MAX_IMAGE_WIDTH_EMU, dimensions[0] * 9_525L);
        long height = width * dimensions[1] / dimensions[0];
        Drawing drawing = factory.createDrawing();
        drawing.getAnchorOrInline().add(imagePart.createImageInline(
                asset.fileName(), node.attribute("caption"), context.nextDrawingId(), 0, width, height, false));
        P image = paragraph("", context.styles().figure());
        R imageRun = factory.createR();
        imageRun.getContent().add(factory.createRDrawing(drawing));
        image.getContent().add(imageRun);
        content.add(image);
        content.add(caption(node, context, true));
    }

    private int[] readImageDimensions(byte[] imageBytes, String mediaType, String assetId) throws Exception {
        try (ImageInputStream input = ImageIO.createImageInputStream(new ByteArrayInputStream(imageBytes))) {
            Iterator<ImageReader> readers = mediaType != null
                    ? ImageIO.getImageReadersByMIMEType(mediaType)
                    : ImageIO.getImageReaders(input);
            if (!readers.hasNext()) {
                throw new IllegalStateException("无法读取图片资源：" + assetId);
            }
            ImageReader reader = readers.next();
            try {
                reader.setInput(input, true, true);
                int width = reader.getWidth(0);
                int height = reader.getHeight(0);
                if (width < 1 || height < 1 || width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION
                        || (long) width * height > MAX_IMAGE_PIXELS) {
                    throw new IllegalStateException("图片分辨率超出允许范围：" + assetId);
                }
                return new int[]{width, height};
            } finally {
                reader.dispose();
            }
        }
    }

    private void addTable(List<Object> content, Node node, ExportContext context) throws Exception {
        content.add(caption(node, context, false));
        int rows = node.children().size();
        List<List<TableCellLayout>> layout = tableLayout(node);
        int columns = layout.stream().flatMap(List::stream)
                .mapToInt(cell -> cell.column() + cell.colspan()).max().orElse(1);
        int[] columnWidths = columnWidths(layout, columns);
        Tbl table = TblFactory.createTable(rows, columns, TABLE_WIDTH_DXA / columns);
        CTTblPrBase.TblStyle tableStyle = factory.createCTTblPrBaseTblStyle();
        tableStyle.setVal(context.styles().table());
        table.getTblPr().setTblStyle(tableStyle);
        TblWidth tableWidth = factory.createTblWidth();
        tableWidth.setType(TblWidth.TYPE_DXA);
        tableWidth.setW(BigInteger.valueOf(TABLE_WIDTH_DXA));
        table.getTblPr().setTblW(tableWidth);
        for (int columnIndex = 0; columnIndex < columns; columnIndex++) {
            table.getTblGrid().getGridCol().get(columnIndex).setW(BigInteger.valueOf(columnWidths[columnIndex]));
        }
        for (int rowIndex = 0; rowIndex < rows; rowIndex++) {
            Tr row = (Tr) XmlUtils.unwrap(table.getContent().get(rowIndex));
            if (rowIndex == 0) {
                TrPr rowProperties = factory.createTrPr();
                rowProperties.getCnfStyleOrDivIdOrGridBefore().add(
                        factory.createCTTrPrBaseTblHeader(factory.createBooleanDefaultTrue()));
                row.setTrPr(rowProperties);
            }
            List<Object> availableCells = new ArrayList<>(row.getContent());
            row.getContent().clear();
            for (int cellIndex = 0; cellIndex < layout.get(rowIndex).size(); cellIndex++) {
                TableCellLayout source = layout.get(rowIndex).get(cellIndex);
                Object cellObject = availableCells.get(cellIndex);
                Tc cell = (Tc) XmlUtils.unwrap(cellObject);
                int width = 0;
                for (int column = source.column(); column < source.column() + source.colspan(); column++) width += columnWidths[column];
                cell.getTcPr().getTcW().setW(BigInteger.valueOf(width));
                if (source.colspan() > 1) {
                    TcPrInner.GridSpan gridSpan = factory.createTcPrInnerGridSpan();
                    gridSpan.setVal(BigInteger.valueOf(source.colspan()));
                    cell.getTcPr().setGridSpan(gridSpan);
                }
                if (source.rowspan() > 1 || source.continuation()) {
                    TcPrInner.VMerge verticalMerge = factory.createTcPrInnerVMerge();
                    verticalMerge.setVal(source.continuation() ? "continue" : "restart");
                    cell.getTcPr().setVMerge(verticalMerge);
                }
                CTVerticalJc verticalAlignment = factory.createCTVerticalJc();
                verticalAlignment.setVal(STVerticalJc.CENTER);
                cell.getTcPr().setVAlign(verticalAlignment);
                cell.getContent().clear();
                if (source.continuation()) {
                    cell.getContent().add(paragraph("", context.styles().tableText()));
                } else {
                    for (Node cellParagraph : source.cell().children()) {
                        P paragraph = inlineParagraph(cellParagraph, context.styles().tableText(), context);
                        if (rowIndex == 0) formatTableHeader(paragraph);
                        formatTableAlignment(paragraph, source.cell().attribute("textAlign"));
                        cell.getContent().add(paragraph);
                    }
                }
                row.getContent().add(cellObject);
            }
        }
        content.add(table);
    }

    private List<List<TableCellLayout>> tableLayout(Node table) {
        List<List<TableCellLayout>> result = new ArrayList<>();
        List<ActiveRowSpan> active = new ArrayList<>();
        for (Node row : table.children()) {
            List<TableCellLayout> cells = new ArrayList<>();
            boolean[] occupied = new boolean[Math.max(1, active.stream().mapToInt(span -> span.column() + span.colspan()).max().orElse(0)
                    + row.children().stream().mapToInt(cell -> cell.integerAttribute("colspan", 1)).sum())];
            List<ActiveRowSpan> nextActive = new ArrayList<>();
            for (ActiveRowSpan span : active) {
                cells.add(new TableCellLayout(null, span.column(), span.colspan(), 1, true));
                for (int column = span.column(); column < span.column() + span.colspan(); column++) occupied[column] = true;
                if (span.remainingRows() > 1) nextActive.add(new ActiveRowSpan(span.column(), span.colspan(), span.remainingRows() - 1));
            }
            int nextColumn = 0;
            for (Node cell : row.children()) {
                int colspan = cell.integerAttribute("colspan", 1);
                int rowspan = cell.integerAttribute("rowspan", 1);
                while (occupied[nextColumn]) nextColumn++;
                cells.add(new TableCellLayout(cell, nextColumn, colspan, rowspan, false));
                for (int column = nextColumn; column < nextColumn + colspan; column++) occupied[column] = true;
                if (rowspan > 1) nextActive.add(new ActiveRowSpan(nextColumn, colspan, rowspan - 1));
                nextColumn += colspan;
            }
            cells.sort((left, right) -> Integer.compare(left.column(), right.column()));
            result.add(cells);
            active = nextActive;
        }
        return result;
    }

    private P caption(Node node, ExportContext context, boolean figure) {
        Target target = context.target(node.attribute("id"));
        P paragraph = paragraph("", figure ? context.styles().figureCaption() : context.styles().tableCaption());
        String sequence = figure ? "Figure" : "Table";
        List<Object> number = List.of(
                run(figure ? "图" : "表"),
                field(" STYLEREF 1 \\s ", Integer.toString(target.chapter())),
                run("."),
                field(" SEQ " + sequence + " \\* ARABIC \\s 1 ", Integer.toString(target.sequence()))
        );
        addBookmark(paragraph, target.bookmark(), context.nextBookmarkId(), number);
        paragraph.getContent().add(run(" " + node.attribute("caption").trim()));
        return paragraph;
    }

    private void replaceReferences(Map<String, SdtElement> controls, List<ThesisDocument.Reference> references,
                                   ExportContext context) {
        List<Object> content = blockContent(controls, "back.references");
        content.clear();
        for (int index = 0; index < references.size(); index++) {
            ThesisDocument.Reference reference = references.get(index);
            P paragraph = paragraph("", context.styles().reference());
            addBookmark(paragraph, bookmarkName(reference.id()), context.nextBookmarkId(),
                    List.of(run("[" + (index + 1) + "]")));
            paragraph.getContent().add(run(formatReference(reference)));
            content.add(paragraph);
        }
        if (references.isEmpty()) {
            content.add(paragraph("", context.styles().reference()));
        }
    }

    private String formatReference(ThesisDocument.Reference reference) {
        StringBuilder value = new StringBuilder(String.join(", ", reference.authors()))
                .append(". ").append(reference.title()).append('[').append(reference.type()).append("]");
        if ("J".equals(reference.type())) {
            append(value, reference.source(), ". ");
            append(value, reference.year(), ", ");
            append(value, reference.volume(), ", ");
            if (hasText(reference.issue())) {
                value.append(" (").append(reference.issue()).append(')');
            }
            append(value, reference.pages(), ": ");
        } else {
            append(value, reference.place(), ". ");
            append(value, reference.publisher(), ": ");
            append(value, reference.year(), ", ");
            append(value, reference.pages(), ": ");
        }
        return value.append('.').toString();
    }

    private void append(StringBuilder value, Object part, String separator) {
        if (part != null && hasText(part.toString())) {
            value.append(separator).append(part);
        }
    }

    private CTSimpleField field(String instruction, String cachedValue) {
        return field(instruction, cachedValue, false);
    }

    private CTSimpleField field(String instruction, String cachedValue, boolean superscript) {
        CTSimpleField field = factory.createCTSimpleField();
        field.setInstr(instruction);
        field.setDirty(true);
        R result = run(cachedValue);
        if (superscript) {
            RPr properties = factory.createRPr();
            CTVerticalAlignRun verticalAlignment = factory.createCTVerticalAlignRun();
            verticalAlignment.setVal(STVerticalAlignRun.SUPERSCRIPT);
            properties.setVertAlign(verticalAlignment);
            result.setRPr(properties);
        }
        field.getContent().add(result);
        return field;
    }

    private int[] columnWidths(List<List<TableCellLayout>> layout, int columns) {
        int[] weights = new int[columns];
        for (List<TableCellLayout> row : layout) {
            for (TableCellLayout cell : row) {
                if (cell.continuation()) continue;
                int weight = Math.max(8, Math.min(40, displayWidth(textOf(cell.cell())) + 4));
                int perColumn = Math.max(1, weight / cell.colspan());
                for (int column = cell.column(); column < cell.column() + cell.colspan(); column++) {
                    weights[column] = Math.max(weights[column], perColumn);
                }
            }
        }
        int totalWeight = 0;
        for (int column = 0; column < columns; column++) totalWeight += weights[column] = Math.max(8, weights[column]);
        int[] widths = new int[columns];
        int assigned = 0;
        for (int columnIndex = 0; columnIndex < columns - 1; columnIndex++) {
            widths[columnIndex] = TABLE_WIDTH_DXA * weights[columnIndex] / totalWeight;
            assigned += widths[columnIndex];
        }
        widths[columns - 1] = TABLE_WIDTH_DXA - assigned;
        return widths;
    }

    private record TableCellLayout(Node cell, int column, int colspan, int rowspan, boolean continuation) {}

    private record ActiveRowSpan(int column, int colspan, int remainingRows) {}

    private record TemplateStyles(String body, String figure, String figureCaption, String tableCaption,
                                  String tableText, String reference, String table, Map<Integer, String> headings) {}

    private int displayWidth(String text) {
        return text.codePoints().map(codePoint -> codePoint <= 0x7f ? 1 : 2).sum();
    }

    private void formatTableHeader(P paragraph) {
        Jc alignment = factory.createJc();
        alignment.setVal(JcEnumeration.CENTER);
        paragraph.getPPr().setJc(alignment);
        new TraversalUtil(paragraph, new TraversalUtil.CallbackImpl() {
            @Override
            public List<Object> apply(Object object) {
                Object value = XmlUtils.unwrap(object);
                if (value instanceof R run) {
                    RPr properties = run.getRPr();
                    if (properties == null) {
                        properties = factory.createRPr();
                        run.setRPr(properties);
                    }
                    properties.setB(factory.createBooleanDefaultTrue());
                    properties.setBCs(factory.createBooleanDefaultTrue());
                }
                return null;
            }
        });
    }

    private void formatTableAlignment(P paragraph, String textAlign) {
        if (textAlign == null) return;
        Jc alignment = factory.createJc();
        alignment.setVal(switch (textAlign) {
            case "center" -> JcEnumeration.CENTER;
            case "right" -> JcEnumeration.RIGHT;
            default -> JcEnumeration.LEFT;
        });
        paragraph.getPPr().setJc(alignment);
    }

    private void addBookmark(P paragraph, String name, long id, List<Object> content) {
        CTBookmark start = factory.createCTBookmark();
        start.setId(BigInteger.valueOf(id));
        start.setName(name);
        CTMarkupRange end = factory.createCTMarkupRange();
        end.setId(BigInteger.valueOf(id));
        paragraph.getContent().add(factory.createPBookmarkStart(start));
        paragraph.getContent().addAll(content);
        paragraph.getContent().add(factory.createPBookmarkEnd(end));
    }

    private P paragraph(String value, String styleId) {
        P paragraph = factory.createP();
        PPr properties = factory.createPPr();
        PPrBase.PStyle style = factory.createPPrBasePStyle();
        style.setVal(styleId);
        properties.setPStyle(style);
        paragraph.setPPr(properties);
        if (!value.isEmpty()) {
            paragraph.getContent().add(run(value));
        }
        return paragraph;
    }

    private R run(String value) {
        R run = factory.createR();
        Text text = factory.createText();
        String textValue = value == null ? "" : value;
        text.setValue(textValue);
        if (!textValue.isEmpty()
                && (Character.isWhitespace(textValue.charAt(0))
                || Character.isWhitespace(textValue.charAt(textValue.length() - 1)))) {
            text.setSpace("preserve");
        }
        run.getContent().add(text);
        return run;
    }

    private List<Object> blockContent(Map<String, SdtElement> controls, String tag) {
        SdtElement control = requiredControl(controls, tag);
        if (!(control instanceof SdtBlock block)) {
            throw new IllegalStateException("内容控件不是块级控件：" + tag);
        }
        return block.getSdtContent().getContent();
    }

    private String textOf(Node node) {
        StringBuilder text = new StringBuilder(node.text() == null ? "" : node.text());
        node.children().forEach(child -> text.append(textOf(child)));
        return text.toString();
    }

    private SdtElement requiredControl(Map<String, SdtElement> controls, String tag) {
        SdtElement control = controls.get(tag);
        if (control == null) {
            throw new IllegalStateException("模板缺少内容控件：" + tag);
        }
        return control;
    }

    private List<Text> findText(Object root) {
        List<Text> texts = new ArrayList<>();
        new TraversalUtil(root, new TraversalUtil.CallbackImpl() {
            @Override
            public List<Object> apply(Object object) {
                Object value = XmlUtils.unwrap(object);
                if (value instanceof Text text) {
                    texts.add(text);
                }
                return null;
            }
        });
        return texts;
    }

    private void setRunFonts(SdtElement control, String latinFont, String eastAsiaFont) {
        for (Text text : findText(control)) {
            Object parent = XmlUtils.unwrap(text.getParent());
            if (!(parent instanceof R run)) {
                continue;
            }
            RPr properties = run.getRPr();
            if (properties == null) {
                properties = factory.createRPr();
                run.setRPr(properties);
            }
            RFonts fonts = properties.getRFonts();
            if (fonts == null) {
                fonts = factory.createRFonts();
                properties.setRFonts(fonts);
            }
            fonts.setAscii(latinFont);
            fonts.setHAnsi(latinFont);
            fonts.setCs(latinFont);
            fonts.setEastAsia(eastAsiaFont);
        }
    }

    private void removeContentControls(WordprocessingMLPackage document) {
        unwrapContentControls(document.getMainDocumentPart().getContent());
        for (Part part : document.getParts().getParts().values()) {
            if (part instanceof HeaderPart header) {
                unwrapContentControls(header.getContent());
            } else if (part instanceof FooterPart footer) {
                unwrapContentControls(footer.getContent());
            }
        }
    }

    private void unwrapContentControls(List<Object> content) {
        for (int index = 0; index < content.size();) {
            Object value = XmlUtils.unwrap(content.get(index));
            if (value instanceof SdtElement control) {
                List<Object> replacement = new ArrayList<>(control.getSdtContent().getContent());
                unwrapContentControls(replacement);
                content.remove(index);
                content.addAll(index, replacement);
                index += replacement.size();
            } else {
                if (value instanceof ContentAccessor accessor) {
                    unwrapContentControls(accessor.getContent());
                }
                index++;
            }
        }
    }

    private boolean hasText(String value) {
        return value != null && !value.isBlank();
    }

    private static String bookmarkName(String id) {
        return id;
    }

    private record Target(String bookmark, String label, boolean heading, int chapter, int sequence) {}

    private record CoverTitle(String line1, String line2) {}

    private static final class ExportContext {
        private final WordprocessingMLPackage document;
        private final TemplateStyles styles;
        private final Map<String, Target> targets = new LinkedHashMap<>();
        private final Map<String, ThesisDocument.Asset> assets = new LinkedHashMap<>();
        private final Map<String, Integer> citations = new LinkedHashMap<>();
        private long bookmarkId = 1000;
        private int drawingId = 1000;

        private ExportContext(WordprocessingMLPackage document, ThesisDocument thesis, TemplateStyles styles) {
            this.document = document;
            this.styles = styles;
            thesis.assets().forEach(asset -> assets.put(asset.id(), asset));
            for (int index = 0; index < thesis.backMatter().references().size(); index++) {
                citations.put(thesis.backMatter().references().get(index).id(), index + 1);
            }
            int[] sections = new int[4];
            int chapter = 0;
            int figures = 0;
            int tables = 0;
            for (Node node : thesis.body().content()) {
                if ("heading".equals(node.type())) {
                    int level = node.headingLevel();
                    sections[level - 1]++;
                    for (int index = level; index < sections.length; index++) {
                        sections[index] = 0;
                    }
                    if (level == 1) {
                        chapter = sections[0];
                        figures = 0;
                        tables = 0;
                    }
                    String label = level == 1 ? "第" + chapter + "章" : sectionLabel(sections, level);
                    targets.put(node.attribute("id"), new Target(bookmarkName(node.attribute("id")), label, true, chapter, 0));
                } else if ("figure".equals(node.type())) {
                    figures++;
                    targets.put(node.attribute("id"), new Target(bookmarkName(node.attribute("id")),
                            "图" + chapter + "." + figures, false, chapter, figures));
                } else if ("table".equals(node.type())) {
                    tables++;
                    targets.put(node.attribute("id"), new Target(bookmarkName(node.attribute("id")),
                            "表" + chapter + "." + tables, false, chapter, tables));
                }
            }
        }

        private static String sectionLabel(int[] sections, int level) {
            StringBuilder label = new StringBuilder();
            for (int index = 0; index < level; index++) {
                if (index > 0) {
                    label.append('.');
                }
                label.append(sections[index]);
            }
            return label.toString();
        }

        private WordprocessingMLPackage document() { return document; }
        private TemplateStyles styles() { return styles; }
        private Target target(String id) { return targets.get(id); }
        private ThesisDocument.Asset asset(String id) { return assets.get(id); }
        private int citationNumber(String id) { return citations.get(id); }
        private long nextBookmarkId() { return bookmarkId++; }
        private int nextDrawingId() { return drawingId++; }
    }
}
