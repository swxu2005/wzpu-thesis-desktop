const HAN = "\\p{Script=Han}";
const CHINESE_TO_CHINESE_SPACE = new RegExp(`${HAN}\\s+(?=${HAN})`, "u");
const CHINESE_TO_ENGLISH_SPACE = new RegExp(`(?:${HAN}\\s+(?=[A-Za-z])|[A-Za-z]\\s+(?=${HAN}))`, "u");
const HALF_WIDTH_PUNCTUATION = new RegExp(`${HAN}[,.!?;:](?=${HAN})`, "u");
const TRAILING_CLOSING_MARKS = /[”’」』》）】)\]]+$/u;

export function paragraphTextIssues(text = "", options = {}) {
  const enabled = {
    chineseSpacing: true,
    chineseEnglishSpacing: true,
    halfWidthPunctuation: true,
    ...options
  };
  const issues = [];
  if (enabled.chineseSpacing && CHINESE_TO_CHINESE_SPACE.test(text)) issues.push("中文文字之间存在多余空格");
  if (enabled.chineseEnglishSpacing && CHINESE_TO_ENGLISH_SPACE.test(text)) issues.push("中英文单词之间存在多余空格");
  if (enabled.halfWidthPunctuation && HALF_WIDTH_PUNCTUATION.test(text)) issues.push("中文之间使用了英文半角标点");
  return issues;
}

export function leadingSpaceParagraphIndexes(nodes = []) {
  const indexes = [];
  nodes.forEach((node, index) => {
    if (node.type === "paragraph" && /^[\t \u00a0\u3000]/u.test(nodeText(node))) indexes.push(index);
  });
  return indexes;
}

export function consecutiveBlankParagraphIndexes(nodes = []) {
  const indexes = [];
  let previousBlank = false;
  nodes.forEach((node, index) => {
    const blank = node.type === "paragraph" && !nodeText(node).trim();
    if (blank && previousBlank) indexes.push(index);
    previousBlank = blank;
  });
  return indexes;
}

// 段尾须为句号、问号、叹号或省略号；冒号仅在其后还有图表、列表、代码等下文内容时允许。
export function missingEndPunctuationIndexes(nodes = []) {
  const indexes = [];
  nodes.forEach((node, index) => {
    if (node.type !== "paragraph") return;
    const text = nodeText(node).trimEnd().replace(TRAILING_CLOSING_MARKS, "");
    if (!text || /[。？！…]$/u.test(text)) return;
    const next = nodes[index + 1];
    if (text.endsWith("：") && next && next.type !== "heading") return;
    indexes.push(index);
  });
  return indexes;
}

function nodeText(node) {
  return (node?.text || "") + (node?.content || []).map(nodeText).join("");
}
