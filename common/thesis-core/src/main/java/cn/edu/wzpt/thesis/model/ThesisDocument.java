package cn.edu.wzpt.thesis.model;

import java.util.List;
import java.util.Map;

public record ThesisDocument(
        int schemaVersion,
        Metadata metadata,
        FrontMatter frontMatter,
        RichTextDocument body,
        BackMatter backMatter,
        List<Asset> assets
) {
    public record Metadata(
            String title,
            List<Student> students,
            String className,
            String major,
            Advisor advisor,
            Submission submission
    ) {}

    public record Student(String name, String studentId) {}

    public record Advisor(String name, String title) {}

    public record Submission(int year, int month) {}

    public record FrontMatter(
            RichTextDocument foreword,
            RichTextDocument abstractText,
            List<String> keywords
    ) {}

    public record BackMatter(
            RichTextDocument acknowledgements,
            List<Reference> references
    ) {}

    public record Asset(String id, String fileName, String mediaType, String dataBase64) {}

    public record Reference(
            String id,
            String type,
            List<String> authors,
            String title,
            String source,
            String place,
            String publisher,
            Integer year,
            String volume,
            String issue,
            String pages
    ) {}

    public record RichTextDocument(String type, List<Node> content) {}

    public record Node(
            String type,
            String text,
            Map<String, Object> attrs,
            List<Mark> marks,
            List<Node> content
    ) {
        public Node(String type, String text, Map<String, Object> attrs, List<Node> content) {
            this(type, text, attrs, null, content);
        }

        public List<Node> children() {
            return content == null ? List.of() : content;
        }

        public int headingLevel() {
            Object level = attrs == null ? null : attrs.get("level");
            return level instanceof Number number ? number.intValue() : 0;
        }

        public String attribute(String name) {
            Object value = attrs == null ? null : attrs.get(name);
            return value instanceof String text ? text : null;
        }

        public int integerAttribute(String name, int defaultValue) {
            Object value = attrs == null ? null : attrs.get(name);
            return value instanceof Number number ? number.intValue() : defaultValue;
        }

        public boolean hasMark(String type) {
            return marks != null && marks.stream().anyMatch(mark -> type.equals(mark.type()));
        }
    }

    public record Mark(String type, Map<String, Object> attrs) {}
}
