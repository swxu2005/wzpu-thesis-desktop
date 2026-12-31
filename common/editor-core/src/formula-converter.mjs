import katex from "katex";
import { mml2omml } from "mathml2omml";

export function latexToOmml(latex) {
  const html = katex.renderToString(latex, { output: "mathml", throwOnError: true });
  const start = html.indexOf("<math");
  const end = html.indexOf("</math>", start);
  const mathml = html.slice(start, end + 7).replace(/<annotation[^>]*>[\s\S]*?<\/annotation>/g, "");
  return mml2omml(mathml);
}
