import test from "node:test";
import assert from "node:assert/strict";
import { chapterList, emptyDocument, replaceSection, restorableDraft, sectionFromDocument } from "../src/document-model.mjs";

test("extracts and replaces one body chapter without changing its neighbors", () => {
  const document = emptyDocument();
  const chapters = chapterList(document);
  const first = sectionFromDocument(document, `body:${chapters[0].id}`);
  first.push({ type: "paragraph", content: [{ type: "text", text: "新增内容" }] });
  replaceSection(document, `body:${chapters[0].id}`, first);
  assert.equal(chapterList(document).length, 2);
  assert.equal(sectionFromDocument(document, `body:${chapters[0].id}`).at(-1).content[0].text, "新增内容");
  assert.equal(chapterList(document)[1].title, "毕业设计小结");
});

test("only restores a changed local draft based on the current server section", () => {
  const server = { title: "已保存题目" };
  assert.deepEqual(restorableDraft(JSON.stringify({ baseHash: "v1", section: { title: "未保存题目" } }), "v1", server),
    { title: "未保存题目" });
  assert.equal(restorableDraft(JSON.stringify({ baseHash: "v1", section: server }), "v1", server), null);
  assert.equal(restorableDraft(JSON.stringify({ baseHash: "old", section: { title: "旧缓存" } }), "v1", server), null);
  assert.equal(restorableDraft("{broken", "v1", server), null);
});
