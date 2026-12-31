import test from "node:test";
import assert from "node:assert/strict";
import { consecutiveBlankParagraphIndexes, leadingSpaceParagraphIndexes, missingEndPunctuationIndexes, paragraphTextIssues } from "../src/text-checks.mjs";

const paragraph = text => ({ type: "paragraph", content: text ? [{ type: "text", text }] : [] });

test("正文文字检查只提示约定的手误", () => {
  assert.deepEqual(paragraphTextIssues("中文 文本"), ["中文文字之间存在多余空格"]);
  assert.deepEqual(paragraphTextIssues("中文 English"), ["中英文单词之间存在多余空格"]);
  assert.deepEqual(paragraphTextIssues("English 中文"), ["中英文单词之间存在多余空格"]);
  assert.deepEqual(paragraphTextIssues("中文,文本"), ["中文之间使用了英文半角标点"]);
  assert.deepEqual(paragraphTextIssues("中文，English word 2.0"), []);
});

test("正文文字检查可按规则独立关闭", () => {
  assert.deepEqual(paragraphTextIssues("中文 文本", { chineseSpacing: false }), []);
  assert.deepEqual(paragraphTextIssues("中文 English", { chineseEnglishSpacing: false }), []);
  assert.deepEqual(paragraphTextIssues("中文,文本", { halfWidthPunctuation: false }), []);
});

test("段首空格只检查章节中的普通正文段落", () => {
  assert.deepEqual(leadingSpaceParagraphIndexes([
    paragraph(" 正文段落"),
    { type: "table", content: [{ type: "tableRow", content: [{ type: "tableCell", content: [paragraph(" 表格文字")] }] }] },
    { type: "bulletList", content: [{ type: "listItem", content: [paragraph(" 列表文字")] }] },
    paragraph("　另一正文段落")
  ]), [0, 3]);
});

test("仅连续的第二个及后续空段落被标记", () => {
  assert.deepEqual(consecutiveBlankParagraphIndexes([
    paragraph("正文"), paragraph(), paragraph(), paragraph(), paragraph("下一段"), paragraph()
  ]), [2, 3]);
});

test("段尾须为句末标点，冒号仅在引出下文时允许", () => {
  const heading = { type: "heading", attrs: { level: 2 }, content: [{ type: "text", text: "小节" }] };
  assert.deepEqual(missingEndPunctuationIndexes([
    paragraph("完整的句子。"), paragraph("他说：“开始吧。” "), paragraph("真的吗？"), paragraph(),
    paragraph("主要步骤如下："), { type: "orderedList", content: [] },
    paragraph("缺少句号"), paragraph("分号结尾；"), paragraph("下文是标题："), heading, paragraph("半角句点."), paragraph("末尾冒号：")
  ]), [6, 7, 8, 10, 11]);
});
