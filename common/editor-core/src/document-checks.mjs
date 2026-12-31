import { chapterList, documentNumbering, plainText } from "./document-model.mjs";
import { consecutiveBlankParagraphIndexes, leadingSpaceParagraphIndexes, missingEndPunctuationIndexes, paragraphTextIssues } from "./text-checks.mjs";

export const DEFAULT_CHECK_OPTIONS = Object.freeze({
  consecutiveBlankLines: true,
  leadingParagraphSpace: true,
  chineseSpacing: true,
  chineseEnglishSpacing: true,
  halfWidthPunctuation: true,
  paragraphEndPunctuation: true,
  unreferencedFiguresAndTables: true
});

export function collectDocumentIssues(document, options = DEFAULT_CHECK_OPTIONS) {
  const issues = [];
  const add = (message, target, category = "required") => issues.push({ message, target, category });
  const metadata = document?.metadata || {};
  const frontMatter = document?.frontMatter || {};
  const backMatter = document?.backMatter || {};
  const body = document?.body?.content || [];
  const enabled = { ...DEFAULT_CHECK_OPTIONS, ...options };
  const required = [
    [metadata.title, "填写论文题目", { sectionKey: "metadata", selector: '[data-check-target="metadata.title"]' }],
    [metadata.students?.[0]?.name, "填写学生姓名", { sectionKey: "metadata", selector: '[data-check-target="metadata.students.0.name"]' }],
    [metadata.students?.[0]?.studentId, "填写学号", { sectionKey: "metadata", selector: '[data-check-target="metadata.students.0.studentId"]' }],
    [metadata.className, "填写班级", { sectionKey: "metadata", selector: '[data-check-target="metadata.className"]' }],
    [metadata.major, "填写专业", { sectionKey: "metadata", selector: '[data-check-target="metadata.major"]' }],
    [metadata.advisor?.name, "填写指导教师", { sectionKey: "metadata", selector: '[data-check-target="metadata.advisor.name"]' }],
    [metadata.advisor?.title, "填写教师职称", { sectionKey: "metadata", selector: '[data-check-target="metadata.advisor.title"]' }],
    [documentText(frontMatter.foreword), "填写前言", { sectionKey: "front", selector: '[data-check-target="front.foreword"]' }],
    [documentText(frontMatter.abstractText), "填写摘要", { sectionKey: "front", selector: '[data-check-target="front.abstract"]' }],
    [frontMatter.keywords?.some(keyword => keyword?.trim()), "填写关键词", { sectionKey: "front", selector: '[data-check-target="front.keywords"]' }],
    [documentText(backMatter.acknowledgements), "填写致谢", { sectionKey: "thanks", selector: '[data-check-target="thanks"]' }]
  ];
  required.forEach(([value, message, target]) => { if (!String(value ?? "").trim()) add(message, target); });

  [
    [frontMatter.foreword, "前言", "front", "front.foreword"],
    [frontMatter.abstractText, "摘要", "front", "front.abstract"],
    [backMatter.acknowledgements, "致谢", "thanks", "thanks"]
  ].forEach(([textDocument, label, sectionKey, check]) => {
    const nodes = textDocument?.content || [];
    const target = { sectionKey, selector: `[data-check-target="${check}"]` };
    nodes.forEach(node => paragraphTextIssues(plainText(node), enabled).forEach(message => add(`${label}：${message}`, target, "writing")));
    if (enabled.consecutiveBlankLines && consecutiveBlankParagraphIndexes(nodes).length) add(`${label}：存在连续多个空行`, target, "writing");
    if (enabled.leadingParagraphSpace && leadingSpaceParagraphIndexes(nodes).length) add(`${label}：段首不能有空格`, target, "writing");
    if (enabled.paragraphEndPunctuation && missingEndPunctuationIndexes(nodes).length) add(`${label}：段尾缺少句号`, target, "writing");
  });

  if (metadata.students?.length > 1) {
    if (!metadata.students[1]?.name?.trim()) add("填写第二作者姓名", { sectionKey: "metadata", selector: '[data-check-target="metadata.students.1.name"]' });
    if (!metadata.students[1]?.studentId?.trim()) add("填写第二作者学号", { sectionKey: "metadata", selector: '[data-check-target="metadata.students.1.studentId"]' });
  }

  const chapters = chapterList(document);
  const headings = body.filter(node => node.type === "heading");
  if (!chapters.length) add("正文至少需要一个一级标题", { sectionKey: "metadata" });
  if (!chapters.length || chapters.at(-1).title.trim() !== "毕业设计小结") {
    add("最后一章须为“毕业设计小结”", { sectionKey: chapters.at(-1) ? `body:${chapters.at(-1).id}` : "metadata", selector: '[data-check-target="chapter-title"]' });
  }

  const targetIds = new Set(body.filter(node => node.attrs?.id).map(node => node.attrs.id));
  const referenceIds = new Set((backMatter.references || []).map(reference => reference.id));
  const referencedTargets = new Set();
  const labels = documentNumbering(document);
  let previousLevel = 0;

  body.forEach((node, index) => {
    const target = bodyTarget(chapters, index, node.attrs?.id);
    walkNodes([node], child => {
      if (child.type === "crossReference") referencedTargets.add(child.attrs?.targetId);
      if (child.type === "crossReference" && !targetIds.has(child.attrs?.targetId)) add("存在已失效的交叉引用", { ...target, inlineType: "crossReference", inlineId: child.attrs?.targetId });
      if (child.type === "citation" && !referenceIds.has(child.attrs?.referenceId)) add("存在已失效的文献引用", { ...target, inlineType: "citation", inlineId: child.attrs?.referenceId });
    });

    if (node.type === "heading") {
      const level = Number(node.attrs?.level || 1);
      if (previousLevel && level > previousLevel + 1) add("标题层级不能跳级", target);
      previousLevel = level;
      if (!plainText(node).trim()) add("有一个章节标题尚未填写", { ...target, selector: level === 1 ? '[data-check-target="chapter-title"]' : undefined });
    }
    if (node.type === "figure" && (!node.attrs?.assetId || !node.attrs?.caption?.trim())) add("有一张图片缺少文件或题名", target);
    if (node.type === "table" && !node.attrs?.caption?.trim()) add("有一个表格缺少题名", target);
    walkNodes([node], child => {
      if (child.type === "paragraph") {
        paragraphTextIssues(plainText(child), enabled).forEach(message => add(message, target, "writing"));
      }
    });
  });

  if (enabled.consecutiveBlankLines) {
    consecutiveBlankParagraphIndexes(body).forEach(index => add("正文中存在连续多个空行", bodyTarget(chapters, index), "writing"));
  }
  if (enabled.leadingParagraphSpace) {
    leadingSpaceParagraphIndexes(body).forEach(index => add("段首不能有空格", bodyTarget(chapters, index), "writing"));
  }
  if (enabled.paragraphEndPunctuation) {
    missingEndPunctuationIndexes(body).forEach(index => add("段尾缺少句号", bodyTarget(chapters, index), "writing"));
  }
  if (enabled.unreferencedFiguresAndTables) {
    body.forEach((node, index) => {
      if (["figure", "table"].includes(node.type) && node.attrs?.id && !referencedTargets.has(node.attrs.id)) {
        add(`${labels[node.attrs.id] || "图表"}“${node.attrs.caption || "未命名"}”尚未在正文中引用`, bodyTarget(chapters, index, node.attrs.id), "writing");
      }
    });
  }
  (backMatter.references || []).forEach((reference, index) => {
    if (!reference.authors?.some(Boolean) || !reference.title?.trim()) {
      add(`第 ${index + 1} 条参考文献信息不完整`, { sectionKey: "references", referenceId: reference.id });
    }
  });

  return [...new Map(issues.map(issue => [`${issue.message}:${JSON.stringify(issue.target)}`, issue])).values()];
}

export function documentCompletion(document, issues) {
  const total = 11 + (document?.body?.content || []).filter(node => node.type !== "paragraph").length
    + (document?.backMatter?.references || []).length;
  return Math.round(Math.max(0, total - issues.length) / Math.max(total, 1) * 100);
}

function bodyTarget(chapters, index, nodeId) {
  const chapter = chapters.find(item => index >= item.start && index < item.end);
  return {
    sectionKey: chapter ? `body:${chapter.id}` : "metadata",
    chapterId: chapter?.id,
    nodeId,
    bodyNodeIndex: chapter ? index - chapter.start - 1 : undefined
  };
}

function documentText(document) {
  return (document?.content || []).map(plainText).join("\n").trim();
}

function walkNodes(nodes, visit) {
  (nodes || []).forEach(node => {
    visit(node);
    walkNodes(node.content, visit);
  });
}
