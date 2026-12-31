import test from "node:test";
import assert from "node:assert/strict";
import { latexToOmml } from "../src/formula-converter.mjs";

test("常用 LaTeX 结构转换为可编辑的 Word OMML", () => {
  const fraction = latexToOmml(String.raw`\frac{x^2}{\sqrt{a+b}}`);
  assert.match(fraction, /<m:oMath\b/);
  assert.match(fraction, /<m:f>/);
  assert.match(fraction, /<m:sSup>/);
  assert.match(fraction, /<m:rad>/);

  const advanced = latexToOmml(String.raw`\sum_{i=1}^{n} x_i + \begin{bmatrix}a&b\\c&d\end{bmatrix}`);
  assert.match(advanced, /<m:nary>/);
  assert.match(advanced, /<m:m>/);
});
