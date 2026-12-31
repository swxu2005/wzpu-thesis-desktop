export const textNode = (text = "") => ({ type: "text", text });
export const paragraph = (text = "") => ({ type: "paragraph", content: text ? [textNode(text)] : [] });
export const textDocument = (text = "") => ({ type: "doc", content: [paragraph(text)] });
export const newId = prefix => `${prefix}${Date.now().toString(36)}${Math.random().toString(36).slice(2, 7)}`;
const clone = value => JSON.parse(JSON.stringify(value));

export function emptyDocument(seed = {}) {
  const now = new Date();
  return {
    schemaVersion: 2,
    metadata: {
      title: seed.title || "", students: seed.students || [{ name: "", studentId: "" }],
      className: seed.className || "", major: seed.major || "",
      advisor: seed.advisor || { name: "", title: "" },
      submission: seed.submission || { year: now.getFullYear(), month: now.getMonth() + 1 }
    },
    frontMatter: { foreword: textDocument(), abstractText: textDocument(), keywords: [] },
    body: { type: "doc", content: [
      { type: "heading", attrs: { id: newId("sec_"), level: 1 }, content: [textNode("绪论")] }, paragraph(),
      { type: "heading", attrs: { id: newId("sec_"), level: 1 }, content: [textNode("毕业设计小结")] }, paragraph()
    ] },
    backMatter: { acknowledgements: textDocument(), references: [] }, assets: []
  };
}

export function plainText(node) {
  if (!node) return "";
  if (node.text) return node.text;
  return (node.content || []).map(plainText).join("");
}

export function chapterList(document) {
  const result = [], content = document?.body?.content || [];
  content.forEach((node, index) => {
    if (node.type !== "heading" || node.attrs?.level !== 1) return;
    if (result.length) result.at(-1).end = index;
    result.push({ id: node.attrs.id, title: plainText(node), heading: node, start: index, end: content.length });
  });
  return result;
}

export function documentOutline(document) {
  const items = [];
  let chapterId = null;
  (document?.body?.content || []).forEach((node, index) => {
    if (node.type !== "heading") return;
    if (node.attrs?.level === 1) chapterId = node.attrs.id;
    items.push({
      id: node.attrs?.id,
      chapterId,
      sectionKey: chapterId ? `body:${chapterId}` : null,
      level: node.attrs?.level || 1,
      title: plainText(node),
      index
    });
  });
  return items;
}

export function documentNumbering(document) {
  const labels = {};
  const headingCounters = [0, 0, 0, 0];
  let chapter = 0;
  let figures = 0;
  let tables = 0;
  (document?.body?.content || []).forEach(node => {
    if (node.type === "heading") {
      const level = Number(node.attrs?.level || 1);
      headingCounters[level - 1]++;
      headingCounters.fill(0, level);
      if (level === 1) {
        chapter = headingCounters[0];
        figures = 0;
        tables = 0;
      }
      const number = headingCounters.slice(0, level).filter(Boolean).join(".");
      if (node.attrs?.id) labels[node.attrs.id] = level === 1 ? `第${number}章` : number;
    } else if (node.type === "figure" && node.attrs?.id) {
      labels[node.attrs.id] = `图${chapter}.${++figures}`;
    } else if (node.type === "table" && node.attrs?.id) {
      labels[node.attrs.id] = `表${chapter}.${++tables}`;
    }
  });
  return labels;
}

export function referenceTargets(document) {
  const labels = documentNumbering(document);
  const outline = new Map(documentOutline(document).map(item => [item.id, item]));
  const targets = [];
  (document?.body?.content || []).forEach(node => {
    const id = node.attrs?.id;
    if (!id || !["heading", "figure", "table"].includes(node.type)) return;
    const heading = outline.get(id);
    targets.push({
      id,
      type: node.type,
      chapterId: heading?.chapterId || null,
      sectionKey: heading?.sectionKey || null,
      label: labels[id] || plainText(node) || id,
      title: node.type === "heading" ? plainText(node) : node.attrs?.caption || "未命名"
    });
  });
  return targets;
}

export function projectSection(document, key, section) {
  return replaceSection(clone(document), key, section);
}

export function sectionFromDocument(document, key) {
  if (key === "metadata") return clone(document.metadata);
  if (key === "front") return clone(document.frontMatter);
  if (key === "thanks") return clone(document.backMatter.acknowledgements);
  if (key === "references") return clone(document.backMatter.references);
  if (key.startsWith("body:")) {
    const chapter = chapterList(document).find(item => item.id === key.slice(5));
    return chapter ? clone(document.body.content.slice(chapter.start, chapter.end)) : null;
  }
  return null;
}

export function replaceSection(document, key, section) {
  if (key === "metadata") document.metadata = clone(section);
  else if (key === "front") document.frontMatter = clone(section);
  else if (key === "thanks") document.backMatter.acknowledgements = clone(section);
  else if (key === "references") document.backMatter.references = clone(section);
  else if (key.startsWith("body:")) {
    const chapter = chapterList(document).find(item => item.id === key.slice(5));
    if (chapter) document.body.content.splice(chapter.start, chapter.end - chapter.start, ...clone(section));
  }
  return document;
}

export function basicIssues(document) {
  const issues = [];
  const incompleteText = value => !value || ["待完善", "未命名毕业设计"].includes(value.trim());
  if (incompleteText(document.metadata?.title)) issues.push("填写论文题目");
  if (!document.metadata?.major?.trim()) issues.push("填写专业");
  if (incompleteText(plainText(document.frontMatter?.foreword))) issues.push("填写前言");
  if (incompleteText(plainText(document.frontMatter?.abstractText))) issues.push("填写摘要");
  if (!document.frontMatter?.keywords?.some(item => !incompleteText(item))) issues.push("填写关键词");
  if (!chapterList(document).length) issues.push("正文至少需要一个一级标题");
  if (incompleteText(plainText(document.backMatter?.acknowledgements))) issues.push("填写致谢");
  return issues;
}

export function restorableDraft(raw, baseHash, serverSection) {
  if (!raw) return null;
  try {
    const local = JSON.parse(raw);
    return local?.baseHash === baseHash && local.section
      && JSON.stringify(local.section) !== JSON.stringify(serverSection) ? local.section : null;
  } catch (_) {
    return null;
  }
}
