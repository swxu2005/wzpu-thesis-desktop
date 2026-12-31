import test from "node:test";
import assert from "node:assert/strict";
import { formatReference, parseReference } from "../src/reference-parser.mjs";

test("parses a CNKI journal reference and removes DOI", () => {
  const reference = parseReference(
    "[1]钱龙伟,王子祥,涂凌.双图谱驱动的面向对象程序设计Java课程改革[J].计算机教育,2026,(8):210-215.DOI:10.16512/j.cnki.jsjjy.2026.08.036.",
    () => "ref_test"
  );

  assert.deepEqual(reference, {
    id: "ref_test", type: "J", authors: ["钱龙伟", "王子祥", "涂凌"],
    title: "双图谱驱动的面向对象程序设计Java课程改革", source: "计算机教育",
    place: null, publisher: null, year: 2026, volume: null, issue: "8", pages: "210-215"
  });
  assert.equal(formatReference(reference), "钱龙伟, 王子祥, 涂凌. 双图谱驱动的面向对象程序设计Java课程改革[J]. 计算机教育, 2026 (8): 210-215.");
  assert.doesNotMatch(formatReference(reference), /DOI/i);
});

test("parses CNKI online-first [J/OL] reference with access date and https DOI URL", () => {
  const reference = parseReference(
    "[1]陈春良,钱天文,王新宇,等.连接视觉感知与推理:基于图约束的多模态舌象分析指令数据生成[J/OL].软件学报,1-19[2026-12-31].https://doi.org/10.13328/j.cnki.jos.007804.",
    () => "ref_ol"
  );

  assert.deepEqual(reference, {
    id: "ref_ol", type: "J", authors: ["陈春良", "钱天文", "王新宇", "等"],
    title: "连接视觉感知与推理:基于图约束的多模态舌象分析指令数据生成",
    source: "软件学报", place: null, publisher: null, year: 2026,
    volume: null, issue: null, pages: "1-19"
  });
  assert.equal(
    formatReference(reference),
    "陈春良, 钱天文, 王新宇, 等. 连接视觉感知与推理:基于图约束的多模态舌象分析指令数据生成[J]. 软件学报, 2026: 1-19."
  );
});

test("preserves publication year on [J/OL] reference when both publication year and access date exist", () => {
  const reference = parseReference(
    "[2]张三.某方法研究[J/OL].软件学报,2025,36(4):120-135[2026-01-10].https://doi.org/10.13328/j.cnki.jos.007999.",
    () => "ref_ol2"
  );

  assert.deepEqual(reference, {
    id: "ref_ol2", type: "J", authors: ["张三"], title: "某方法研究",
    source: "软件学报", place: null, publisher: null, year: 2025,
    volume: "36", issue: "4", pages: "120-135"
  });
});
