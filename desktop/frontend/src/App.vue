<script setup>
import { onMounted, ref } from "vue";
import { getAppInfo } from "./desktop-api.js";
import WorkspaceHomeView from "./views/WorkspaceHomeView.vue";
import DesktopWorkbenchView from "./views/DesktopWorkbenchView.vue";
import TemplateManagerDialog from "./components/TemplateManagerDialog.vue";

const loading = ref(true);
const initError = ref("");
const appInfo = ref(null);
const activeWorkspace = ref(null);
const templateDialogVisible = ref(false);

async function loadAppInfo() {
  loading.value = true;
  initError.value = "";
  try {
    appInfo.value = await getAppInfo();
  } catch (error) {
    initError.value = error.message || "无法加载程序配置";
  } finally {
    loading.value = false;
  }
}

function handleWorkspaceOpened(state) {
  activeWorkspace.value = state;
}

function handleWorkspaceClosed() {
  activeWorkspace.value = null;
}

function handleAppInfoUpdated(updated) {
  appInfo.value = updated;
}

onMounted(loadAppInfo);
</script>

<template>
  <div v-if="loading" class="workbench-loading">
    <span class="workbench-spinner"></span>
    <span>正在初始化本地工作环境…</span>
  </div>
  <div v-else-if="initError" class="home-shell">
    <main class="home-main">
      <el-result icon="error" title="程序配置初始化失败" :sub-title="initError">
        <template #extra>
          <el-button type="primary" @click="loadAppInfo">重新检查</el-button>
        </template>
      </el-result>
    </main>
  </div>
  <template v-else>
    <DesktopWorkbenchView
      v-if="activeWorkspace"
      :initial-workspace="activeWorkspace"
      :app-info="appInfo"
      @close-workspace="handleWorkspaceClosed"
      @open-template-manager="templateDialogVisible = true"
    />
    <WorkspaceHomeView
      v-else
      :app-info="appInfo"
      @opened="handleWorkspaceOpened"
      @open-template-manager="templateDialogVisible = true"
    />
    <TemplateManagerDialog
      v-model="templateDialogVisible"
      :app-info="appInfo"
      @updated="handleAppInfoUpdated"
    />
  </template>
</template>
