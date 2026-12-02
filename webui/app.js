import { state, q, qa, showToast } from './modules/app-core.js';
import { initI18n, onLanguageChange, syncLanguageToBackend, tr } from './modules/core/i18n.js';
import { renderGlobalParams, bindParamsActions } from './modules/params.js';
import { bindFontSettings, loadFontSettings } from './modules/font-settings.js';
import { bindLanguageSettings } from './modules/lang-settings.js';
import {
  refreshMacros,
  refreshBindings,
  refreshMacroRuntimeProfile,
  bindMacroActions,
} from './modules/macro-bind.js';
import { refreshSchemes, bindSchemeActions } from './modules/macro-schemes.js';
import {
  loadMacroToEditor,
  renderEditorMacroBrowser,
  renderActionList,
  bindEditorActions,
} from './modules/editor/index.js';
import {
  refreshRecordControls,
  renderRecordMacroBrowser,
  bindRecorderActions,
} from './modules/recorder.js';
import { pollConsole, bindConsoleActions } from './modules/console.js';
import { bindCryoDetection, refreshSnapshot, refreshListenerButtonState } from './modules/dashboard.js';
import { bindOverlayActions, refreshOverlaySettings } from './modules/overlay-settings.js';
import { bindLyreActions, refreshLyre } from './modules/lyre.js';
import { bindLauncherActions, refreshLauncherOverview } from './modules/launcher.js';
import { installErrorLogging } from './modules/core/error-log.js';

installErrorLogging('main');

state.renderEditorMacroBrowser = renderEditorMacroBrowser;
state.renderRecordMacroBrowser = renderRecordMacroBrowser;
state.renderActionList = renderActionList;
state.onSelectMacroForEditor = loadMacroToEditor;

const TAB_META = {
  launch: { title: () => tr('游戏启动'), context: () => tr('客户端状态与宏联动启动') },
  plugins: { title: () => tr('插件与注入'), context: () => tr('Plugins 目录、INI 参数与配置预设') },
  game_settings: { title: () => tr('游戏与切服'), context: () => tr('安装路径、启动参数与国/B/国际服切换') },
  macro: {
    title: () => tr('绑定与方案'),
    context: () => state.activeSchemeName
      ? tr('当前方案：{name}', { name: state.activeSchemeName })
      : tr('触发键与方案管理'),
  },
  editor: {
    title: () => tr('宏工作台'),
    context: () => state.selectedMacro || tr('未选择宏文件 · 可直接拖拽积木块编排'),
  },
  automation: { title: () => tr('节点自动化'), context: () => tr('可视化流程画布与 AI 搭建') },
  overlay: { title: () => tr('键鼠浮层'), context: () => tr('屏幕上的键鼠状态显示 · 直播 / 录屏用') },
  lyre: { title: () => tr('原神弹琴'), context: () => tr('曲库、21 键可视化与自动演奏') },
  params: { title: () => tr('全局设置'), context: () => tr('界面外观、执行引擎与录制参数') },
  console: { title: () => tr('系统控制台'), context: () => tr('实时运行状态与诊断输出') },
};

export function syncTopbarHeader() {
  const meta = TAB_META[state.currentTab] || TAB_META.macro;
  const titleEl = q('#topbarTitle');
  const ctxEl = q('#topbarContext');
  if (titleEl) titleEl.textContent = typeof meta.title === 'function' ? meta.title() : meta.title;
  if (ctxEl) ctxEl.textContent = typeof meta.context === 'function' ? meta.context() : meta.context;
}

function setAutomationEditorShellFullscreen(enabled) {
  document.body.classList.toggle('automation-editor-fullscreen', !!enabled);
}

export async function switchTab(tabName) {
  state.currentTab = tabName;
  if (tabName !== 'automation') {
    setAutomationEditorShellFullscreen(false);
    const frame = q('#automationFrame');
    if (frame && frame.contentWindow) {
      frame.contentWindow.postMessage({
        source: 'macro-forge-host',
        type: 'host-force-exit-fullscreen',
      }, '*');
    }
  }

  qa('.tab-btn').forEach((btn) => {
    btn.classList.toggle('active', btn.dataset.tab === tabName);
  });
  qa('.tab-page').forEach((page) => {
    page.classList.toggle('active', page.dataset.tabPage === tabName);
  });
  syncTopbarHeader();

  if (tabName === 'launch' || tabName === 'plugins' || tabName === 'game_settings') {
    await refreshLauncherOverview().catch((err) =>
      showToast(tr('加载启动器配置失败：{err}', { err: err.message })),
    );
  }
  if (tabName === 'params') {
    await Promise.all([loadFontSettings(), renderGlobalParams()]);
  }
  if (tabName === 'overlay') {
    await refreshOverlaySettings().catch((err) =>
      showToast(tr('加载浮层设置失败：{err}', { err: err.message })),
    );
  }
  if (tabName === 'lyre') {
    await refreshLyre().catch((err) =>
      showToast(tr('加载曲库失败：{err}', { err: err.message })),
    );
  }
  if (tabName === 'macro') {
    await refreshSchemes().catch((err) => showToast(tr('加载方案失败：{err}', { err: err.message })));
    await refreshMacros().catch((err) => showToast(tr('加载宏列表失败：{err}', { err: err.message })));
    await refreshBindings().catch(() => {});
    await refreshMacroRuntimeProfile().catch(() => {});
    syncTopbarHeader();
  }
  if (tabName === 'editor') {
    await refreshMacros().catch((err) => showToast(tr('加载宏列表失败：{err}', { err: err.message })));
    await refreshRecordControls();
    renderRecordMacroBrowser();
    syncTopbarHeader();
  }
}

state.switchTab = switchTab;
state.syncTopbarHeader = syncTopbarHeader;

function bindTabs() {
  q('#tabNav')?.addEventListener('click', (e) => {
    const btn = e.target.closest('.tab-btn');
    if (!btn) return;
    switchTab(btn.dataset.tab).catch((err) => showToast(err.message));
  });
}

function bindSidebarCollapse() {
  const shell = q('#appShell');
  const btn = q('#btnToggleSidebar');
  if (!shell || !btn) return;
  const KEY = 'macrodriver-sidebar-collapsed';
  try {
    if (localStorage.getItem(KEY) === '1') shell.classList.add('sidebar-collapsed');
  } catch { /* 忽略 */ }

  btn.addEventListener('click', () => {
    const collapsed = shell.classList.toggle('sidebar-collapsed');
    try { localStorage.setItem(KEY, collapsed ? '1' : '0'); } catch { /* 忽略 */ }
  });
}

function bindAutomationFullscreenBridge() {
  window.addEventListener('message', (event) => {
    const data = event && event.data;
    if (!data || typeof data !== 'object') return;
    if (data.source !== 'automation-editor') return;
    if (data.type !== 'fullscreen-change') return;
    if (state.currentTab !== 'automation') return;
    setAutomationEditorShellFullscreen(!!data.enabled);
  });
}

async function waitForApi(maxRetries = 20, intervalMs = 300) {
  for (let i = 0; i < maxRetries; i++) {
    const api = window.pywebview && window.pywebview.api;
    if (api && typeof api.health === 'function') {
      try {
        const ret = await Promise.race([
          api.health(),
          new Promise((_, reject) => setTimeout(() => reject(new Error('health timeout')), intervalMs)),
        ]);
        if (ret && (ret.ok === true || ret.status === 'ok')) {
          return true;
        }
      } catch (_err) {
        // Proxy 一注入 health 就是函数，还需等到宿主真正响应。
      }
    }
    await new Promise((r) => setTimeout(r, intervalMs));
  }
  return false;
}

async function bootstrap() {
  if (state.bootstrapDone) return;
  state.bootstrapDone = true;

  await initI18n();
  onLanguageChange(() => {
    syncTopbarHeader();
  });

  bindSidebarCollapse();
  bindTabs();
  bindAutomationFullscreenBridge();
  bindLanguageSettings({
    onAfterLanguageChange: () => loadFontSettings({ force: true }),
  });
  bindFontSettings();
  bindParamsActions();
  bindMacroActions();
  bindSchemeActions();
  bindEditorActions();
  bindCryoDetection();
  bindRecorderActions();
  bindConsoleActions();
  bindOverlayActions();
  bindLyreActions();
  bindLauncherActions();

  try {
    const { getLocalizedActionFormDefaults } = await import('./modules/core/constants.js');
    const type = q('#actionType')?.value || 'kd';
    const defaults = getLocalizedActionFormDefaults(type);
    const arg1 = q('#actionArg1');
    const arg2 = q('#actionArg2');
    if (arg1 && !arg1.value.trim()) arg1.value = defaults.arg1;
    if (arg2 && !arg2.value.trim()) arg2.value = defaults.arg2;
  } catch (e) { console.error('动作表单初始化失败：', e); }

  const hasApi = await waitForApi();
  if (hasApi) {
    await syncLanguageToBackend();
  }

  try {
    await switchTab('launch');
  } catch (e) { console.error('切换标签页失败：', e); }

  await Promise.all([refreshSnapshot(), refreshListenerButtonState()]);
  startPolling();
}

window.addEventListener('pywebviewready', () => {
  bootstrap().catch((err) => showToast(err.message || String(err)));
});

window.addEventListener('DOMContentLoaded', () => {
  void initI18n().then(() => syncTopbarHeader());
  setTimeout(() => {
    if (window.pywebview && window.pywebview.api) {
      if (!state.bootstrapDone) {
        bootstrap().catch((err) => showToast(err.message || String(err)));
      }
      return;
    }
    bindLanguageSettings();
    showToast(tr('当前不在桌面宿主环境，界面仅做静态预览'));
  }, 800);
});

function startPolling() {
  if (state.pollTimerId) return;
  state.pollTimerId = setInterval(() => {
    pollConsole();
  }, 500);
  state.snapshotTimerId = setInterval(() => {
    refreshSnapshot();
  }, 1000);
  state.bindingTimerId = setInterval(() => {
    if (state.currentTab === 'macro') {
      refreshBindings().catch(() => {});
    }
  }, 900);
  state.listenerTimerId = setInterval(() => {
    refreshListenerButtonState();
  }, 1500);
}
