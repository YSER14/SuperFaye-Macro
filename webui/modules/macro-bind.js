import { state } from './core/state.js';
import { q, showToast, copyTextToClipboard } from './core/dom.js';
import { apiCall } from './core/api.js';
import { onLanguageChange, tr } from './core/i18n.js';
import { openPromptDialog, openConfirmDialog, openCustomDialog } from './core/dialog.js';
import { refreshListenerButtonState, refreshSnapshot } from './dashboard.js';
import { renderMacroTreeList } from './macro-tree.js';
import { openImportMacroDialog } from './macro-import.js';

let deletingMacro = false;

const PRESS_MODE_LABELS = {
  normal: '普通（按一次跑一次）',
  pause_resume: '暂停 / 继续切换',
  hold_pause: '按住暂停',
  stop_restart: '停止并重启',
  parallel_trigger: '并发触发',
  release_stop: '抬起即停止',
  release_pause: '抬起即暂停',
};

const TRIGGER_KEY_LABELS = {
  mouse_x1: '鼠标侧键 1',
  mouse_x2: '鼠标侧键 2',
  mouse_left: '鼠标左键',
  mouse_right: '鼠标右键',
  mouse_middle: '鼠标中键',
  mouse_wheel_up: '滚轮向上',
  mouse_wheel_down: '滚轮向下',
  esc: 'Esc',
  space: 'Space',
  enter: 'Enter',
  tab: 'Tab',
  shift: 'Shift',
  ctrl: 'Ctrl',
  alt: 'Alt',
  backspace: 'Backspace',
  delete: 'Delete',
  insert: 'Insert',
  home: 'Home',
  end: 'End',
  page_up: 'PageUp',
  page_down: 'PageDown',
  up: '↑',
  down: '↓',
  left: '←',
  right: '→',
  capslock: 'CapsLock',
  caps_lock: 'CapsLock',
  numlock: 'NumLock',
  num_lock: 'NumLock',
  scroll_lock: 'ScrollLock',
  print_screen: 'PrintScreen',
  ctrl_l: '左 Ctrl',
  ctrl_r: '右 Ctrl',
  alt_l: '左 Alt',
  alt_r: '右 Alt',
  shift_l: '左 Shift',
  shift_r: '右 Shift',
  cmd: '左 Win',
  cmd_r: '右 Win',
  numpad_enter: '小键盘 Enter',
  num_add: '小键盘 +',
  num_subtract: '小键盘 -',
  num_multiply: '小键盘 *',
  num_divide: '小键盘 /',
  num_decimal: '小键盘 .',
  num_separator: '小键盘分隔键',
  volume_mute: '静音',
  volume_down: '减小音量',
  volume_up: '增大音量',
  media_previous: '上一曲',
  media_next: '下一曲',
  media_play_pause: '播放 / 暂停',
  media_stop: '停止播放',
  browser_back: '浏览器后退',
  browser_forward: '浏览器前进',
  browser_refresh: '浏览器刷新',
  browser_stop: '停止加载网页',
  browser_search: '浏览器搜索',
  browser_favorites: '浏览器收藏',
  browser_home: '浏览器首页',
  launch_mail: '打开邮件',
  launch_media: '打开媒体播放器',
  launch_app_1: '应用快捷键 1',
  launch_app_2: '应用快捷键 2',
};

const VALID_PRESS_MODES = Object.keys(PRESS_MODE_LABELS);
const RELEASE_PRESS_MODES = ['hold_pause', 'release_stop', 'release_pause'];
const TRIGGER_GROUP_LABELS = {
  mouse: '鼠标与滚轮',
  alphanumeric: '字母与数字',
  function: '功能键',
  numpad: '数字小键盘',
  navigation: '导航与常用键',
  modifiers: '修饰键',
  punctuation: '标点与符号',
  media: '多媒体与浏览器键',
};

const MODE_HINTS = {
  normal: '按一次跑一遍就结束；抬起不做任何事。最常用。',
  pause_resume: '第一次按下启动；运行时再按暂停，暂停后再按继续。',
  hold_pause: '第一次松开时开始执行；运行期间按住暂停，松开继续。',
  stop_restart: '每次按下都先终止旧实例、等它退出，再从第一帧重新开始。',
  parallel_trigger: '每次按下都新开一份实例，多份同时跑。',
  release_stop: '按下开始、抬起立刻终止（按住运行、松手即停）。',
  release_pause: '按下开始、抬起暂停并保留进度，再按从断点继续。',
};

function syncBindModeHint() {
  const hint = q('#bindModeHint');
  if (!hint) return;
  const select = q('#bindMode');
  hint.textContent = isWheelTrigger(q('#bindTrigger')?.value)
    ? '滚轮只产生一次触发，可使用不依赖松键的模式。'
    : MODE_HINTS[select ? select.value : 'normal'] || '';
}

function isWheelTrigger(trigger) {
  return ['mouse_wheel_up', 'mouse_wheel_down'].includes(String(trigger ?? '').trim().toLowerCase());
}

function formatTriggerLabel(trigger) {
  const raw = String(trigger ?? '').trim();
  if (!raw) return '未设置';
  return raw
    .split('+')
    .map((part) => {
      const name = part.trim();
      if (!name) return '';
      const lower = name.toLowerCase();
      if (Object.hasOwn(TRIGGER_KEY_LABELS, lower)) return tr(TRIGGER_KEY_LABELS[lower]);
      if (/^f([1-9]|1[0-9]|2[0-4])$/.test(lower)) return lower.toUpperCase();
      if (/^num[0-9]$/.test(lower)) return tr('小键盘 {key}', { key: lower.at(-1) });
      if (name.length === 1) return name.toUpperCase();
      return name;
    })
    .filter(Boolean)
    .join(' + ');
}

function syncTriggerControls() {
  const trigger = q('#bindTrigger')?.value.trim().toLowerCase();
  const picker = q('#bindTriggerPicker');
  if (picker) {
    picker.value = trigger || '';
    if (picker.selectedIndex === -1) picker.value = '';
  }
  const modeSelect = q('#bindMode');
  if (modeSelect) {
    const wheel = isWheelTrigger(trigger);
    for (const option of modeSelect.options) {
      option.disabled = wheel && RELEASE_PRESS_MODES.includes(option.value);
    }
    if (wheel && RELEASE_PRESS_MODES.includes(modeSelect.value)) modeSelect.value = 'normal';
  }
  syncBindModeHint();
}

function bindTriggerControls() {
  const input = q('#bindTrigger');
  const picker = q('#bindTriggerPicker');
  const capture = q('#btnCaptureKey');
  const status = q('#bindCaptureStatus');
  if (!input || !picker || !capture || !status) return;
  let keys = [];
  let capturing = false;

  function renderPicker() {
    const placeholder = new Option(tr('从列表选择触发键'), '');
    placeholder.disabled = true;
    const groups = Object.entries(TRIGGER_GROUP_LABELS).map(([id, label]) => {
      const group = document.createElement('optgroup');
      group.label = tr(label);
      for (const { key, reserved } of keys.filter(item => item.group === id)) {
        const name = formatTriggerLabel(key);
        const option = new Option(reserved ? tr('{key}（全局控制键）', { key: name }) : name, key);
        option.disabled = reserved;
        group.append(option);
      }
      return group;
    });
    picker.replaceChildren(placeholder, ...groups);
    picker.disabled = capturing || !keys.length;
    syncTriggerControls();
  }

  input.addEventListener('input', () => {
    if (!capturing) status.textContent = '';
    syncTriggerControls();
  });
  picker.addEventListener('change', () => {
    if (picker.value) input.value = picker.value;
    status.textContent = '';
    syncTriggerControls();
  });
  async function loadPicker() {
    try {
      const data = await apiCall('binding_trigger_catalog');
      keys = data.keys || [];
      renderPicker();
    } catch (error) {
      if (!capturing) status.textContent = error.message;
    }
  }
  void loadPicker();
  q('.tab-btn[data-tab="macro"]')?.addEventListener('click', loadPicker);
  onLanguageChange(renderPicker);

  function captureLocal(event, device, code, location = 0) {
    if (!capturing || !event.isTrusted) return;
    event.preventDefault();
    event.stopPropagation();
    void apiCall('capture_binding_from_webview', device, code, location).catch(() => {});
  }

  document.addEventListener('keydown', event => {
    if (!event.repeat && event.keyCode) captureLocal(event, 'keyboard', event.keyCode, event.location);
  }, true);
  document.addEventListener('pointerdown', event => {
    // Win32 and PointerEvent number the middle and right buttons differently.
    const code = [0, 2, 1, 3, 4][event.button];
    if (event.pointerType === 'mouse' && code !== undefined) captureLocal(event, 'mouse', code);
  }, true);
  document.addEventListener('wheel', event => {
    if (event.deltaY) captureLocal(event, 'mouse', event.deltaY < 0 ? 5 : 6);
  }, { capture: true, passive: false });

  capture.addEventListener('click', async () => {
    if (capturing) return;
    capturing = true;
    capture.disabled = input.readOnly = picker.disabled = true;
    capture.textContent = '采集中…';
    status.textContent = '请在 8 秒内按下键盘或鼠标键，也可以滚动滚轮。按 Esc 取消。';
    try {
      const result = await apiCall('capture_next_binding', 8);
      if (result.key) {
        input.value = result.key;
        status.textContent = tr('已采集 {key}', { key: formatTriggerLabel(result.key) });
      } else {
        status.textContent = result.timed_out ? '采集超时，未捕获输入' : '已取消采集';
      }
      syncTriggerControls();
    } catch (error) {
      status.textContent = error.message;
    } finally {
      capturing = false;
      capture.disabled = input.readOnly = false;
      picker.disabled = !keys.length;
      capture.textContent = '采集';
    }
  });
}

function parseNumber(text, fallback = 0) {
  const n = Number(text);
  return Number.isFinite(n) ? n : fallback;
}

function syncRuntimeProfileUI() {
  q('#macroSpeedFactor').value = String(state.runtimeProfile.speed_factor ?? 1);
  q('#macroRandomMin').value = String(state.runtimeProfile.random_min_ms ?? 0);
  q('#macroRandomMax').value = String(state.runtimeProfile.random_max_ms ?? 0);

  const rndBtn = q('#btnMacroRandomToggle');
  if (rndBtn) {
    rndBtn.textContent = `随机延迟：${state.runtimeProfile.random_enabled ? '开' : '关'}`;
    rndBtn.classList.toggle('is-active', Boolean(state.runtimeProfile.random_enabled));
  }

  const lowCpuBtn = q('#btnLowCpuModeToggle');
  if (lowCpuBtn) {
    lowCpuBtn.textContent = `CPU 低占用：${state.runtimeProfile.low_cpu_enabled ? '开' : '关'}`;
    lowCpuBtn.classList.toggle('is-active', Boolean(state.runtimeProfile.low_cpu_enabled));
  }

  const timePeriodBtn = q('#btnTimePeriodToggle');
  if (timePeriodBtn) {
    timePeriodBtn.textContent = `计时器 1ms：${state.runtimeProfile.low_cpu_time_period ? '开' : '关'}`;
    timePeriodBtn.classList.toggle('is-active', Boolean(state.runtimeProfile.low_cpu_time_period));
    timePeriodBtn.style.display = state.runtimeProfile.low_cpu_enabled ? '' : 'none';
  }
}

export async function refreshMacroRuntimeProfile() {
  const data = await apiCall('get_macro_runtime_profile');
  state.runtimeProfile = {
    speed_factor: data.speed_factor,
    random_enabled: data.random_enabled,
    random_min_ms: data.random_min_ms,
    random_max_ms: data.random_max_ms,
    low_cpu_enabled: Boolean(data.low_cpu_enabled),
    low_cpu_time_period: Boolean(data.low_cpu_time_period),
  };
  syncRuntimeProfileUI();
}

async function applyMacroRuntimeProfile() {
  const payload = {
    speed_factor: parseNumber(q('#macroSpeedFactor').value, 1),
    random_enabled: Boolean(state.runtimeProfile.random_enabled),
    random_min_ms: parseNumber(q('#macroRandomMin').value, 0),
    random_max_ms: parseNumber(q('#macroRandomMax').value, 0),
    low_cpu_enabled: Boolean(state.runtimeProfile.low_cpu_enabled),
    low_cpu_time_period: Boolean(state.runtimeProfile.low_cpu_time_period),
  };
  const ret = await apiCall('update_macro_runtime_profile', payload);
  state.runtimeProfile = {
    speed_factor: ret.speed_factor,
    random_enabled: ret.random_enabled,
    random_min_ms: ret.random_min_ms,
    random_max_ms: ret.random_max_ms,
    low_cpu_enabled: Boolean(ret.low_cpu_enabled),
    low_cpu_time_period: Boolean(ret.low_cpu_time_period),
  };
  syncRuntimeProfileUI();
  showToast('执行参数已应用');
}

const macroAbsPathCache = new Map();

function rememberMacroAbsPath(relPath, absPath) {
  const rel = String(relPath || '').trim();
  const abs = String(absPath || '').trim();
  if (rel && abs) macroAbsPathCache.set(rel, abs);
}

function deriveMacroAbsPath(relPath) {
  const rel = String(relPath || '').trim();
  if (!rel) return '';
  if (macroAbsPathCache.has(rel)) return macroAbsPathCache.get(rel);
  const found = (state.macros || []).find((m) => m.path === rel);
  if (found && found.abs_path) return String(found.abs_path);
  const base = String(state.macrosDir || '').trim();
  if (!base) return '';
  const sep = base.includes('\\') ? '\\' : '/';
  const cleanBase = base.replace(/[\\/]+$/, '');
  const normRel = rel.replace(/\\/g, '/');
  if (normRel === '宏') return cleanBase;
  if (normRel.startsWith('宏/')) {
    const suffix = normRel.slice(2).split('/').filter(Boolean).join(sep);
    return suffix ? `${cleanBase}${sep}${suffix}` : cleanBase;
  }
  return '';
}

export function syncSelectedMacroDisplay(relPath, preferredAbs = '') {
  const cleanRel = String(relPath || '').trim();
  const absPath = cleanRel ? (String(preferredAbs || '').trim() || deriveMacroAbsPath(cleanRel)) : '';
  if (cleanRel && absPath) rememberMacroAbsPath(cleanRel, absPath);
  const fullText = absPath || cleanRel;
  const dualTip = absPath && absPath !== cleanRel ? `${cleanRel}\n${absPath}` : cleanRel;

  const relInput = q('#selectedMacroPath');
  if (relInput) {
    relInput.value = cleanRel;
    relInput.title = fullText;
  }

  const fullInput = q('#selectedMacroFullPath');
  if (fullInput) {
    fullInput.value = fullText;
    fullInput.title = fullText;
  }

  const copyBtn = q('#btnCopyMacroPath');
  if (copyBtn) copyBtn.disabled = !cleanRel;

  const revealBtn = q('#btnRevealMacroFile');
  if (revealBtn) revealBtn.disabled = !cleanRel;
  for (const deleteBtn of document.querySelectorAll('#btnDeleteMacro, #btnEditorDeleteMacro')) {
    deleteBtn.disabled = !cleanRel || deletingMacro;
  }

  const editorRelBadge = q('#editorMacroRelBadge');
  if (editorRelBadge) {
    const showRelBadge = Boolean(cleanRel && absPath && absPath !== cleanRel);
    editorRelBadge.hidden = !showRelBadge;
    editorRelBadge.textContent = showRelBadge ? cleanRel : '';
    editorRelBadge.title = showRelBadge ? `项目内相对路径：${cleanRel}` : '';
  }

  const editorFullInput = q('#editorMacroFullPath');
  if (editorFullInput) {
    editorFullInput.value = fullText;
    editorFullInput.title = fullText;
  }

  const editorCopyBtn = q('#btnCopyEditorMacroPath');
  if (editorCopyBtn) editorCopyBtn.disabled = !cleanRel;

  const editorRevealBtn = q('#btnRevealEditorMacroFile');
  if (editorRevealBtn) editorRevealBtn.disabled = !cleanRel;

  const editorFileName = q('#editorActiveFileName');
  if (editorFileName) editorFileName.textContent = cleanRel || '未选择宏文件';

  const editorFilePill = q('#editorActiveFilePill');
  if (editorFilePill) editorFilePill.title = dualTip || '当前未选择宏文件';
}

state.syncSelectedMacroDisplay = syncSelectedMacroDisplay;
state.resolveMacroAbsPath = deriveMacroAbsPath;

export function renderMacroList() {
  const list = q('#macroList');
  renderMacroTreeList({
    container: list,
    tree: state.macroTree,
    viewId: 'macro',
    selectedPath: state.selectedMacro,
    openedPath: null,
    onSelect: (path, absPath) => {
      state.selectedMacro = path;
      syncSelectedMacroDisplay(path, absPath);
      const simplifyInput = q('#simplifyInput');
      if (simplifyInput) simplifyInput.value = path;
      renderMacroList();
      if (state.onSelectMacroForEditor) {
        state.onSelectMacroForEditor(path).catch((err) => showToast(err.message));
      }
    },
  });
}

export async function refreshMacros() {
  const keyword = q('#macroFilter')?.value.trim() || '';
  let loaded = false;
  try {
    const data = await apiCall('list_macro_tree', keyword);
    state.macros = data.items || [];
    state.macrosDir = String(data.macros_dir || '');
    state.macroTree = data.tree || { name: '宏', path: '宏', folders: [], files: [] };
    if (!keyword) macroAbsPathCache.clear();
    for (const item of state.macros) {
      rememberMacroAbsPath(item.path, item.abs_path);
    }
    loaded = true;
  } catch (err) {
    state.macros = [];
    state.macroTree = { name: '宏', path: '宏', folders: [], files: [] };
  }

  const openDirTitle = state.macrosDir ? `打开宏根目录：${state.macrosDir}` : '打开宏文件根目录';
  const openDirBtn = q('#btnOpenMacrosDir');
  if (openDirBtn) openDirBtn.title = openDirTitle;
  const editorOpenDirBtn = q('#btnEditorOpenMacrosDir');
  if (editorOpenDirBtn) editorOpenDirBtn.title = openDirTitle;

  const countBadge = q('#macroCountBadge');
  if (countBadge) countBadge.textContent = String(state.macros.length);

  if (loaded && !keyword && state.selectedMacro && !state.macros.some((m) => m.path === state.selectedMacro)) {
    state.selectedMacro = null;
    syncSelectedMacroDisplay('');
  } else {
    syncSelectedMacroDisplay(state.selectedMacro || '');
  }

  renderMacroList();

  const { renderEditorMacroBrowser } = await import('./editor/index.js');
  const { renderRecordMacroBrowser } = await import('./recorder.js');
  renderEditorMacroBrowser();
  renderRecordMacroBrowser();
}

const bindingRows = new Map();
let bindingRefreshId = 0;
let appliedBindingRefreshId = 0;

function bindingMacroPaths(row) {
  if (Array.isArray(row.macro_paths) && row.macro_paths.length) return row.macro_paths;
  return row.macro_path ? [row.macro_path] : [];
}

function bindingMacroAbsPaths(row, paths) {
  const raw = Array.isArray(row.macro_abs_paths) && row.macro_abs_paths.length
    ? row.macro_abs_paths
    : (row.macro_abs_path ? [row.macro_abs_path] : []);
  return paths.map((rel, idx) => String(raw[idx] || '').trim() || deriveMacroAbsPath(rel) || rel);
}

function bindingMacroExists(row, len) {
  if (Array.isArray(row.macro_exists) && row.macro_exists.length >= len) {
    return row.macro_exists.slice(0, len).map(Boolean);
  }
  return Array.from({ length: len }, () => true);
}

export async function copyMacroPathValue(pathText, label = '文件路径') {
  const ok = await copyTextToClipboard(pathText);
  if (ok) {
    showToast(`已复制${label}：${pathText}`);
  } else {
    showToast('复制失败，请手动选中文本框复制');
  }
}

export async function revealMacroInExplorer(relPath) {
  try {
    await apiCall('reveal_macro_file', relPath || '');
  } catch (err) {
    showToast(err.message);
  }
}

function openBindingPathsDialog(row) {
  const paths = bindingMacroPaths(row);
  if (!paths.length) {
    showToast('该绑定暂无关联的宏文件');
    return;
  }
  const absPaths = bindingMacroAbsPaths(row, paths);
  const existsList = bindingMacroExists(row, paths.length);
  const keyLabel = formatTriggerLabel(row.trigger);

  openCustomDialog({
    title: `宏文件路径 · ${keyLabel}`,
    description: paths.length > 1
      ? `该触发键共绑定了 ${paths.length} 个宏文件，按顺序执行。`
      : '可查看或复制宏文件的相对路径与完整磁盘路径，或在资源管理器中定位。',
    wide: true,
    renderBody: (body) => {
      const list = document.createElement('div');
      list.className = 'macro-paths-list';

      paths.forEach((relPath, idx) => {
        const absPath = absPaths[idx] || relPath;
        const exists = existsList[idx] !== false;
        const { name } = splitMacroPath(relPath);

        const card = document.createElement('div');
        card.className = 'macro-paths-item';

        const head = document.createElement('div');
        head.className = 'macro-paths-item-head';
        const nameEl = document.createElement('span');
        nameEl.className = 'macro-paths-item-name';
        nameEl.textContent = paths.length > 1 ? `${idx + 1}. ${name}` : name;
        head.appendChild(nameEl);
        if (!exists) {
          const miss = document.createElement('span');
          miss.className = 'macro-paths-missing';
          miss.textContent = '文件不存在';
          head.appendChild(miss);
        }
        card.appendChild(head);

        const makeRow = (tagText, valueText, allowReveal) => {
          const r = document.createElement('div');
          r.className = 'macro-paths-row';

          const tag = document.createElement('span');
          tag.className = 'macro-paths-row-tag';
          tag.textContent = tagText;

          const input = document.createElement('input');
          input.type = 'text';
          input.readOnly = true;
          input.className = 'macro-paths-value';
          input.value = valueText;
          input.title = valueText;
          input.setAttribute('aria-label', `${name} ${tagText}`);

          const btnCopy = document.createElement('button');
          btnCopy.type = 'button';
          btnCopy.className = 'mini-btn';
          btnCopy.textContent = '复制';
          btnCopy.addEventListener('click', () => {
            copyMacroPathValue(valueText, tagText);
          });

          r.append(tag, input, btnCopy);

          if (allowReveal) {
            const btnReveal = document.createElement('button');
            btnReveal.type = 'button';
            btnReveal.className = 'mini-btn';
            btnReveal.textContent = '定位';
            btnReveal.disabled = !exists;
            btnReveal.title = exists ? '在资源管理器中定位该文件' : '目标宏文件不存在';
            btnReveal.addEventListener('click', () => {
              revealMacroInExplorer(relPath);
            });
            r.appendChild(btnReveal);
          }
          return r;
        };

        card.append(
          makeRow('相对路径', relPath, false),
          makeRow('完整路径', absPath, true),
        );
        list.appendChild(card);
      });

      body.appendChild(list);
    },
  });
}

function bindingStatusInfo(row) {
  const paused = Number(row.paused_count || 0);
  const running = Number(row.live_count || 0) - paused;
  if (running > 0 && paused > 0) return { text: `运行 ${running} · 暂停 ${paused}`, tone: 'running' };
  if (paused > 0) return { text: `已暂停 ${paused}`, tone: 'paused' };
  if (running > 0) return { text: `运行中 ${running}`, tone: 'running' };
  if (Number(row.stopping_count || 0) > 0) return { text: '停止中', tone: 'paused' };
  return { text: '空闲', tone: 'idle' };
}

function splitMacroPath(path) {
  const clean = String(path || '').trim();
  const idx = clean.lastIndexOf('/');
  if (idx < 0) return { dir: '', name: clean || '未指定宏' };
  return { dir: clean.slice(0, idx), name: clean.slice(idx + 1) };
}

function updateBindingSelection() {
  for (const [trigger, { element }] of bindingRows) {
    element.classList.toggle('selected', trigger === state.selectedBindingTrigger);
  }
}

async function refreshSchemeTabsQuietly() {
  try {
    const mod = await import('./macro-schemes.js');
    await mod.refreshSchemes();
  } catch (err) {
    console.warn('刷新方案标签失败：', err);
  }
}

async function deleteSelectedMacro() {
  const path = state.selectedMacro;
  const saveButton = q('#btnSaveEditor');
  if (!path || deletingMacro) return;
  if (saveButton?.disabled) return showToast('请等待当前宏保存完成');

  deletingMacro = true;
  if (saveButton) saveButton.disabled = true;
  syncSelectedMacroDisplay(path);
  try {
    const confirmed = await openConfirmDialog({
      title: '删除宏文件',
      description: `确认永久删除「${path}」？删除后不可恢复。`,
      confirmText: '立即删除',
      danger: true,
    });
    if (!confirmed) return;

    const { resetEditorActions } = await import('./editor/index.js');
    const result = await apiCall('delete_macro', path);
    if (state.selectedMacro === path) {
      state.selectedMacro = null;
      syncSelectedMacroDisplay('');
      resetEditorActions();
    }
    const simplifyInput = q('#simplifyInput');
    if (simplifyInput?.value === path) simplifyInput.value = '';
    showToast(result.warning || '已删除宏文件');
    await Promise.all([refreshMacros(), refreshBindings(), refreshSchemeTabsQuietly()]);
  } catch (error) {
    showToast(error.message);
  } finally {
    deletingMacro = false;
    if (saveButton) saveButton.disabled = false;
    syncSelectedMacroDisplay(state.selectedMacro || '');
  }
}

export function clearBindingSelection() {
  state.selectedBindingTrigger = null;
  updateBindingSelection();
}

function applyBindingToForm(row) {
  const macroPaths = bindingMacroPaths(row);
  const absPaths = bindingMacroAbsPaths(row, macroPaths);
  const firstMacro = macroPaths[0] || '';

  state.selectedMacro = firstMacro || null;
  syncSelectedMacroDisplay(firstMacro, absPaths[0] || '');

  const triggerInput = q('#bindTrigger');
  if (triggerInput) triggerInput.value = row.trigger || '';
  const repeatInput = q('#bindRepeat');
  if (repeatInput) repeatInput.value = String(row.repeat || 1);
  const modeSelect = q('#bindMode');
  if (modeSelect) {
    const mode = String(row.running_press_mode || 'normal');
    modeSelect.value = VALID_PRESS_MODES.includes(mode) ? mode : 'normal';
  }
  syncTriggerControls();

  state.selectedBindingTrigger = row.trigger || null;
  syncBindModeHint();
  renderMacroList();
  updateBindingSelection();

  const extra = macroPaths.length > 1 ? `（此键绑定了 ${macroPaths.length} 个宏）` : '';
  showToast(`已载入绑定：${formatTriggerLabel(row.trigger)}${extra}`);
}

function createBindingRow(initialRow) {
  let row = initialRow;
  const trigger = row.trigger;
  let saving = false;

  const li = document.createElement('li');
  li.classList.add('binding-row');
  li.dataset.trigger = trigger;

  const left = document.createElement('div');
  left.className = 'binding-left';

  const keycap = document.createElement('kbd');
  keycap.className = 'bind-keycap';

  const macroWrap = document.createElement('div');
  macroWrap.className = 'bind-macro-info';
  const macroName = document.createElement('div');
  macroName.className = 'bind-macro-name';
  const macroSub = document.createElement('div');
  macroSub.className = 'bind-macro-sub';
  macroWrap.append(macroName, macroSub);

  const metaWrap = document.createElement('div');
  metaWrap.className = 'bind-meta-chips';
  const repeatChip = document.createElement('span');
  repeatChip.className = 'bind-chip bind-repeat-chip';
  const statusChip = document.createElement('span');
  statusChip.className = 'bind-chip bind-status-chip';
  metaWrap.append(repeatChip, statusChip);

  left.append(keycap, macroWrap, metaWrap);

  const actions = document.createElement('div');
  actions.className = 'inline-actions binding-actions';

  const modeSelect = document.createElement('select');
  modeSelect.className = 'binding-mode-select';
  modeSelect.setAttribute('aria-label', `${formatTriggerLabel(trigger)}的触发模式`);
  for (const [value, label] of Object.entries(PRESS_MODE_LABELS)) {
    const opt = document.createElement('option');
    opt.value = value;
    opt.textContent = label;
    opt.disabled = isWheelTrigger(trigger) && RELEASE_PRESS_MODES.includes(value);
    modeSelect.appendChild(opt);
  }
  modeSelect.addEventListener('click', (e) => e.stopPropagation());
  modeSelect.addEventListener('change', async (e) => {
    e.stopPropagation();
    const nextMode = modeSelect.value;
    saving = true;
    modeSelect.disabled = true;
    try {
      const ret = await apiCall('update_binding_runtime', trigger, Number(row.repeat || 1), nextMode);
      const mode = ret.running_press_mode;
      appliedBindingRefreshId = ++bindingRefreshId;
      update({ ...row, running_press_mode: mode });
      showToast(`已保存：${formatTriggerLabel(trigger)} → ${PRESS_MODE_LABELS[mode]}`);
      if (li.isConnected && state.selectedBindingTrigger === trigger) {
        const formSelect = q('#bindMode');
        if (formSelect) formSelect.value = mode;
        syncBindModeHint();
      }
    } catch (err) {
      showToast(err.message);
    } finally {
      saving = false;
      modeSelect.disabled = false;
      update(row);
      await refreshBindings().catch(() => {});
      refreshSchemeTabsQuietly();
    }
  });

  const btnPath = document.createElement('button');
  btnPath.type = 'button';
  btnPath.className = 'mini-btn';
  btnPath.textContent = '路径';
  btnPath.title = '查看该绑定关联的宏文件路径';
  btnPath.addEventListener('click', (e) => {
    e.stopPropagation();
    openBindingPathsDialog(row);
  });

  const btnRun = document.createElement('button');
  btnRun.type = 'button';
  btnRun.className = 'mini-btn';
  btnRun.textContent = '试跑';
  btnRun.title = '立即试跑一次';
  btnRun.addEventListener('click', async (e) => {
    e.stopPropagation();
    await runBindingOnce(trigger);
  });

  const btnUnbind = document.createElement('button');
  btnUnbind.type = 'button';
  btnUnbind.className = 'mini-btn danger';
  btnUnbind.textContent = '解绑';
  btnUnbind.addEventListener('click', async (e) => {
    e.stopPropagation();
    await apiCall('unbind_macro', trigger);
    showToast(`已解绑：${formatTriggerLabel(trigger)}`);
    if (state.selectedBindingTrigger === trigger) state.selectedBindingTrigger = null;
    await refreshBindings();
    refreshSchemeTabsQuietly();
  });

  actions.append(modeSelect, btnPath, btnRun, btnUnbind);
  li.addEventListener('click', () => applyBindingToForm(row));
  li.append(left, actions);

  function update(nextRow) {
    row = nextRow;
    const mode = VALID_PRESS_MODES.includes(row.running_press_mode) ? row.running_press_mode : 'normal';
    const paths = bindingMacroPaths(row);
    const absPaths = bindingMacroAbsPaths(row, paths);
    const existsList = bindingMacroExists(row, paths.length);
    const primary = splitMacroPath(paths[0]);
    const extraCount = paths.length > 1 ? ` (+${paths.length - 1})` : '';

    paths.forEach((rel, idx) => rememberMacroAbsPath(rel, absPaths[idx]));

    const keyLabel = formatTriggerLabel(trigger);
    if (keycap.textContent !== keyLabel) keycap.textContent = keyLabel;
    const titleStr = primary.name + extraCount;
    if (macroName.textContent !== titleStr) macroName.textContent = titleStr;
    const subStr = paths.length > 1
      ? `${paths[0]} 等 ${paths.length} 个文件`
      : (paths[0] || '未指定宏');
    if (macroSub.textContent !== subStr) macroSub.textContent = subStr;

    const pathLines = paths.map((rel, idx) => {
      const missingTag = existsList[idx] === false ? '（文件不存在）' : '';
      const abs = absPaths[idx];
      return abs && abs !== rel ? `${rel}${missingTag}\n${abs}` : `${rel}${missingTag}`;
    });
    const pathTip = pathLines.join('\n\n');
    const rowTip = pathTip ? `${pathTip}\n\n点击载入下方表单` : '点击把该绑定载入下方表单';
    if (macroWrap.title !== pathTip) macroWrap.title = pathTip;
    if (li.title !== rowTip) li.title = rowTip;

    const repeatStr = `×${row.repeat || 1}`;
    if (repeatChip.textContent !== repeatStr) repeatChip.textContent = repeatStr;

    const st = bindingStatusInfo(row);
    if (statusChip.textContent !== st.text) statusChip.textContent = st.text;
    statusChip.dataset.tone = st.tone;

    li.classList.toggle('running', Number(row.live_count || 0) > Number(row.paused_count || 0));
    if (!saving && modeSelect.value !== mode) modeSelect.value = mode;
    modeSelect.title = MODE_HINTS[mode];
  }

  return { element: li, update };
}

export async function refreshBindings() {
  const requestId = ++bindingRefreshId;
  const data = await apiCall('list_bindings');
  if (requestId < appliedBindingRefreshId) return;
  appliedBindingRefreshId = requestId;
  const items = data.items || [];

  const countBadge = q('#bindingCountBadge');
  if (countBadge) countBadge.textContent = String(items.length);

  const triggers = new Set(items.map((row) => row.trigger));
  const list = q('#bindingList');
  for (const [trigger, view] of bindingRows) {
    if (!triggers.has(trigger)) {
      view.element.remove();
      bindingRows.delete(trigger);
    }
  }
  if (!triggers.has(state.selectedBindingTrigger)) state.selectedBindingTrigger = null;

  if (!items.length) {
    if (!list.firstElementChild) {
      const empty = document.createElement('li');
      empty.className = 'binding-empty';
      empty.textContent = '当前方案暂无绑定：在左侧选宏，再在下方填触发键并点击「绑定当前宏」';
      list.appendChild(empty);
    }
    return;
  }

  list.querySelector('.binding-empty')?.remove();
  let nextElement = list.firstElementChild;
  for (const row of items) {
    let view = bindingRows.get(row.trigger);
    if (!view) {
      view = createBindingRow(row);
      bindingRows.set(row.trigger, view);
    }
    view.update(row);
    if (view.element !== nextElement) list.insertBefore(view.element, nextElement);
    nextElement = view.element.nextElementSibling;
  }
  updateBindingSelection();
}

async function runBindingOnce(trigger) {
  try {
    await apiCall('trigger_macro', trigger);
    showToast(`已开始试跑：${formatTriggerLabel(trigger)}`);
    await refreshBindings();
  } catch (err) {
    showToast(err.message);
  }
}

export function bindMacroActions() {
  state.syncSelectedMacroDisplay = syncSelectedMacroDisplay;
  bindTriggerControls();

  q('#btnOpenMacrosDir')?.addEventListener('click', () => {
    revealMacroInExplorer('');
  });

  q('#btnRefreshMacros')?.addEventListener('click', () => {
    refreshMacros()
      .then(() => showToast('宏列表已刷新'))
      .catch((err) => showToast(err.message));
  });

  q('#btnCopyMacroPath')?.addEventListener('click', () => {
    const target = q('#selectedMacroFullPath')?.value.trim() || q('#selectedMacroPath')?.value.trim() || '';
    if (!target) {
      showToast('请先选择一个宏文件');
      return;
    }
    copyMacroPathValue(target, '文件路径');
  });

  q('#btnRevealMacroFile')?.addEventListener('click', () => {
    const rel = state.selectedMacro || q('#selectedMacroPath')?.value.trim() || '';
    if (!rel) {
      showToast('请先选择一个宏文件');
      return;
    }
    revealMacroInExplorer(rel);
  });

  q('#macroFilter')?.addEventListener('input', () => {
    refreshMacros().catch((err) => showToast(err.message));
  });

  q('#btnGoEditSelectedMacro')?.addEventListener('click', async () => {
    if (!state.selectedMacro) {
      showToast('请先在左侧选择一个宏文件');
      return;
    }
    if (state.onSelectMacroForEditor) {
      await state.onSelectMacroForEditor(state.selectedMacro).catch((err) => showToast(err.message));
    }
    await state.switchTab?.('editor');
  });

  q('#btnMacroRandomToggle')?.addEventListener('click', () => {
    state.runtimeProfile.random_enabled = !state.runtimeProfile.random_enabled;
    syncRuntimeProfileUI();
  });

  q('#btnLowCpuModeToggle')?.addEventListener('click', () => {
    state.runtimeProfile.low_cpu_enabled = !state.runtimeProfile.low_cpu_enabled;
    syncRuntimeProfileUI();
  });

  q('#btnTimePeriodToggle')?.addEventListener('click', () => {
    state.runtimeProfile.low_cpu_time_period = !state.runtimeProfile.low_cpu_time_period;
    syncRuntimeProfileUI();
  });

  q('#btnApplyRuntimeProfile')?.addEventListener('click', () => {
    applyMacroRuntimeProfile().catch((err) => showToast(err.message));
  });

  q('#btnCreateMacro')?.addEventListener('click', async () => {
    const name = await openPromptDialog({
      title: '新建宏文件',
      description: '文件将创建在「宏/录制宏」目录下。',
      label: '文件名',
      value: '新建宏.json',
      confirmText: '创建',
    });
    if (!name) return;
    const res = await apiCall('create_macro', '宏/录制宏', name);
    rememberMacroAbsPath(res.path, res.abs_path);
    showToast(`已创建：${res.path}`);
    await refreshMacros();
  });

  q('#btnImportMacroText')?.addEventListener('click', () => {
    openImportMacroDialog({
      title: '导入现成宏 → 新建宏文件',
      note: '支持 X-Mouse (XMBC)、雷蛇 XML、罗技 Lua/XML/JSON 或 JSON 宏行；转换后会新建一个 .json 宏文件。',
      onRows: async ({ rows }) => {
        const stamp = new Date().toISOString().replace(/[-:]/g, '').replace('T', '_').slice(0, 15);
        const created = await apiCall('create_macro', '宏/导入宏', `导入_${stamp}.json`);
        await apiCall('save_macro', created.path, rows);
        state.selectedMacro = created.path;
        syncSelectedMacroDisplay(created.path, created.abs_path);
        await refreshMacros();
        await refreshBindings().catch(() => {});
        if (state.onSelectMacroForEditor) {
          await state.onSelectMacroForEditor(created.path).catch(() => {});
        }
        showToast(`已生成宏文件：${created.path}（${rows.length} 行）`);
      },
    });
  });

  q('#btnDeleteMacro')?.addEventListener('click', deleteSelectedMacro);
  q('#btnEditorDeleteMacro')?.addEventListener('click', deleteSelectedMacro);

  syncSelectedMacroDisplay(state.selectedMacro || '');

  q('#btnBindMacro')?.addEventListener('click', async () => {
    const macroPath = state.selectedMacro || q('#selectedMacroPath').value.trim();
    if (!macroPath) return showToast('请先选择宏文件');

    const trigger = q('#bindTrigger').value.trim();
    const repeat = parseNumber(q('#bindRepeat').value, 1);
    const mode = q('#bindMode').value;
    if (!trigger) return showToast('请输入触发键');

    const ret = await apiCall('bind_macro', trigger, macroPath, repeat, mode);
    if (ret.already_bound) {
      showToast(`已存在同名绑定：${trigger}`);
    } else if (ret.replaced_existing && !ret.multi_bind_enabled) {
      showToast(`已覆盖原绑定：${trigger}`);
    } else if (ret.append) {
      showToast(`已追加到触发键：${trigger}`);
    } else {
      showToast(`绑定成功：${trigger}`);
    }
    state.selectedBindingTrigger = String(trigger).trim().toLowerCase();
    await refreshBindings();
    refreshSchemeTabsQuietly();
  });

  q('#btnRunNow')?.addEventListener('click', async () => {
    const trigger = q('#bindTrigger').value.trim().toLowerCase();
    if (!trigger) return showToast('请先输入触发键');
    await runBindingOnce(trigger);
  });

  async function toggleListeners() {
    try {
      const ret = await apiCall('toggle_global_listeners');
      await refreshListenerButtonState();
      showToast(ret.running ? '正在启动全局监听' : '已请求关闭全局监听');
    } catch (err) {
      showToast(err.message);
    }
  }

  async function togglePause() {
    try {
      const ret = await apiCall('toggle_global_pause');
      showToast(ret.paused ? '全局暂停已开启' : '全局暂停已解除');
      await Promise.all([refreshSnapshot(), refreshListenerButtonState()]);
    } catch (err) {
      showToast(err.message);
    }
  }

  q('#btnStartListeners')?.addEventListener('click', toggleListeners);
  q('#btnGlobalPause')?.addEventListener('click', togglePause);
  q('#bindingListenBadge')?.addEventListener('click', (event) => {
    if (event.currentTarget.classList.contains('paused')) return togglePause();
    return toggleListeners();
  });

  q('#btnSniffInputs')?.addEventListener('click', async () => {
    showToast('请在 6 秒内按几下鼠标侧键', 5000);
    try {
      const ret = await apiCall('sniff_inputs', 6);
      const side = Number(ret.side_hits || 0);
      const mouseCount = Number(ret.mouse_count || 0);
      if (side > 0) {
        showToast(
          `检测到 ${side} 个侧键事件：${(ret.side_detail || []).join('、')}。`,
          9000,
        );
      } else if (mouseCount > 0) {
        showToast(
          `收到 ${mouseCount} 个鼠标事件，但无侧键事件。请检查鼠标驱动映射。`,
          9000,
        );
      } else {
        showToast('6 秒内未检测到鼠标事件', 8000);
      }
    } catch (err) {
      showToast(err.message);
    }
  });

  q('#bindMode')?.addEventListener('change', syncBindModeHint);
  syncBindModeHint();

  q('#btnStopAll')?.addEventListener('click', async () => {
    await apiCall('stop_all_macros');
    showToast('已停止全部宏');
    await refreshBindings();
  });

  q('#btnImportFolder')?.addEventListener('click', async () => {
    const pick = await apiCall('choose_import_folder');
    if (pick.canceled) return;
    const ret = await apiCall('import_macros_from_folder', pick.path);
    showToast(`已导入 ${ret.count} 个宏文件`);
    await refreshMacros();
  });
}
