<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref } from "vue";
import { ElMessage, ElMessageBox } from "element-plus";
import {
  cleanupUnusedAssets,
  closeWorkspace,
  createVersion,
  currentAppWindow,
  deleteVersion,
  exportDocx,
  importAsset,
  loadVersion,
  pickExportDocxPath,
  revealExportedFile,
  saveVersion,
  setVersionStatus
} from "../desktop-api.js";
import { formatDateTime } from "../datetime.js";
import ThesisRichEditor from "../components/ThesisRichEditor.vue";
import { collectDocumentIssues, DEFAULT_CHECK_OPTIONS, documentCompletion } from "@wzpt/editor-core/document-checks";
import { formatReference, parseReferenceLines } from "@wzpt/editor-core/reference-parser";
import {
  chapterList, documentNumbering, documentOutline, newId, plainText, projectSection,
  referenceTargets, replaceSection, sectionFromDocument
} from "@wzpt/editor-core/document-model";

const props = defineProps({
  initialWorkspace: { type: Object, required: true },
  appInfo: { type: Object, required: true }
});
const emit = defineEmits(["close-workspace", "open-template-manager"]);

const workspacePath = ref(props.initialWorkspace.workspacePath);
const versions = ref(props.initialWorkspace.versions);
const currentMeta = ref(props.initialWorkspace.currentVersion.meta);
const thesis = ref(cloneJson(props.initialWorkspace.currentVersion.document));
const activeKey = ref("metadata");
const activeOutlineId = ref("");
const section = ref(null);
const bodyDocument = ref({ type: "doc", content: [] });
const richEditor = ref(null);
const dirty = ref(false);
const saving = ref(false);
const exporting = ref(false);
const lastSaved = ref(formatDateTime(props.initialWorkspace.currentVersion.meta.lastSavedAt));
const importText = ref("");
const draggedReferenceId = ref("");
const checkOptions = reactive(loadCheckOptions());

let unlistenClose = null;
let closingConfirmed = false;
let closeDialogActive = false;

const isFinal = computed(() => currentMeta.value?.status === "FINAL");
const editable = computed(() => !isFinal.value);
const workingDocument = computed(() => {
  if (!thesis.value || !section.value) return thesis.value;
  return projectSection(thesis.value, activeKey.value, submittedSection());
});
const chapters = computed(() => chapterList(workingDocument.value));
const outline = computed(() => documentOutline(workingDocument.value));
const numbering = computed(() => documentNumbering(workingDocument.value));
const targets = computed(() => referenceTargets(workingDocument.value));
const references = computed(() => workingDocument.value?.backMatter?.references || []);
const issues = computed(() => workingDocument.value ? collectDocumentIssues(workingDocument.value, checkOptions) : []);
const progress = computed(() => workingDocument.value ? documentCompletion(workingDocument.value, issues.value) : 0);
const activeChapterLabel = computed(() => numbering.value[activeKey.value.slice(5)] || "");
const studentNamesSummary = computed(() => {
  const names = (workingDocument.value?.metadata?.students || [])
    .map(item => item?.name?.trim())
    .filter(Boolean);
  return names.length ? names.join("、") : "未填写作者";
});
const workspaceFolderName = computed(() => {
  const parts = String(workspacePath.value || "").split(/[\\/]/).filter(Boolean);
  return parts.at(-1) || workspacePath.value;
});
const saveState = computed(() => {
  if (isFinal.value) return "终稿只读";
  if (saving.value) return "保存中…";
  if (dirty.value) return "有未保存修改";
  return lastSaved.value ? `${lastSaved.value} 已保存` : "已保存";
});

function cloneJson(value) {
  return JSON.parse(JSON.stringify(value));
}

function draftKey(versionNo = currentMeta.value?.versionNo) {
  return `desktop-thesis-draft:${workspacePath.value}:v${versionNo}`;
}

function textCount(doc) {
  return plainText(doc).replace(/\s/g, "").length;
}

function loadCheckOptions() {
  try {
    return { ...DEFAULT_CHECK_OPTIONS, ...JSON.parse(localStorage.getItem("desktop-thesis-check-options") || "{}") };
  } catch {
    return { ...DEFAULT_CHECK_OPTIONS };
  }
}

function saveCheckOptions() {
  localStorage.setItem("desktop-thesis-check-options", JSON.stringify(checkOptions));
}

function clearLocalDraft(versionNo = currentMeta.value?.versionNo) {
  localStorage.removeItem(draftKey(versionNo));
}

function writeLocalDraft() {
  if (!editable.value || !workingDocument.value) return;
  try {
    localStorage.setItem(draftKey(), JSON.stringify({
      baseSavedAt: currentMeta.value.lastSavedAt,
      document: workingDocument.value,
      savedAt: new Date().toISOString()
    }));
  } catch {
    // Ignore localStorage quota failures; primary persistence is saveVersion IPC.
  }
}

function readRecoverableDraft(meta, serverDoc) {
  if (meta.status === "FINAL") {
    clearLocalDraft(meta.versionNo);
    return null;
  }
  const raw = localStorage.getItem(draftKey(meta.versionNo));
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw);
    if (
      parsed?.baseSavedAt === meta.lastSavedAt &&
      parsed.document &&
      JSON.stringify(parsed.document) !== JSON.stringify(serverDoc)
    ) {
      return parsed.document;
    }
  } catch {
    // Corrupt draft entry; clean it up below.
  }
  clearLocalDraft(meta.versionNo);
  return null;
}

function syncWindowTitle() {
  const title = workingDocument.value?.metadata?.title?.trim() || "未命名毕业设计";
  document.title = `${title} · 第 ${currentMeta.value?.versionNo || 1} 版 · 毕业设计文档编辑器`;
}

function applyLoadedVersion(loaded, initialSection = "metadata") {
  currentMeta.value = loaded.meta;
  lastSaved.value = formatDateTime(loaded.meta.lastSavedAt);
  const restored = readRecoverableDraft(loaded.meta, loaded.document);
  if (restored) {
    thesis.value = cloneJson(restored);
    dirty.value = true;
    ElMessage.info("已恢复上次未正式保存的本地草稿");
  } else {
    thesis.value = cloneJson(loaded.document);
    dirty.value = false;
  }
  applySection(initialSection, sectionFromDocument(thesis.value, initialSection) || sectionFromDocument(thesis.value, "metadata"));
  syncWindowTitle();
}

function applySection(key, value) {
  section.value = cloneJson(value);
  if (key.startsWith("body:")) {
    bodyDocument.value = { type: "doc", content: section.value.slice(1) };
  }
  activeKey.value = key;
  activeOutlineId.value = key.startsWith("body:") ? key.slice(5) : "";
}

function submittedSection() {
  if (!activeKey.value.startsWith("body:")) return cloneJson(section.value);
  return [cloneJson(section.value[0]), ...cloneJson(bodyDocument.value.content || [])];
}

function commitActiveSectionToThesis() {
  if (!thesis.value || !section.value) return;
  replaceSection(thesis.value, activeKey.value, submittedSection());
}

function openSection(key) {
  if (key === activeKey.value) return true;
  commitActiveSectionToThesis();
  const next = sectionFromDocument(thesis.value, key);
  if (!next) return false;
  applySection(key, next);
  return true;
}

function markDirty() {
  if (!editable.value) return;
  dirty.value = true;
  syncWindowTitle();
  writeLocalDraft();
}

async function save(silent = false) {
  if (!editable.value || !dirty.value) return true;
  saving.value = true;
  try {
    commitActiveSectionToThesis();
    const result = await saveVersion(currentMeta.value.versionNo, thesis.value);
    currentMeta.value = { ...currentMeta.value, lastSavedAt: result.lastSavedAt };
    versions.value = versions.value.map(v =>
      v.versionNo === currentMeta.value.versionNo ? { ...v, lastSavedAt: result.lastSavedAt } : v
    );
    clearLocalDraft();
    dirty.value = false;
    lastSaved.value = formatDateTime(result.lastSavedAt);
    syncWindowTitle();
    if (!silent) ElMessage.success("已保存到本地工作区");
    return true;
  } catch (error) {
    ElMessage.error(error.message || "保存失败");
    return false;
  } finally {
    saving.value = false;
  }
}

function updateBody(value) { bodyDocument.value = value; markDirty(); }
function setChapterTitle(value) { section.value[0].content = value ? [{ type: "text", text: value }] : []; markDirty(); }
function updateAuthors(reference, value) { reference.authors = value.split(/[,，]/).map(item => item.trim()).filter(Boolean); markDirty(); }

function addSecondStudent() {
  if (!editable.value || section.value.students.length >= 2) return;
  section.value.students.push({ name: "", studentId: "" });
  markDirty();
}
function removeSecondStudent() {
  if (!editable.value || section.value.students.length <= 1) return;
  section.value.students.splice(1, 1);
  markDirty();
}

function addKeyword() { section.value.keywords.push(""); markDirty(); }
function removeKeyword(index) { section.value.keywords.splice(index, 1); markDirty(); }
function addReference() {
  section.value.push({
    id: newId("ref_"), type: "J", authors: [], title: "",
    source: null, place: null, publisher: null, year: null, volume: null, issue: null, pages: null
  });
  markDirty();
}
function removeReference(index) { section.value.splice(index, 1); markDirty(); }
function importReferences() {
  const { references: parsed, errors } = parseReferenceLines(importText.value, () => newId("ref_"));
  if (parsed.length) {
    section.value.push(...parsed);
    importText.value = "";
    markDirty();
  }
  if (errors.length) ElMessage.warning(errors.join("；"));
  else if (parsed.length) ElMessage.success(`已按 GB/T 7714—2025 导入 ${parsed.length} 条参考文献，DOI 未保留`);
}
function dropReference(targetId, after) {
  if (!editable.value) return;
  const from = section.value.findIndex(item => item.id === draggedReferenceId.value);
  if (from < 0 || draggedReferenceId.value === targetId) return;
  const [reference] = section.value.splice(from, 1);
  const target = section.value.findIndex(item => item.id === targetId);
  section.value.splice(target + (after ? 1 : 0), 0, reference);
  draggedReferenceId.value = "";
  markDirty();
}
function moveReference(index, offset) {
  const target = index + offset;
  if (target < 0 || target >= section.value.length) return;
  const [reference] = section.value.splice(index, 1);
  section.value.splice(target, 0, reference);
  markDirty();
}

async function addChapter() {
  if (!editable.value || !activeKey.value.startsWith("body:")) return;
  try {
    const result = await ElMessageBox.prompt("请输入新章节标题", "新增章节", { inputValue: "新章节" });
    const title = result.value.trim() || "新章节";
    commitActiveSectionToThesis();
    const id = newId("sec_");
    const chapter = chapters.value.find(item => `body:${item.id}` === activeKey.value);
    if (!chapter) return;
    thesis.value.body.content.splice(
      chapter.end,
      0,
      { type: "heading", attrs: { id, level: 1 }, content: [{ type: "text", text: title }] },
      { type: "paragraph", content: [] }
    );
    applySection(`body:${id}`, sectionFromDocument(thesis.value, `body:${id}`));
    markDirty();
    ElMessage.success("章节已新增");
  } catch (error) {
    if (error !== "cancel" && error !== "close") ElMessage.error(error.message || "新增章节失败");
  }
}

async function deleteChapter() {
  if (!editable.value || !activeKey.value.startsWith("body:")) return;
  try {
    await ElMessageBox.confirm(`删除“${plainText(section.value[0])}”及其全部内容后无法恢复，确认继续？`, "删除章节", { type: "warning" });
    commitActiveSectionToThesis();
    const chapter = chapters.value.find(item => `body:${item.id}` === activeKey.value);
    if (!chapter) return;
    thesis.value.body.content.splice(chapter.start, chapter.end - chapter.start);
    applySection("metadata", sectionFromDocument(thesis.value, "metadata"));
    markDirty();
    ElMessage.success("章节已删除");
  } catch (error) {
    if (error !== "cancel" && error !== "close") ElMessage.error(error.message || "删除章节失败");
  }
}

async function uploadImage(file) {
  return importAsset(file);
}

async function confirmUnsavedChanges(title, confirmText = "保存并继续") {
  if (!dirty.value) return true;
  try {
    await ElMessageBox.confirm("当前版本有未保存修改，是否先保存？", title, {
      confirmButtonText: confirmText,
      cancelButtonText: "放弃修改",
      distinguishCancelAndClose: true
    });
    return await save(true);
  } catch (action) {
    if (action === "close") return false;
    clearLocalDraft();
    dirty.value = false;
    return true;
  }
}

async function handleOpenVersion(versionNo) {
  if (versionNo === currentMeta.value.versionNo) return;
  if (!(await confirmUnsavedChanges("切换版本", "保存并切换"))) return;
  try {
    const loaded = await loadVersion(versionNo);
    applyLoadedVersion(loaded, "metadata");
  } catch (error) {
    ElMessage.error(error.message || "切换版本失败");
  }
}

async function handleCreateVersion() {
  try {
    if (dirty.value && !(await save(true))) return;
    const result = await ElMessageBox.prompt("说明本版本的主要变化（选填，不超过 500 字）", "创建新版本", {
      inputType: "textarea"
    });
    const created = await createVersion(currentMeta.value.versionNo, result.value);
    versions.value = [created, ...versions.value.filter(v => v.versionNo !== created.versionNo)];
    const loaded = await loadVersion(created.versionNo);
    applyLoadedVersion(loaded, activeKey.value);
    ElMessage.success(`已创建并切换至第 ${created.versionNo} 版`);
  } catch (error) {
    if (error !== "cancel" && error !== "close") ElMessage.error(error.message || "创建新版本失败");
  }
}

async function handleSetFinal() {
  try {
    await ElMessageBox.confirm("设为终稿后该版本将锁定只读（其他终稿将自动恢复为草稿），确认继续？", "设为终稿", {
      type: "warning"
    });
    if (dirty.value && !(await save(true))) return;
    const updated = await setVersionStatus(currentMeta.value.versionNo, "FINAL");
    versions.value = updated;
    const me = updated.find(v => v.versionNo === currentMeta.value.versionNo);
    if (me) currentMeta.value = me;
    ElMessage.success("已设置为终稿");
  } catch (error) {
    if (error !== "cancel" && error !== "close") ElMessage.error(error.message || "设置终稿失败");
  }
}

async function handleCancelFinal() {
  try {
    await ElMessageBox.confirm("取消终稿后该版本将恢复为可编辑草稿，确认继续？", "取消终稿", {
      type: "warning"
    });
    const updated = await setVersionStatus(currentMeta.value.versionNo, "DRAFT");
    versions.value = updated;
    const me = updated.find(v => v.versionNo === currentMeta.value.versionNo);
    if (me) currentMeta.value = me;
    ElMessage.success("已恢复为草稿");
  } catch (error) {
    if (error !== "cancel" && error !== "close") ElMessage.error(error.message || "取消终稿失败");
  }
}

async function handleDeleteVersion(versionNo) {
  if (versions.value.length <= 1) return;
  try {
    await ElMessageBox.confirm(`确认永久删除第 ${versionNo} 版？已导入的图片不会被自动删除。`, "删除版本", {
      type: "warning",
      confirmButtonText: "确认删除",
      cancelButtonText: "取消"
    });
    if (versionNo === currentMeta.value.versionNo) {
      clearLocalDraft(versionNo);
      dirty.value = false;
    }
    const remaining = await deleteVersion(versionNo);
    versions.value = remaining;
    if (versionNo === currentMeta.value.versionNo && remaining.length) {
      const loaded = await loadVersion(remaining[0].versionNo);
      applyLoadedVersion(loaded, "metadata");
    }
    ElMessage.success(`已删除第 ${versionNo} 版`);
  } catch (error) {
    if (error !== "cancel" && error !== "close") ElMessage.error(error.message || "删除版本失败");
  }
}

async function handleCleanupAssets() {
  try {
    if (dirty.value) {
      const saved = await save(true);
      if (!saved) return;
    }
    await ElMessageBox.confirm(
      "将扫描工作区内全部现存版本，清理未被任何版本引用的图片文件，确认执行？",
      "清理未使用图片",
      { type: "warning", confirmButtonText: "开始清理", cancelButtonText: "取消" }
    );
    const result = await cleanupUnusedAssets();
    if (result.removedCount === 0) {
      ElMessage.info("工作区所有图片均在引用中，无需清理");
    } else {
      const kb = (result.freedBytes / 1024).toFixed(1);
      ElMessage.success(`已清理 ${result.removedCount} 张未使用图片，释放 ${kb} KB 空间`);
    }
  } catch (error) {
    if (error !== "cancel" && error !== "close") ElMessage.error(error.message || "清理未使用图片失败");
  }
}

async function handleExportDocx() {
  if (exporting.value) return;
  try {
    if (dirty.value && !(await save(true))) return;
    const outputPath = await pickExportDocxPath(workingDocument.value?.metadata);
    if (!outputPath) return;

    exporting.value = true;
    const result = await exportDocx(currentMeta.value.versionNo, outputPath, props.appInfo?.activeTemplateId || null);
    try {
      await ElMessageBox.confirm(
        `已成功导出 Word 文档：\n${result.outputPath}\n\n提示：在 Word 中打开后全选按 F9 可刷新目录、题注与交叉引用域。`,
        "导出完成",
        {
          type: "success",
          confirmButtonText: "打开所在文件夹",
          cancelButtonText: "关闭"
        }
      );
      await revealExportedFile(result.outputPath);
    } catch {
      // User dismissed success dialog.
    }
  } catch (error) {
    ElMessageBox.alert(error.message || "导出 Word 失败", "导出未通过", {
      type: "error",
      confirmButtonText: "知道了"
    });
  } finally {
    exporting.value = false;
  }
}

async function handleSwitchWorkspace() {
  if (!(await confirmUnsavedChanges("切换工作区", "保存并切换"))) return;
  try {
    await closeWorkspace();
  } catch {
    // Proceed to home screen regardless.
  }
  emit("close-workspace");
}

async function navigateOutline(item) {
  const opened = openSection(item.sectionKey);
  if (!opened) return;
  activeOutlineId.value = item.id;
  await nextTick();
  if (item.id === item.chapterId) focusPageTarget('[data-check-target="chapter-title"]');
  else richEditor.value?.focusTarget({ nodeId: item.id });
}

async function goToIssue(issue) {
  const target = issue.target || {};
  const opened = openSection(target.sectionKey || "metadata");
  if (!opened) return;
  await nextTick();
  if (activeKey.value.startsWith("body:") && !target.selector) richEditor.value?.focusTarget(target);
  else if (target.referenceId) focusPageTarget(`[data-reference-id="${CSS.escape(target.referenceId)}"]`);
  else focusPageTarget(target.selector || ".editor-section-heading");
}

function focusPageTarget(selector) {
  const element = document.querySelector(`.workbench-editor ${selector}`);
  if (!element) return;
  element.scrollIntoView({ behavior: "smooth", block: "center" });
  element.classList.remove("issue-target-flash");
  void element.offsetWidth;
  element.classList.add("issue-target-flash");
  const focusable = element.matches("input,textarea,select,[contenteditable=true]")
    ? element
    : element.querySelector("input,textarea,select,[contenteditable=true]");
  focusable?.focus({ preventScroll: true });
  setTimeout(() => element.classList.remove("issue-target-flash"), 3000);
}

function handleKeydown(event) {
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "s") {
    event.preventDefault();
    void save();
  }
}

function handleBeforeUnload(event) {
  if (!dirty.value || closingConfirmed) return;
  event.preventDefault();
  event.returnValue = "";
}

onMounted(async () => {
  applyLoadedVersion(props.initialWorkspace.currentVersion, "metadata");
  window.addEventListener("keydown", handleKeydown);
  window.addEventListener("beforeunload", handleBeforeUnload);
  try {
    const appWindow = currentAppWindow();
    unlistenClose = await appWindow.onCloseRequested(async event => {
      if (closingConfirmed || !dirty.value) return;
      if (closeDialogActive) {
        event.preventDefault();
        return;
      }
      closeDialogActive = true;
      try {
        await ElMessageBox.confirm("当前论文有未保存修改，退出前是否保存？", "退出应用", {
          confirmButtonText: "保存并退出",
          cancelButtonText: "放弃修改",
          distinguishCancelAndClose: true,
          type: "warning"
        });
        const saved = await save(true);
        if (saved) {
          closingConfirmed = true;
        } else {
          event.preventDefault();
        }
      } catch (action) {
        if (action === "cancel") {
          clearLocalDraft();
          dirty.value = false;
          closingConfirmed = true;
        } else {
          event.preventDefault();
        }
      } finally {
        closeDialogActive = false;
      }
    });
  } catch {
    // Non-Tauri browser preview fallback.
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleKeydown);
  window.removeEventListener("beforeunload", handleBeforeUnload);
  if (typeof unlistenClose === "function") unlistenClose();
});
</script>

<template>
  <div v-if="!thesis || !section" class="workbench-loading">
    <span class="workbench-spinner"></span>
    <span>正在加载论文工作台…</span>
  </div>
  <div v-else class="thesis-workbench">
    <header class="workbench-topbar">
      <div class="workbench-brand">
        <span class="workbench-brand-mark">WZ</span>
        <strong>毕业设计文档工作台</strong>
        <span class="workspace-path-pill" :title="workspacePath">{{ workspaceFolderName }}</span>
      </div>
      <div class="workbench-actions">
        <button type="button" class="workbench-button secondary" @click="handleSwitchWorkspace">切换工作区</button>
        <span class="save-state" :class="{ warning: dirty }">{{ saveState }}</span>
        <button v-if="editable" type="button" class="workbench-button secondary" :disabled="saving || !dirty" @click="save()">
          {{ saving ? "保存中…" : "保存" }}
        </button>
        <button type="button" class="workbench-button secondary" @click="handleCreateVersion">创建新版本</button>
        <button v-if="!isFinal" type="button" class="workbench-button secondary" @click="handleSetFinal">设为终稿</button>
        <button v-else type="button" class="workbench-button secondary" @click="handleCancelFinal">取消终稿</button>
        <el-dropdown
          trigger="click"
          @command="cmd => cmd === 'cleanup' ? handleCleanupAssets() : cmd === 'templates' && emit('open-template-manager')"
        >
          <button type="button" class="workbench-button secondary">更多 ⌄</button>
          <template #dropdown>
            <el-dropdown-menu>
              <el-dropdown-item command="templates">
                模板管理（{{ appInfo.defaultTemplate.source === "builtin" ? "内置" : "导入" }}：{{ appInfo.defaultTemplate.name }}）
              </el-dropdown-item>
              <el-dropdown-item command="cleanup" divided>清理未使用图片</el-dropdown-item>
            </el-dropdown-menu>
          </template>
        </el-dropdown>
        <button type="button" class="workbench-button primary" :disabled="exporting" @click="handleExportDocx">
          {{ exporting ? "导出中…" : "导出 Word" }}
        </button>
      </div>
    </header>

    <div class="workbench-layout">
      <aside class="workbench-nav">
        <div class="document-summary">
          <span>当前文档 · 第 {{ currentMeta.versionNo }} 版</span>
          <strong>{{ workingDocument.metadata.title || "未命名毕业设计" }}</strong>
          <small>{{ studentNamesSummary }}</small>
          <em>{{ isFinal ? "终稿（只读）" : "草稿" }}</em>
        </div>
        <nav>
          <button type="button" class="nav-item" :class="{ active: activeKey === 'metadata' }" @click="openSection('metadata')"><span>01</span>基本信息</button>
          <button type="button" class="nav-item" :class="{ active: activeKey === 'front' }" @click="openSection('front')"><span>02</span>前置部分</button>
          <button type="button" class="nav-item" :class="{ active: activeKey.startsWith('body:') }" @click="chapters[0] && openSection(`body:${chapters[0].id}`)"><span>03</span>正文</button>
          <div class="chapter-nav visible">
            <button
              v-for="item in outline"
              :key="item.id"
              type="button"
              :data-level="item.level"
              :class="{ active: item.id === activeOutlineId, 'current-chapter': activeKey === item.sectionKey && item.level === 1 }"
              :title="`${numbering[item.id]} ${item.title}`"
              @click="navigateOutline(item)"
            >
              <span class="outline-number">{{ numbering[item.id] }}</span>
              <span class="outline-title">{{ item.title || "未命名标题" }}</span>
            </button>
          </div>
          <button type="button" class="nav-item" :class="{ active: activeKey === 'thanks' }" @click="openSection('thanks')"><span>04</span>致谢</button>
          <button type="button" class="nav-item" :class="{ active: activeKey === 'references' }" @click="openSection('references')"><span>05</span>参考文献</button>
        </nav>
        <div class="sidebar-note">
          <strong>排版由系统负责</strong>
          <p>这里只编写内容与结构。字体、编号、题注、目录和页码将在导出时按学校模板统一生成。</p>
        </div>
      </aside>

      <main class="workbench-editor">
        <div v-if="isFinal" class="workbench-message">当前版本已设为终稿并只读保护。如需修改，可点击顶部「取消终稿」或「创建新版本」。</div>

        <section v-if="activeKey === 'metadata'" class="workbench-section">
          <div class="editor-section-heading">
            <div><span class="eyebrow">第一步</span><h1>基本信息</h1></div>
            <p>这些内容将自动填入学校封面。</p>
          </div>
          <div class="metadata-grid">
            <label class="workbench-field wide" data-check-target="metadata.title">
              论文题目
              <input v-model="section.title" :readonly="!editable" placeholder="请输入论文题目" @input="markDirty" />
            </label>
            <label class="workbench-field" data-check-target="metadata.major">
              专业
              <input v-model="section.major" :readonly="!editable" placeholder="例如：软件技术" @input="markDirty" />
            </label>
            <label class="workbench-field" data-check-target="metadata.className">
              班级
              <input v-model="section.className" :readonly="!editable" placeholder="例如：软件技术2301" @input="markDirty" />
            </label>

            <div class="metadata-students-bar">
              <span>作者信息（支持 1—2 名学生）</span>
              <div v-if="editable">
                <button v-if="section.students.length < 2" type="button" @click="addSecondStudent">+ 添加第二作者</button>
                <button v-else type="button" class="danger" @click="removeSecondStudent">移除第二作者</button>
              </div>
            </div>

            <template v-for="(student, index) in section.students" :key="index">
              <label class="workbench-field" :data-check-target="`metadata.students.${index}.name`">
                学生{{ index + 1 }}姓名
                <input v-model="student.name" :readonly="!editable" placeholder="请输入姓名" @input="markDirty" />
              </label>
              <label class="workbench-field" :data-check-target="`metadata.students.${index}.studentId`">
                学生{{ index + 1 }}学号
                <input v-model="student.studentId" :readonly="!editable" placeholder="请输入学号" @input="markDirty" />
              </label>
            </template>

            <label class="workbench-field" data-check-target="metadata.advisor.name">
              指导教师
              <input v-model="section.advisor.name" :readonly="!editable" placeholder="请输入指导教师姓名" @input="markDirty" />
            </label>
            <label class="workbench-field" data-check-target="metadata.advisor.title">
              教师职称
              <input v-model="section.advisor.title" :readonly="!editable" placeholder="例如：副教授" @input="markDirty" />
            </label>
            <label class="workbench-field">
              提交年份
              <input v-model.number="section.submission.year" type="number" :readonly="!editable" min="2000" max="2100" @input="markDirty" />
            </label>
            <label class="workbench-field">
              提交月份
              <input v-model.number="section.submission.month" type="number" :readonly="!editable" min="1" max="12" @input="markDirty" />
            </label>
          </div>
        </section>

        <section v-else-if="activeKey === 'front'" class="workbench-section">
          <div class="editor-section-heading"><div><span class="eyebrow">第二步</span><h1>前置部分</h1></div><p>前言和摘要只需输入正文，固定标题由模板生成。</p></div>
          <div class="editor-field" data-check-target="front.foreword"><strong>前言</strong><ThesisRichEditor v-model="section.foreword" :editable="editable" placeholder="说明课题背景、目的和主要工作……" @dirty="markDirty" /><span class="counter">{{ textCount(section.foreword) }} 字</span></div>
          <div class="editor-field" data-check-target="front.abstract"><strong>摘要</strong><ThesisRichEditor v-model="section.abstractText" :editable="editable" placeholder="概括研究目的、方法、成果与结论……" @dirty="markDirty" /><span class="counter">{{ textCount(section.abstractText) }} 字</span></div>
          <div class="keyword-field" data-check-target="front.keywords"><div><strong>关键词</strong><small>逐个添加，建议 3—5 个</small></div><div class="keyword-editor"><span v-for="(_keyword, index) in section.keywords" :key="index" class="keyword-item"><input v-model="section.keywords[index]" :readonly="!editable" @input="markDirty" /><button v-if="editable" type="button" title="删除关键词" @click="removeKeyword(index)">×</button></span><button v-if="editable" type="button" class="add-keyword" @click="addKeyword">+ 添加关键词</button></div></div>
        </section>

        <section v-else-if="activeKey.startsWith('body:')" class="workbench-section body-section">
          <div class="editor-section-heading">
            <div><span class="eyebrow">第三步</span><h1>正文</h1></div>
            <div class="chapter-heading-actions">
              <p>正文按章管理，编号由系统自动计算。</p>
              <div v-if="editable">
                <button type="button" class="workbench-button light" :disabled="plainText(section[0]).trim() === '毕业设计小结'" @click="deleteChapter">删除本章</button>
                <button type="button" class="workbench-button light" :disabled="plainText(section[0]).trim() === '毕业设计小结'" @click="addChapter">在本章后新增</button>
              </div>
            </div>
          </div>
          <div class="chapter-heading-editor" data-check-target="chapter-title">
            <strong>{{ activeChapterLabel }}</strong>
            <input :value="plainText(section[0])" :readonly="!editable" placeholder="输入章节标题" @input="setChapterTitle($event.target.value)" />
          </div>
          <ThesisRichEditor
            :key="`${currentMeta.versionNo}:${activeKey}`"
            ref="richEditor"
            :model-value="bodyDocument"
            :editable="editable"
            body
            :upload-image="uploadImage"
            :references="references"
            :targets="targets"
            @update:model-value="updateBody"
          />
        </section>

        <section v-else-if="activeKey === 'thanks'" class="workbench-section">
          <div class="editor-section-heading"><div><span class="eyebrow">第四步</span><h1>致谢</h1></div><p>致谢标题和版式由模板统一处理。</p></div>
          <div class="editor-field" data-check-target="thanks"><strong>致谢正文</strong><ThesisRichEditor v-model="section" :editable="editable" placeholder="感谢在毕业设计过程中给予帮助的老师和同学……" @dirty="markDirty" /><span class="counter">{{ textCount(section) }} 字</span></div>
        </section>

        <section v-else class="workbench-section">
          <div class="editor-section-heading"><div><span class="eyebrow">第五步</span><h1>参考文献</h1></div><button v-if="editable" type="button" class="workbench-button light" @click="addReference">手动添加</button></div>
          <p class="section-tip">执行 GB/T 7714—2025。可粘贴从 CNKI 等网站复制的参考文献，DOI 将在导入时移除。</p>
          <div v-if="editable" class="reference-import"><label class="workbench-field">粘贴参考文献<textarea v-model="importText" rows="4" placeholder="每行一条参考文献，可一次导入多条"></textarea></label><div><button type="button" class="workbench-button solid" @click="importReferences">解析并导入</button><span>每行一条，可一次导入多条</span></div></div>
          <div class="reference-list">
            <article v-for="(reference, index) in section" :key="reference.id" class="reference-card" :data-reference-id="reference.id" :draggable="editable" @dragstart="draggedReferenceId = reference.id" @dragover.prevent @drop="dropReference(reference.id, $event.offsetY > $event.currentTarget.offsetHeight / 2)">
              <header><div><button v-if="editable" type="button" class="reference-drag-handle" title="拖动调整顺序">⋮⋮</button><strong>[{{ index + 1 }}] 参考文献</strong></div><div v-if="editable"><button type="button" title="上移" @click="moveReference(index, -1)">↑</button><button type="button" title="下移" @click="moveReference(index, 1)">↓</button><button type="button" class="danger" @click="removeReference(index)">删除</button></div></header>
              <div class="reference-fields"><select v-model="reference.type" :disabled="!editable" @change="markDirty"><option v-for="type in ['M','J','D','R','C','N','S','P']" :key="type">{{ type }}</option></select><input :value="reference.authors.join('，')" :readonly="!editable" placeholder="作者，多人用逗号分隔" @input="updateAuthors(reference, $event.target.value)" /><input v-model.number="reference.year" type="number" :readonly="!editable" placeholder="年份" @input="markDirty" /><input v-model="reference.volume" :readonly="!editable" placeholder="卷" @input="markDirty" /><input v-model="reference.issue" :readonly="!editable" placeholder="期" @input="markDirty" /><input v-model="reference.title" class="title" :readonly="!editable" placeholder="文献题名" @input="markDirty" /><input v-model="reference.source" class="source" :readonly="!editable" placeholder="期刊名/来源" @input="markDirty" /><input v-model="reference.pages" :readonly="!editable" placeholder="页码" @input="markDirty" /><input v-model="reference.place" :readonly="!editable" placeholder="出版地" @input="markDirty" /><input v-model="reference.publisher" :readonly="!editable" placeholder="出版者" @input="markDirty" /></div>
              <p>{{ formatReference(reference) }}</p>
            </article>
          </div>
        </section>
      </main>

      <aside class="workbench-inspector">
        <div class="progress-card"><div class="progress-label"><strong>完成情况</strong><span>{{ progress }}%</span></div><div class="progress-track"><span :style="{ width: `${progress}%` }"></span></div><p>{{ issues.length ? `还有 ${issues.length} 项需要处理，完成后即可导出。` : "结构完整，可以创建版本或导出 Word。" }}</p></div>
        <div class="check-card"><div class="check-title"><strong>导出检查</strong><span>{{ issues.length ? `${issues.length} 项` : "已通过" }}</span></div><details class="check-options"><summary>附加检查设置</summary><div><label><input v-model="checkOptions.consecutiveBlankLines" type="checkbox" @change="saveCheckOptions" />连续多个空行</label><label><input v-model="checkOptions.leadingParagraphSpace" type="checkbox" @change="saveCheckOptions" />段首存在空格</label><label><input v-model="checkOptions.chineseSpacing" type="checkbox" @change="saveCheckOptions" />中文文字之间存在空格</label><label><input v-model="checkOptions.chineseEnglishSpacing" type="checkbox" @change="saveCheckOptions" />中英文单词之间存在空格</label><label><input v-model="checkOptions.halfWidthPunctuation" type="checkbox" @change="saveCheckOptions" />中文间使用半角标点</label><label><input v-model="checkOptions.paragraphEndPunctuation" type="checkbox" @change="saveCheckOptions" />段尾缺少句号</label><label><input v-model="checkOptions.unreferencedFiguresAndTables" type="checkbox" @change="saveCheckOptions" />图、表未在正文中引用</label></div></details><ul><li v-for="(issue, index) in issues" :key="`${issue.message}-${index}`" class="issue"><button type="button" @click="goToIssue(issue)">{{ issue.message }}</button></li><template v-if="!issues.length"><li>基本信息与论文结构完整</li><li>图片、表格和引用关系已就绪</li><li>可离线生成学校模板 Word</li></template></ul></div>
        <div class="version-card">
          <div class="check-title"><strong>论文版本</strong><span>{{ versions.length }} 版</span></div>
          <div v-for="version in versions" :key="version.versionNo" class="version-row">
            <button
              type="button"
              class="version-select-btn"
              :class="{ active: version.versionNo === currentMeta.versionNo }"
              @click="handleOpenVersion(version.versionNo)"
            >
              <span>
                第 {{ version.versionNo }} 版
                <small>{{ formatDateTime(version.lastSavedAt || version.createdAt) }}</small>
                <span v-if="version.remark" class="version-remark" :title="version.remark">{{ version.remark }}</span>
              </span>
              <em>{{ version.status === "FINAL" ? "终稿" : "草稿" }}</em>
            </button>
            <button
              v-if="versions.length > 1"
              type="button"
              class="version-delete-btn"
              title="删除此版本"
              @click="handleDeleteVersion(version.versionNo)"
            >
              ×
            </button>
          </div>
        </div>
      </aside>
    </div>
  </div>
</template>
