<script setup>
import { onMounted, ref } from "vue";
import { ElMessage } from "element-plus";
import {
  createWorkspace,
  listRecentWorkspaces,
  openWorkspace,
  pickWorkspaceDirectory,
  removeRecentWorkspace
} from "../desktop-api.js";
import { formatDateTime } from "../datetime.js";

defineProps({
  appInfo: { type: Object, required: true }
});
const emit = defineEmits(["opened", "open-template-manager"]);

const recentList = ref([]);
const busy = ref(false);

async function refreshRecent() {
  try {
    recentList.value = await listRecentWorkspaces();
  } catch (error) {
    ElMessage.error(error.message || "无法读取最近打开列表");
  }
}

async function handleCreate() {
  if (busy.value) return;
  try {
    const dir = await pickWorkspaceDirectory("选择空文件夹作为新论文工作区");
    if (!dir) return;
    busy.value = true;
    const state = await createWorkspace(dir);
    emit("opened", state);
  } catch (error) {
    ElMessage.error(error.message || "新建论文工作区失败");
  } finally {
    busy.value = false;
  }
}

async function handleOpen() {
  if (busy.value) return;
  try {
    const dir = await pickWorkspaceDirectory("选择已有论文工作区文件夹");
    if (!dir) return;
    await openDirectory(dir);
  } catch (error) {
    ElMessage.error(error.message || "打开论文工作区失败");
  }
}

async function openDirectory(dirPath) {
  if (busy.value) return;
  busy.value = true;
  try {
    const state = await openWorkspace(dirPath);
    emit("opened", state);
  } catch (error) {
    ElMessage.error(error.message || "打开论文工作区失败");
    await refreshRecent();
  } finally {
    busy.value = false;
  }
}

async function handleRemoveRecent(path) {
  try {
    await removeRecentWorkspace(path);
    await refreshRecent();
  } catch (error) {
    ElMessage.error(error.message || "移除记录失败");
  }
}

onMounted(refreshRecent);
</script>

<template>
  <div class="home-shell">
    <header class="home-header">
      <div class="home-brand">
        <span class="home-brand-mark">WZ</span>
        <strong>毕业设计文档编辑器</strong>
        <span>v{{ appInfo.appVersion }}</span>
      </div>
      <div class="home-header-right">
        <button
          type="button"
          class="home-template-pill"
          :title="`点击管理模板：${appInfo.defaultTemplate.name}`"
          @click="emit('open-template-manager')"
        >
          <span>当前模板：{{ appInfo.defaultTemplate.name }}</span>
          <em class="home-template-source">{{ appInfo.defaultTemplate.source === "builtin" ? "内置" : "导入" }}</em>
        </button>
        <button type="button" class="home-header-btn" @click="emit('open-template-manager')">
          模板管理
        </button>
      </div>
    </header>

    <main class="home-main">
      <section class="home-hero">
        <h1>本地毕业设计论文工作区</h1>
        <p>
          每篇论文保存在一个独立的本地文件夹内（包含所有版本记录与原图资源）。
          新建工作区时请选择空文件夹；如需迁移或备份，直接拷贝整个工作区文件夹即可。
        </p>
        <div class="home-actions">
          <button type="button" class="home-action-btn primary" :disabled="busy" @click="handleCreate">
            新建论文工作区
          </button>
          <button type="button" class="home-action-btn secondary" :disabled="busy" @click="handleOpen">
            打开已有工作区
          </button>
        </div>
      </section>

      <section class="recent-panel">
        <div class="recent-panel-head">
          <h2>最近打开的工作区</h2>
          <span v-if="recentList.length">共 {{ recentList.length }} 项</span>
        </div>

        <div v-if="!recentList.length" class="recent-empty">
          暂无最近打开记录。请点击上方「新建论文工作区」或「打开已有工作区」开始写作。
        </div>

        <div v-else class="recent-list">
          <div
            v-for="item in recentList"
            :key="item.path"
            class="recent-item"
            :class="{ missing: !item.exists }"
          >
            <button
              type="button"
              class="recent-item-main"
              :disabled="busy || !item.exists"
              @click="openDirectory(item.path)"
            >
              <div class="recent-item-title">
                <strong>{{ item.title || "未命名毕业设计" }}</strong>
                <span v-if="!item.exists" class="recent-missing-tag">文件夹不存在</span>
              </div>
              <div class="recent-item-path" :title="item.path">{{ item.path }}</div>
            </button>
            <div class="recent-item-side">
              <span class="recent-item-time">{{ formatDateTime(item.lastOpenedAt) }}</span>
              <button
                type="button"
                class="recent-remove-btn"
                title="仅从最近列表移除，不会删除磁盘文件"
                @click="handleRemoveRecent(item.path)"
              >
                移除
              </button>
            </div>
          </div>
        </div>
      </section>
    </main>

    <footer class="home-footer">
      完全离线运行 · 无网络端口 · 排版与学校模板校验与教务标准完全一致
    </footer>
  </div>
</template>
