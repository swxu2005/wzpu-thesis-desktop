import test from "node:test";
import assert from "node:assert/strict";
import { collectDocumentIssues, documentCompletion } from "../src/document-checks.mjs";
import { emptyDocument, paragraph } from "../src/document-model.mjs";

test("returns navigable issues for required fields and body writing rules", () => {
  const document = emptyDocument();
  document.body.content.splice(1, 0, paragraph(" 中文,文本"), paragraph(), paragraph());
  const issues = collectDocumentIssues(document);
  assert.equal(issues.find(issue => issue.message === "填写论文题目").target.sectionKey, "metadata");
  assert.ok(issues.some(issue => issue.message === "段首不能有空格" && issue.target.sectionKey.startsWith("body:")));
  assert.ok(issues.some(issue => issue.message === "中文之间使用了英文半角标点"));
  assert.ok(issues.some(issue => issue.message === "正文中存在连续多个空行"));
  assert.ok(documentCompletion(document, issues) >= 0);
});

test("detects invalid citations, cross references and unreferenced figures", () => {
  const document = emptyDocument({
    title: "论文", students: [{ name: "张三", studentId: "S001" }], className: "软件2401", major: "软件技术",
    advisor: { name: "李老师", title: "讲师" }
  });
  document.frontMatter.foreword = { type: "doc", content: [paragraph("前言")] };
  document.frontMatter.abstractText = { type: "doc", content: [paragraph("摘要")] };
  document.frontMatter.keywords = ["系统"];
  document.backMatter.acknowledgements = { type: "doc", content: [paragraph("致谢")] };
  document.body.content.splice(1, 0,
    { type: "paragraph", content: [
      { type: "crossReference", attrs: { targetId: "missing" } },
      { type: "citation", attrs: { referenceId: "missing" } }
    ] },
    { type: "figure", attrs: { id: "fig_1", assetId: "asset_1", caption: "结构图" } }
  );
  const messages = collectDocumentIssues(document).map(issue => issue.message);
  assert.ok(messages.includes("存在已失效的交叉引用"));
  assert.ok(messages.includes("存在已失效的文献引用"));
  assert.ok(messages.some(message => message.includes("尚未在正文中引用")));
});

test("checks writing rules in foreword and abstract", () => {
  const document = emptyDocument();
  document.frontMatter.foreword = { type: "doc", content: [paragraph(" 前言 文字"), paragraph(), paragraph()] };
  document.frontMatter.abstractText = { type: "doc", content: [paragraph("摘要没有句号")] };
  document.backMatter.acknowledgements = { type: "doc", content: [paragraph("感谢老师。"), paragraph(), paragraph()] };
  const issues = collectDocumentIssues(document);
  const messages = issues.map(issue => issue.message);
  assert.ok(messages.includes("前言：段首不能有空格"));
  assert.ok(messages.includes("前言：存在连续多个空行"));
  assert.ok(messages.includes("前言：中文文字之间存在多余空格"));
  assert.equal(issues.find(issue => issue.message === "摘要：段尾缺少句号").target.selector, '[data-check-target="front.abstract"]');
  assert.equal(issues.find(issue => issue.message === "致谢：存在连续多个空行").target.sectionKey, "thanks");
  assert.ok(!collectDocumentIssues(document, { paragraphEndPunctuation: false }).some(issue => issue.message.includes("段尾")));
});
