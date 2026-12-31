<script setup>
import { computed, ref } from "vue";
import { ElMessage, ElMessageBox } from "element-plus";
import {
  deleteImportedTemplate,
  importTemplate,
  pickTemplateDocxFile,
  selectTemplate
} from "../desktop-api.js";
import { formatDateTime } from "../datetime.js";

const props = defineProps({
  modelValue: Boolean,
  appInfo: { type: Object, required: true }
});
const emit = defineEmits(["update:modelValue", "updated"]);

const busy = ref(false);
const visible = computed({
  get: () => props.modelValue,
  set: value => emit("update:modelValue", value)
});
const templates = computed(() => props.appInfo?.templates || []);

function fileStem(filePath) {
  const base = String(filePath || "").split(/[\\/]/).pop() || "";
  return base.replace(/\.docx$/i, "") || "新导入模板";
}

async function handleImport() {
  if (busy.value) return;
  try {
    const filePath = await pickTemplateDocxFile();
    if (!filePath) return;
    const promptResult = await ElMessageBox.prompt("请输入模板显示名称（不超过 80 字）", "导入 Word 模板", {
      inputValue: fileStem(filePath),
      confirmButtonText: "导入并启用",
      cancelButtonText: "取消"
    });
    busy.value = true;
    const updated = await importTemplate(filePath, promptResult.value);
    emit("updated", updated);
    ElMessage.success(`已导入并切换为模板：${updated.defaultTemplate.name}`);
  } catch (error) {
    if (error !== "cancel" && error !== "close") {
      ElMessage.error(error.message || "导入模板失败");
    }
  } finally {
    busy.value = false;
  }
}

async function handleSelect(item) {
  if (busy.value || item.isActive) return;
  busy.value = true;
  try {
    const updated = await selectTemplate(item.id);
    emit("updated", updated);
    ElMessage.success(`已切换当前模板：${item.name}`);
  } catch (error) {
    ElMessage.error(error.message || "切换模板失败");
  } finally {
    busy.value = false;
  }
}

async function handleDelete(item) {
  if (busy.value || item.source !== "imported") return;
  try {
    await ElMessageBox.confirm(
      `确认删除已导入的模板「${item.name}」？${item.isActive ? "删除后将自动切回内置默认模板。" : ""}`,
      "删除模板",
      { type: "warning", confirmButtonText: "确认删除", cancelButtonText: "取消" }
    );
    busy.value = true;
    const updated = await deleteImportedTemplate(item.id);
    emit("updated", updated);
    ElMessage.success(`已删除模板：${item.name}`);
  } catch (error) {
    if (error !== "cancel" && error !== "close") {
      ElMessage.error(error.message || "删除模板失败");
    }
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <el-dialog v-model="visible" title="模板管理" width="640px" append-to-body>
    <div class="tpl-manager-intro">
      <p>
        导出 Word 时将使用当前启用的学校工程化模板。导入的模板保存在系统用户数据目录中，升级或替换应用程序主体不会丢失。
      </p>
      <button type="button" class="home-action-btn primary tpl-import-btn" :disabled="busy" @click="handleImport">
        + 导入模板 (.docx)
      </button>
    </div>

    <div class="tpl-list">
      <div
        v-for="item in templates"
        :key="item.id"
        class="tpl-item"
        :class="{ active: item.isActive }"
      >
        <div class="tpl-item-info">
          <div class="tpl-item-title">
            <strong>{{ item.name }}</strong>
            <span class="tpl-badge" :class="item.source === 'builtin' ? 'builtin' : 'imported'">
              {{ item.source === "builtin" ? "内置" : "导入" }}
            </span>
            <span v-if="item.isActive" class="tpl-badge active-tag">当前使用</span>
          </div>
          <div class="tpl-item-meta">
            <span>{{ item.fileName }}</span>
            <span v-if="item.importedAt">· 导入于 {{ formatDateTime(item.importedAt) }}</span>
          </div>
        </div>
        <div class="tpl-item-actions">
          <button
            v-if="!item.isActive"
            type="button"
            class="workbench-button light"
            :disabled="busy"
            @click="handleSelect(item)"
          >
            切换使用
          </button>
          <span v-else class="tpl-active-hint">已启用</span>
          <button
            v-if="item.source === 'imported'"
            type="button"
            class="recent-remove-btn"
            :disabled="busy"
            @click="handleDelete(item)"
          >
            删除
          </button>
        </div>
      </div>
    </div>

    <template #footer>
      <el-button @click="visible = false">关闭</el-button>
    </template>
  </el-dialog>
</template>
