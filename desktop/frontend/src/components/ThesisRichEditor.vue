<script setup>
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from "vue";
import { EditorContent, useEditor } from "@tiptap/vue-3";
import { Node, mergeAttributes } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import Heading from "@tiptap/extension-heading";
import { BulletList, ListItem, OrderedList } from "@tiptap/extension-list";
import { Table, TableCell, TableRow, TableView } from "@tiptap/extension-table";
import UniqueID from "@tiptap/extension-unique-id";
import CodeBlockLowlight from "@tiptap/extension-code-block-lowlight";
import { common, createLowlight } from "lowlight";
import "highlight.js/styles/github.css";
import { ElMessage } from "element-plus";
import katex from "katex";
import { latexToOmml } from "@wzpt/editor-core/formula-converter";
import { newId, paragraph } from "@wzpt/editor-core/document-model";
import { thesisAssetUrl } from "../desktop-api.js";

const props = defineProps({
  modelValue: { type: Object, required: true },
  editable: Boolean,
  body: Boolean,
  placeholder: { type: String, default: "请输入内容……" },
  uploadImage: Function,
  assetUrl: {
    type: Function,
    default: thesisAssetUrl
  },
  references: { type: Array, default: () => [] },
  targets: { type: Array, default: () => [] }
});
const emit = defineEmits(["update:modelValue", "dirty"]);

const captionDialog = reactive({ visible: false, mode: "", nodeId: "", value: "", file: null });
const tableDialog = reactive({ visible: false, caption: "", rows: 3, columns: 3, hoverRows: 0, hoverColumns: 0 });
const crossReferenceDialog = reactive({ visible: false, tab: "figure", targetId: "" });
const citationDialog = reactive({ visible: false, referenceId: "" });
const formulaDialog = reactive({ visible: false, block: false, value: "", getPos: null });
const toolbarTick = ref(0);
const orderedMenu = ref(false);
const isComposing = ref(false);
const lowlight = createLowlight(common);
const CODE_LANGUAGES = {
  python: "Python", java: "Java", c: "C", cpp: "C++", csharp: "C#", javascript: "JavaScript",
  typescript: "TypeScript", go: "Go", kotlin: "Kotlin", php: "PHP", sql: "SQL", xml: "HTML/XML",
  css: "CSS", json: "JSON", yaml: "YAML", bash: "Shell", plaintext: "纯文本"
};

function targetById(id) { return props.targets.find(item => item.id === id); }
function referenceLabel(id, display = "label") {
  if (display === "page") return "第×页";
  return targetById(id)?.label || "引用已失效";
}
function citationLabel(id) {
  const index = props.references.findIndex(reference => reference.id === id);
  return index < 0 ? "[?]" : `[${index + 1}]`;
}
function captionText(id, caption = "") { return `${referenceLabel(id)} ${caption.trim()}`; }

const ThesisFigure = Node.create({
  name: "figure", group: "block", atom: true, selectable: true, draggable: true,
  addAttributes: () => ({ id: { default: null }, assetId: { default: null }, caption: { default: "" } }),
  parseHTML: () => [{ tag: "figure[data-thesis-figure]" }],
  renderHTML({ HTMLAttributes }) {
    return ["figure", mergeAttributes(HTMLAttributes, { "data-thesis-figure": "", "data-target": HTMLAttributes.id }),
      ["img", { src: props.assetUrl(HTMLAttributes.assetId), alt: HTMLAttributes.caption || "" }],
      ["figcaption", {}, captionText(HTMLAttributes.id, HTMLAttributes.caption)]];
  },
  addNodeView() {
    return ({ node, getPos }) => {
      const dom = document.createElement("figure");
      dom.dataset.thesisFigure = "";
      dom.dataset.target = node.attrs.id;
      dom.contentEditable = "false";
      const image = document.createElement("img");
      const caption = document.createElement("figcaption");
      const tools = contextTools([{ label: "修改题名", run: () => openCaptionEditor("figure", node.attrs.id) }]);
      dom.append(tools, image, caption);
      const update = current => {
        node = current;
        dom.dataset.target = current.attrs.id;
        image.src = props.assetUrl(current.attrs.assetId);
        image.alt = current.attrs.caption || "";
        caption.textContent = captionText(current.attrs.id, current.attrs.caption);
        return true;
      };
      dom.addEventListener("dblclick", event => { if (!event.target.closest(".context-tools")) openCaptionEditor("figure", node.attrs.id); });
      dom.addEventListener("contextmenu", event => {
        editor.value?.commands.setNodeSelection(getPos());
        showContextTools(tools, dom, "is-active-figure", event);
      });
      update(node);
      return { dom, update, stopEvent: event => Boolean(event.target.closest(".context-tools")) };
    };
  }
});

const CrossReference = Node.create({
  name: "crossReference", group: "inline", inline: true, atom: true, selectable: true,
  addAttributes: () => ({ targetId: { default: null }, display: { default: "label" } }),
  parseHTML: () => [{ tag: "span[data-cross-reference]" }],
  renderHTML({ HTMLAttributes }) {
    return ["span", { class: "thesis-token", "data-cross-reference": HTMLAttributes.targetId, "data-display": HTMLAttributes.display }, referenceLabel(HTMLAttributes.targetId, HTMLAttributes.display)];
  },
  addNodeView() {
    return ({ node }) => {
      const dom = document.createElement("span");
      dom.className = "thesis-token";
      dom.contentEditable = "false";
      const update = current => {
        node = current;
        dom.dataset.crossReference = current.attrs.targetId;
        dom.dataset.display = current.attrs.display;
        dom.textContent = referenceLabel(current.attrs.targetId, current.attrs.display);
        return true;
      };
      update(node);
      return { dom, update };
    };
  }
});

const Citation = Node.create({
  name: "citation", group: "inline", inline: true, atom: true, selectable: true,
  addAttributes: () => ({ referenceId: { default: null } }),
  parseHTML: () => [{ tag: "span[data-citation]" }],
  renderHTML({ HTMLAttributes }) {
    return ["span", { class: "thesis-token citation", "data-citation": HTMLAttributes.referenceId }, citationLabel(HTMLAttributes.referenceId)];
  },
  addNodeView() {
    return ({ node }) => {
      const dom = document.createElement("span");
      dom.className = "thesis-token citation";
      dom.contentEditable = "false";
      const update = current => {
        node = current;
        dom.dataset.citation = current.attrs.referenceId;
        dom.textContent = citationLabel(current.attrs.referenceId);
        return true;
      };
      update(node);
      return { dom, update };
    };
  }
});

const ThesisTable = Table.extend({
  addAttributes() { return { ...this.parent?.(), id: { default: null }, caption: { default: "" } }; },
  addNodeView() {
    return ({ node, view }) => {
      const tableView = new TableView(node, 100, view);
      const caption = document.createElement("div");
      caption.className = "table-caption";
      caption.contentEditable = "false";
      const tools = contextTools([
        { label: "+行", command: "addRowAfter" }, { label: "+列", command: "addColumnAfter" },
        { label: "−行", command: "deleteRow" }, { label: "−列", command: "deleteColumn" },
        { label: "合并单元格", command: "mergeCells" }, { label: "拆分单元格", command: "splitCell" },
        { label: "左对齐", command: "alignLeft" }, { label: "居中", command: "alignCenter" },
        { label: "右对齐", command: "alignRight" }, { label: "修改题名", run: () => openCaptionEditor("table", tableView.node.attrs.id) }
      ]);
      tableView.dom.insertBefore(tools, tableView.dom.firstChild);
      tableView.dom.insertBefore(caption, tableView.table);
      const baseUpdate = tableView.update.bind(tableView);
      tableView.update = current => {
        const updated = baseUpdate(current);
        caption.dataset.target = current.attrs.id;
        caption.textContent = captionText(current.attrs.id, current.attrs.caption);
        return updated;
      };
      caption.addEventListener("dblclick", () => openCaptionEditor("table", tableView.node.attrs.id));
      tableView.dom.addEventListener("contextmenu", event => {
        const cell = event.target.closest("td,th");
        if (!cell?.classList.contains("selectedCell")) {
          const position = editor.value?.view.posAtCoords({ left: event.clientX, top: event.clientY });
          if (position) editor.value.commands.setTextSelection(position.pos);
        }
        showContextTools(tools, tableView.dom, "is-active-table", event);
      });
      tableView.stopEvent = event => Boolean(event.target.closest(".context-tools"));
      tableView.update(node);
      return tableView;
    };
  }
});

const ThesisTableCell = TableCell.extend({
  addAttributes() {
    return {
      ...this.parent?.(),
      textAlign: {
        default: "left",
        parseHTML: element => element.dataset.textAlign || "left",
        renderHTML: attributes => ({ "data-text-align": attributes.textAlign || "left" })
      }
    };
  }
});

const ThesisOrderedList = OrderedList.extend({
  addAttributes() {
    return {
      ...this.parent?.(),
      format: {
        default: "parentheses",
        parseHTML: element => element.dataset.format || "parentheses",
        renderHTML: attributes => ({ "data-format": attributes.format })
      }
    };
  }
});

const ThesisHeading = Heading.extend({
  addAttributes() {
    return {
      ...this.parent?.(),
      number: {
        default: "",
        parseHTML: element => element.dataset.number || "",
        renderHTML: attributes => ({ "data-number": attributes.number || "" })
      }
    };
  }
});

function formulaNode(name, inline) {
  return Node.create({
    name, group: inline ? "inline" : "block", inline, atom: true, selectable: true,
    addAttributes: () => ({ latex: { default: "" }, omml: { default: "" }, assetId: { default: null } }),
    parseHTML: () => [{ tag: `[data-thesis-formula="${name}"]` }],
    renderHTML({ HTMLAttributes }) {
      return [inline ? "span" : "div", mergeAttributes(HTMLAttributes, { class: inline ? "inline-formula" : "formula-block", "data-thesis-formula": name }), HTMLAttributes.latex || ""];
    },
    addNodeView() {
      return ({ node, getPos }) => {
        const dom = document.createElement(inline ? "span" : "div");
        dom.className = inline ? "inline-formula" : "formula-block";
        dom.contentEditable = "false";
        dom.dataset.thesisFormula = name;
        const update = current => {
          node = current;
          renderFormula(dom, current.attrs.latex, !inline);
          return true;
        };
        dom.addEventListener("dblclick", () => openFormulaDialog(!inline, node.attrs.latex, getPos));
        update(node);
        return { dom, update };
      };
    }
  });
}

const editorStarterKit = StarterKit.configure({
  blockquote: false, bold: false, bulletList: false, codeBlock: false, hardBreak: false, heading: false,
  horizontalRule: false, italic: false, link: false, listItem: false, orderedList: false,
  strike: false, underline: false
});
const paragraphStarterKit = StarterKit.configure({
  blockquote: false, bold: false, bulletList: false, code: false, codeBlock: false,
  hardBreak: false, heading: false, horizontalRule: false, italic: false, link: false,
  listItem: false, orderedList: false, strike: false, underline: false
});
const bodyExtensions = [
  editorStarterKit,
  CodeBlockLowlight.configure({ lowlight }),
  ThesisHeading.configure({ levels: [2, 3, 4] }),
  UniqueID.configure({ types: ["heading", "table", "figure"], generateID: ({ node }) => newId({ heading: "sec_", table: "tbl_", figure: "fig_" }[node.type.name]) }),
  BulletList, ThesisOrderedList, ListItem,
  ThesisTable.configure({ resizable: false }), TableRow.extend({ content: "tableCell*" }), ThesisTableCell,
  ThesisFigure, CrossReference, Citation, formulaNode("inlineFormula", true), formulaNode("formulaBlock", false)
];

const editor = useEditor({
  content: props.modelValue,
  editable: props.editable,
  extensions: props.body ? bodyExtensions : [paragraphStarterKit],
  editorProps: {
    attributes: { "data-placeholder": props.placeholder },
    transformPastedHTML: sanitizePastedHtml,
    handleDOMEvents: {
      compositionstart() {
        isComposing.value = true;
        return false;
      },
      compositionend() {
        isComposing.value = false;
        nextTick(refreshDerivedLabels);
        return false;
      }
    },
    handlePaste(_view, event) {
      if (!props.body || !props.editable || !props.uploadImage) return false;
      const images = extractClipboardImages(event.clipboardData);
      if (!images.length) return false;
      event.preventDefault();
      void pasteImages(images);
      return true;
    }
  },
  onCreate: () => nextTick(refreshDerivedLabels),
  onUpdate({ editor, transaction }) {
    if (transaction.getMeta("derivedNumbering")) return;
    emit("update:modelValue", editor.getJSON());
    emit("dirty");
    if (!isComposing.value && !editor.view.composing) {
      nextTick(refreshDerivedLabels);
    }
  },
  onSelectionUpdate() { toolbarTick.value++; closeContextTools(); }
});

watch(() => props.modelValue, value => {
  if (!editor.value || JSON.stringify(editor.value.getJSON()) === JSON.stringify(value)) return;
  editor.value.commands.setContent(value, { emitUpdate: false });
  nextTick(refreshDerivedLabels);
}, { deep: true });
watch(() => props.editable, value => editor.value?.setEditable(value));
watch([() => props.targets, () => props.references], () => {
  if (!isComposing.value && !editor.value?.view.composing) {
    nextTick(refreshDerivedLabels);
  }
}, { deep: true });

const selectedBlockStyle = computed(() => {
  toolbarTick.value;
  for (const level of [2, 3, 4]) if (editor.value?.isActive("heading", { level })) return level;
  return 0;
});
const orderedFormat = computed(() => {
  toolbarTick.value;
  return editor.value?.isActive("orderedList") ? editor.value.getAttributes("orderedList").format || "parentheses" : "";
});
const codeLanguage = computed(() => {
  toolbarTick.value;
  if (!editor.value?.isActive("codeBlock")) return null;
  const language = editor.value.getAttributes("codeBlock").language || "";
  const { $from } = editor.value.state.selection;
  const detected = language ? "" : lowlight.highlightAuto($from.parent.textContent).data?.language;
  return { language, detected: CODE_LANGUAGES[detected] || detected || "" };
});
const crossReferenceOptions = computed(() => props.targets.filter(item => ({ figure: "figure", table: "table", chapter: "heading" }[crossReferenceDialog.tab] === item.type)));
const formulaPreview = computed(() => {
  try { return katex.renderToString(formulaDialog.value || "?", { output: "mathml", displayMode: formulaDialog.block, throwOnError: true, trust: false }); }
  catch { return ""; }
});

function setBlockStyle(level) {
  if (Number(level)) editor.value?.chain().focus().setHeading({ level: Number(level) }).run();
  else editor.value?.chain().focus().setParagraph().run();
}
function setOrderedListFormat(format) {
  const chain = editor.value?.chain().focus();
  if (!editor.value?.isActive("orderedList")) chain.toggleOrderedList();
  chain.updateAttributes("orderedList", { format }).run();
  orderedMenu.value = false;
}

function setCodeLanguage(language) {
  editor.value?.chain().focus().updateAttributes("codeBlock", { language: language || null }).run();
}

function openCaptionForFile(event) {
  const file = event.target.files?.[0];
  event.target.value = "";
  if (!file) return;
  Object.assign(captionDialog, { mode: "new-figure", file, value: file.name.replace(/\.[^.]+$/, ""), visible: true });
}
function openCaptionEditor(type, nodeId) {
  if (!props.editable) return;
  let found;
  editor.value?.state.doc.descendants(node => {
    if (node.type.name === type && node.attrs.id === nodeId) { found = node; return false; }
  });
  if (!found) return;
  Object.assign(captionDialog, { mode: type, nodeId, value: found.attrs.caption || "", file: null, visible: true });
}
async function confirmCaption() {
  const caption = captionDialog.value.trim();
  if (!caption) return ElMessage.warning("题名不能为空");
  if (captionDialog.mode === "new-figure") {
    try {
      const uploaded = await props.uploadImage(captionDialog.file);
      editor.value.chain().focus().insertContent([{ type: "figure", attrs: { id: newId("fig_"), assetId: uploaded.assetId, caption } }, paragraph()]).run();
    } catch (error) { return ElMessage.error(error.message || "图片导入失败"); }
  } else updateNodeCaption(captionDialog.mode, captionDialog.nodeId, caption);
  captionDialog.visible = false;
  captionDialog.file = null;
}
function updateNodeCaption(type, id, caption) {
  let position;
  editor.value?.state.doc.descendants((node, pos) => {
    if (node.type.name === type && node.attrs.id === id) { position = pos; return false; }
  });
  if (position === undefined) return;
  const node = editor.value.state.doc.nodeAt(position);
  editor.value.view.dispatch(editor.value.state.tr.setNodeMarkup(position, undefined, { ...node.attrs, caption }));
}

function openTableDialog() { Object.assign(tableDialog, { visible: true, caption: "", rows: 3, columns: 3, hoverRows: 0, hoverColumns: 0 }); }
function confirmTable() {
  const caption = tableDialog.caption.trim();
  if (!caption) return ElMessage.warning("表格题名不能为空");
  const cell = () => ({ type: "tableCell", attrs: { textAlign: "left" }, content: [paragraph()] });
  editor.value.chain().focus().insertContent({
    type: "table", attrs: { id: newId("tbl_"), caption },
    content: Array.from({ length: tableDialog.rows }, () => ({ type: "tableRow", content: Array.from({ length: tableDialog.columns }, cell) }))
  }).run();
  tableDialog.visible = false;
}

function openCrossReferenceDialog() {
  crossReferenceDialog.tab = "figure";
  crossReferenceDialog.targetId = props.targets.find(item => item.type === "figure")?.id || "";
  crossReferenceDialog.visible = true;
}
function switchReferenceTab(tab) {
  crossReferenceDialog.tab = tab;
  crossReferenceDialog.targetId = crossReferenceOptions.value[0]?.id || "";
}
function confirmCrossReference() {
  if (!crossReferenceDialog.targetId) return;
  editor.value.chain().focus().insertContent({ type: "crossReference", attrs: { targetId: crossReferenceDialog.targetId, display: "label" } }).run();
  crossReferenceDialog.visible = false;
}
function openCitationDialog() {
  if (!props.references.length) return ElMessage.warning("请先添加一条参考文献");
  citationDialog.referenceId = props.references[0].id;
  citationDialog.visible = true;
}
function confirmCitation() {
  if (!citationDialog.referenceId) return;
  editor.value.chain().focus().insertContent({ type: "citation", attrs: { referenceId: citationDialog.referenceId } }).run();
  citationDialog.visible = false;
}

function openFormulaDialog(block, value = "", getPos = null) {
  if (!props.editable) return;
  if (!getPos && !block && editor.value?.isActive("heading")) return ElMessage.warning("公式不能插入标题，请先将光标移到正文段落");
  Object.assign(formulaDialog, { block, value, getPos, visible: true });
}
function confirmFormula() {
  const latex = formulaDialog.value.trim();
  if (!latex) return ElMessage.warning("LaTeX 公式不能为空");
  try {
    const attrs = { latex, omml: latexToOmml(latex) };
    if (formulaDialog.getPos) {
      const position = formulaDialog.getPos();
      const node = editor.value.state.doc.nodeAt(position);
      editor.value.view.dispatch(editor.value.state.tr.setNodeMarkup(position, undefined, { ...node.attrs, ...attrs }));
    } else {
      const node = { type: formulaDialog.block ? "formulaBlock" : "inlineFormula", attrs };
      editor.value.chain().focus().insertContent(formulaDialog.block ? [node, paragraph()] : node).run();
    }
    formulaDialog.visible = false;
    formulaDialog.getPos = null;
  } catch { ElMessage.error("LaTeX 公式无法解析，请检查命令和括号"); }
}

function extractClipboardImages(clipboardData) {
  const fromFiles = [...(clipboardData?.files || [])].filter(file => file.type.startsWith("image/"));
  if (fromFiles.length) return fromFiles;
  const fromItems = [];
  for (const item of clipboardData?.items || []) {
    if (item.kind === "file" && item.type.startsWith("image/")) {
      const file = item.getAsFile();
      if (file) fromItems.push(file);
    }
  }
  return fromItems;
}

async function normalizeImageFile(file) {
  if (file.type === "image/png" || file.type === "image/jpeg") return file;
  const objectUrl = URL.createObjectURL(file);
  try {
    const img = await new Promise((resolve, reject) => {
      const element = new Image();
      element.onload = () => resolve(element);
      element.onerror = () => reject(new Error("无法解析剪贴板中的图片格式"));
      element.src = objectUrl;
    });
    const canvas = document.createElement("canvas");
    canvas.width = img.naturalWidth || img.width;
    canvas.height = img.naturalHeight || img.height;
    const context = canvas.getContext("2d");
    if (!context || !canvas.width || !canvas.height) throw new Error("无法转换剪贴板图片");
    context.drawImage(img, 0, 0);
    const blob = await new Promise(resolve => canvas.toBlob(resolve, "image/png"));
    if (!blob) throw new Error("无法将剪贴板图片转换为 PNG");
    const baseName = (file.name || "粘贴图片").replace(/\.[^.]+$/, "") || "粘贴图片";
    return new File([blob], `${baseName}.png`, { type: "image/png" });
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}

async function pasteImages(files) {
  try {
    const content = [];
    for (const rawFile of files) {
      const file = await normalizeImageFile(rawFile);
      const uploaded = await props.uploadImage(file);
      content.push({ type: "figure", attrs: { id: newId("fig_"), assetId: uploaded.assetId, caption: file.name.replace(/\.[^.]+$/, "") || "粘贴图片" } }, paragraph());
    }
    editor.value.chain().focus().insertContent(content).run();
    ElMessage.success(`已粘贴 ${files.length} 张图片，可双击图片修改题名`);
  } catch (error) { ElMessage.error(error.message || "无法读取剪贴板中的图片"); }
}
function sanitizePastedHtml(html) {
  const pasted = new DOMParser().parseFromString(html, "text/html");
  pasted.querySelectorAll("script,style,meta,link").forEach(element => element.remove());
  pasted.querySelectorAll("*").forEach(element => {
    [...element.attributes].forEach(attribute => {
      if (attribute.name === "style" || attribute.name === "class" || attribute.name.startsWith("data-") || attribute.name.startsWith("mso-")) element.removeAttribute(attribute.name);
    });
    if (element.tagName === "FONT") element.replaceWith(...element.childNodes);
    if (/^H[56]$/.test(element.tagName)) {
      const paragraphElement = pasted.createElement("p");
      paragraphElement.append(...element.childNodes);
      element.replaceWith(paragraphElement);
    }
  });
  return pasted.body.innerHTML;
}
function renderFormula(element, latex, displayMode) {
  try {
    element.innerHTML = katex.renderToString(latex || "?", { output: "mathml", displayMode, throwOnError: true, trust: false });
    element.classList.remove("formula-invalid");
  } catch {
    element.textContent = latex || "请输入 LaTeX 公式";
    element.classList.add("formula-invalid");
  }
  element.title = props.editable ? `${latex || "空公式"}（双击修改）` : (latex || "空公式");
}

function refreshDerivedLabels() {
  if (isComposing.value || editor.value?.view.composing) return;
  const root = editor.value?.view.dom;
  if (!root) return;
  let transaction = editor.value.state.tr;
  let changed = false;
  editor.value.state.doc.descendants((node, position) => {
    if (node.type.name !== "heading") return;
    const number = targetById(node.attrs.id)?.label || "";
    if (node.attrs.number === number) return;
    transaction = transaction.setNodeMarkup(position, undefined, { ...node.attrs, number });
    changed = true;
  });
  if (changed) editor.value.view.dispatch(transaction.setMeta("derivedNumbering", true));
  root.querySelectorAll("[data-cross-reference]").forEach(element => { element.textContent = referenceLabel(element.dataset.crossReference, element.dataset.display); });
  root.querySelectorAll("[data-citation]").forEach(element => { element.textContent = citationLabel(element.dataset.citation); });
  root.querySelectorAll("figure[data-target]").forEach(element => {
    const target = targetById(element.dataset.target);
    const caption = element.querySelector("figcaption");
    if (target && caption) caption.textContent = `${target.label} ${target.title}`;
  });
  root.querySelectorAll(".table-caption[data-target]").forEach(element => {
    const target = targetById(element.dataset.target);
    if (target) element.textContent = `${target.label} ${target.title}`;
  });
}

const tableCommands = {
  addRowAfter: [() => editor.value.chain().focus().addRowAfter().run(), "请先把光标放入表格单元格"],
  addColumnAfter: [() => editor.value.chain().focus().addColumnAfter().run(), "请先把光标放入表格单元格"],
  deleteRow: [() => editor.value.chain().focus().deleteRow().run(), "请先把光标放入表格单元格"],
  deleteColumn: [() => editor.value.chain().focus().deleteColumn().run(), "请先把光标放入表格单元格"],
  mergeCells: [() => editor.value.chain().focus().mergeCells().run(), "请先拖选两个或更多相邻单元格"],
  splitCell: [() => editor.value.chain().focus().splitCell().run(), "请先把光标放入已经合并的单元格"],
  alignLeft: [() => editor.value.chain().focus().setCellAttribute("textAlign", "left").run(), "请先选中表格单元格"],
  alignCenter: [() => editor.value.chain().focus().setCellAttribute("textAlign", "center").run(), "请先选中表格单元格"],
  alignRight: [() => editor.value.chain().focus().setCellAttribute("textAlign", "right").run(), "请先选中表格单元格"]
};
function contextTools(items) {
  const tools = document.createElement("div");
  tools.className = "context-tools";
  tools.contentEditable = "false";
  items.forEach(item => {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = item.label;
    button.addEventListener("mousedown", event => event.preventDefault());
    button.addEventListener("click", () => {
      if (item.command) {
        const [run, message] = tableCommands[item.command];
        if (!run()) ElMessage.warning(message);
      } else item.run();
    });
    tools.append(button);
  });
  return tools;
}
function showContextTools(tools, owner, activeClass, event) {
  if (!props.editable || event.target.closest(".context-tools")) return;
  event.preventDefault();
  event.stopPropagation();
  closeContextTools();
  tools.style.left = `${event.clientX}px`;
  tools.style.top = `${event.clientY}px`;
  owner.classList.add(activeClass);
}
function closeContextTools() {
  document.querySelectorAll(".thesis-rich-editor .is-active-figure, .thesis-rich-editor .is-active-table").forEach(element => element.classList.remove("is-active-figure", "is-active-table"));
}

async function focusTarget(target = {}) {
  await nextTick();
  const root = editor.value?.view.dom;
  if (!root) return;
  let element;
  if (target.inlineType && target.inlineId) {
    const attribute = target.inlineType === "citation" ? "data-citation" : "data-cross-reference";
    element = root.querySelector(`[${attribute}="${CSS.escape(target.inlineId)}"]`);
  }
  if (!element && target.nodeId) element = root.querySelector(`[data-id="${CSS.escape(target.nodeId)}"], [data-target="${CSS.escape(target.nodeId)}"]`);
  if (!element && Number.isInteger(target.bodyNodeIndex) && target.bodyNodeIndex >= 0) element = root.children[target.bodyNodeIndex];
  element ||= root;
  element.scrollIntoView({ behavior: "smooth", block: "center" });
  element.classList.remove("issue-target-flash");
  void element.offsetWidth;
  element.classList.add("issue-target-flash");
  setTimeout(() => element.classList.remove("issue-target-flash"), 3000);
}

defineExpose({ focusTarget });
onBeforeUnmount(() => editor.value?.destroy());
</script>

<template>
  <div class="thesis-rich-editor" :class="{ readonly: !editable, 'body-rich-editor': body }">
    <div v-if="body && editable" class="thesis-editor-toolbar" aria-label="论文编辑工具栏">
      <select :value="selectedBlockStyle" aria-label="段落类型" @change="setBlockStyle($event.target.value)"><option :value="0">正文</option><option :value="2">二级标题</option><option :value="3">三级标题</option><option :value="4">四级标题</option></select>
      <span class="toolbar-separator"></span>
      <label class="editor-icon-button" title="插入图片" aria-label="插入图片"><svg viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="8.5" cy="9" r="1.5"/><path d="m4 17 5-5 4 4 2-2 5 5"/></svg><input type="file" accept="image/png,image/jpeg" hidden @change="openCaptionForFile" /></label>
      <button type="button" class="editor-icon-button" title="插入表格" @click="openTableDialog"><svg viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="16" rx="1"/><path d="M3 10h18M3 15h18M9 4v16M15 4v16"/></svg></button>
      <button type="button" class="editor-icon-button" title="插入交叉引用" @click="openCrossReferenceDialog"><svg viewBox="0 0 24 24"><path d="m9 15-1.5 1.5a4 4 0 0 1-5.7-5.7l3-3a4 4 0 0 1 5.7 0M15 9l1.5-1.5a4 4 0 0 1 5.7 5.7l-3 3a4 4 0 0 1-5.7 0M8 12h8"/></svg></button>
      <button type="button" class="editor-icon-button" title="插入文献引用" @click="openCitationDialog"><svg viewBox="0 0 24 24"><path d="M5 4h12a2 2 0 0 1 2 2v14H7a2 2 0 0 1-2-2Z"/><path d="M8 8h7M8 12h4"/><path d="m15 15 2-2 2 2"/></svg></button>
      <span class="toolbar-separator"></span>
      <button type="button" class="editor-icon-button" :class="{ active: editor?.isActive('codeBlock') }" title="代码块" @click="editor.chain().focus().toggleCodeBlock().run()"><svg viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="m10 9-3 3 3 3M14 9l3 3-3 3"/></svg></button>
      <select v-if="codeLanguage" :value="codeLanguage.language" aria-label="代码语言" title="代码语言" @change="setCodeLanguage($event.target.value)"><option value="">自动识别{{ codeLanguage.detected ? `（${codeLanguage.detected}）` : "" }}</option><option v-for="(label, key) in CODE_LANGUAGES" :key="key" :value="key">{{ label }}</option></select>
      <button type="button" class="editor-icon-button" :class="{ active: editor?.isActive('code') }" title="行内代码" @click="editor.chain().focus().toggleCode().run()"><svg viewBox="0 0 24 24"><path d="m9 7-5 5 5 5M15 7l5 5-5 5M13 5l-2 14"/></svg></button>
      <span class="toolbar-separator"></span>
      <button type="button" class="editor-icon-button" :class="{ active: editor?.isActive('bulletList') }" title="无序列表" @click="editor.chain().focus().toggleBulletList().run()"><svg viewBox="0 0 24 24"><circle cx="5" cy="7" r="1"/><circle cx="5" cy="12" r="1"/><circle cx="5" cy="17" r="1"/><path d="M9 7h11M9 12h11M9 17h11"/></svg></button>
      <div class="toolbar-menu"><button type="button" class="editor-icon-button ordered-trigger" :class="{ active: editor?.isActive('orderedList') }" title="有序列表" @click="orderedMenu=!orderedMenu"><svg viewBox="0 0 24 24"><path d="M10 7h10M10 12h10M10 17h10"/><path d="M4 6h2v3M4 13c.5-.7 2-1 2-2 0-.7-.5-1-1-1M4 16h2l-2 3h2"/></svg><span>⌄</span></button><div v-if="orderedMenu" class="toolbar-popover"><button type="button" :class="{ selected: orderedFormat==='parentheses' }" @click="setOrderedListFormat('parentheses')">（1）（2）</button><button type="button" :class="{ selected: orderedFormat==='circled' }" @click="setOrderedListFormat('circled')">①②</button></div></div>
      <span class="toolbar-separator"></span>
      <button type="button" class="editor-icon-button" title="插入行内公式" @click="openFormulaDialog(false)"><svg viewBox="0 0 24 24"><path d="M4 8h6M7 5v11c0 2-1 3-3 3M12 9l7 7M19 9l-7 7"/></svg></button>
      <button type="button" class="editor-icon-button" title="插入公式块" @click="openFormulaDialog(true)"><svg viewBox="0 0 24 24"><path d="M18 5H7l5 7-5 7h11M3 4v16M21 4v16"/></svg></button>
    </div>
    <div class="editor-ruler" aria-hidden="true"><div class="editor-ruler-numbers"><span>0</span><span>2</span><span>4</span><span>6</span><span>8</span><span>10</span><span>12</span><span>14</span><span>16</span><span>18</span></div><div class="editor-ruler-track"></div><span class="editor-ruler-marker"></span></div>
    <EditorContent :editor="editor" />
    <p v-if="body" class="editor-help">右键点击图片或表格，可修改题名、增删行列、合并单元格及设置对齐；双击公式可修改 LaTeX。从 Word 或网页粘贴时会自动清除外部文字样式。</p>

    <el-dialog v-model="captionDialog.visible" :title="captionDialog.mode==='new-figure' ? '插入图片' : '修改题名'" width="440px" append-to-body><label class="workbench-field">题名<input v-model="captionDialog.value" maxlength="100" /></label><template #footer><el-button @click="captionDialog.visible=false">取消</el-button><el-button type="primary" @click="confirmCaption">确定</el-button></template></el-dialog>
    <el-dialog v-model="tableDialog.visible" title="插入表格" width="470px" append-to-body><label class="workbench-field">表格题名<input v-model="tableDialog.caption" maxlength="100" /></label><div class="table-size-heading"><strong>点击选择行列数</strong><span><template v-if="tableDialog.hoverRows">预览 {{ tableDialog.hoverColumns }} × {{ tableDialog.hoverRows }} · </template>已选 {{ tableDialog.columns }} × {{ tableDialog.rows }} 表格</span></div><div class="table-size-grid" @mouseleave="Object.assign(tableDialog,{hoverRows:0,hoverColumns:0})"><template v-for="row in 8" :key="row"><button v-for="column in 10" :key="`${row}-${column}`" type="button" :class="{ selected: row<=tableDialog.rows && column<=tableDialog.columns, preview: tableDialog.hoverRows>0 && row<=tableDialog.hoverRows && column<=tableDialog.hoverColumns }" @mouseenter="Object.assign(tableDialog,{hoverRows:row,hoverColumns:column})" @click="Object.assign(tableDialog,{rows:row,columns:column,hoverRows:0,hoverColumns:0})"></button></template></div><template #footer><el-button @click="tableDialog.visible=false">取消</el-button><el-button type="primary" @click="confirmTable">插入表格</el-button></template></el-dialog>
    <el-dialog v-model="crossReferenceDialog.visible" title="插入交叉引用" width="440px" append-to-body><div class="reference-tabs"><button v-for="item in [{key:'figure',label:'图'},{key:'table',label:'表'},{key:'chapter',label:'章节'}]" :key="item.key" type="button" :class="{ active:crossReferenceDialog.tab===item.key }" @click="switchReferenceTab(item.key)">{{ item.label }}</button></div><label class="workbench-field">选择内容<select v-model="crossReferenceDialog.targetId"><option v-if="!crossReferenceOptions.length" value="">暂无可引用内容</option><option v-for="target in crossReferenceOptions" :key="target.id" :value="target.id">{{ target.label }} {{ target.title }}</option></select></label><template #footer><el-button @click="crossReferenceDialog.visible=false">取消</el-button><el-button type="primary" :disabled="!crossReferenceDialog.targetId" @click="confirmCrossReference">插入引用</el-button></template></el-dialog>
    <el-dialog v-model="citationDialog.visible" title="插入文献引用" width="440px" append-to-body><label class="workbench-field">选择参考文献<select v-model="citationDialog.referenceId"><option v-for="(reference,index) in references" :key="reference.id" :value="reference.id">[{{ index+1 }}] {{ reference.title || '未命名文献' }}</option></select></label><template #footer><el-button @click="citationDialog.visible=false">取消</el-button><el-button type="primary" @click="confirmCitation">插入引用</el-button></template></el-dialog>
    <el-dialog v-model="formulaDialog.visible" :title="`${formulaDialog.getPos ? '修改' : '插入'}${formulaDialog.block ? '公式块' : '行内公式'}`" width="520px" append-to-body><label class="workbench-field">LaTeX 公式<textarea v-model="formulaDialog.value" rows="3" placeholder="例如：E = mc^2 或 \frac{a}{b}"></textarea></label><div class="formula-preview-wrap"><strong>预览</strong><div v-if="formulaPreview" class="formula-preview" v-html="formulaPreview"></div><div v-else class="formula-preview formula-invalid">{{ formulaDialog.value || "请输入 LaTeX 公式" }}</div></div><template #footer><el-button @click="formulaDialog.visible=false">取消</el-button><el-button type="primary" @click="confirmFormula">确定</el-button></template></el-dialog>
  </div>
</template>
