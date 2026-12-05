import { apiCall, q, showToast, state } from './app-core.js';
import {
  bindLauncherPluginTools,
  cleanLogicValue,
  fetchLogicFrameStatus,
  getLogicFrameState,
  isLogicFramePending,
  pickLogicFrameFile,
  refreshLauncherPluginTools,
  saveLogicFrameValue,
} from './launcher-plugin-tools.js';

const FAVORITES_TARGET_ID = '__favorites__';
const LOGIC_FRAME_TARGET_ID = '__logic_frame__';
const LOGIC_FRAME_FIELD_ID = 'LogicalFps';

let inventory = null;
let pinned = new Set();
let pinnedRoot = null;
let visited = [];
let visitedRoot = null;
let busy = false;
let generation = 0;
let saveQueue = Promise.resolve();
let savePendingCount = 0;
let saveStatusTimer = null;
let activeHelpKey = '';
let helpRequestSeq = 0;
let renderedPluginId = '';
let renderedFieldKeys = [];
let renderedFavoriteKeys = [];
let refreshOverviewCallback = null;
let pendingExternalReload = null;
const helpImageCache = new Map();

const SVG_NS = 'http://www.w3.org/2000/svg';
const BOOL_VARIANTS = {
  '0': '1',
  '1': '0',
  false: 'true',
  true: 'false',
  off: 'on',
  on: 'off',
  no: 'yes',
  yes: 'no',
};

function pluginRoot() {
  return state.launcherOverview?.effective_plugins_dir || '';
}

function pinStorageRoot() {
  return inventory?.root ?? pluginRoot() ?? '';
}

function makePinId(pluginId, fieldId) {
  return JSON.stringify([pluginId, fieldId]);
}

function ensurePinnedLoaded(root = pinStorageRoot()) {
  if (pinnedRoot === root) return;
  pinnedRoot = root;
  pinned = readPinned(root);
}

function savePinned(root = pinStorageRoot()) {
  pinnedRoot = root;
  try {
    localStorage.setItem(`launcher.pins.${root}`, JSON.stringify([...pinned]));
  } catch { /* settings remain usable */ }
}

function readVisited(root) {
  try {
    const raw = JSON.parse(localStorage.getItem(`launcher.visited.${root}`) || '[]');
    return Array.isArray(raw) ? raw.filter((id) => typeof id === 'string' && id) : [];
  } catch {
    return [];
  }
}

function ensureVisitedLoaded(root = pinStorageRoot()) {
  if (visitedRoot === root) return;
  visitedRoot = root;
  visited = readVisited(root);
}

function saveVisited(root = pinStorageRoot()) {
  visitedRoot = root;
  try {
    localStorage.setItem(`launcher.visited.${root}`, JSON.stringify(visited));
  } catch { /* 内存中的收藏记录继续可用 */ }
}

function isPseudoTarget(id) {
  return !id || id === LOGIC_FRAME_TARGET_ID || id === FAVORITES_TARGET_ID;
}

function rememberVisited(pluginId) {
  if (isPseudoTarget(pluginId)) return false;
  if (!inventory?.plugins?.some((plugin) => plugin.id === pluginId)) return false;
  ensureVisitedLoaded();
  const index = visited.indexOf(pluginId);
  if (index === 0) return false;
  if (index > 0) visited.splice(index, 1);
  visited.unshift(pluginId);
  if (visited.length > 30) visited.length = 30;
  saveVisited();
  syncFavoritesOptionLabel();
  return true;
}

function forgetVisited(pluginId) {
  ensureVisitedLoaded();
  const next = visited.filter((id) => id !== pluginId);
  if (next.length === visited.length) return false;
  visited = next;
  saveVisited();
  syncFavoritesOptionLabel();
  return true;
}

function pruneVisited(plugins) {
  ensureVisitedLoaded();
  const ids = new Set((plugins || []).map((plugin) => plugin.id));
  const next = visited.filter((id) => ids.has(id));
  if (next.length === visited.length) return;
  visited = next;
  saveVisited();
}

function selectedPlugin() {
  const id = q('#launcherPluginSelect')?.value;
  if (!id || id === LOGIC_FRAME_TARGET_ID || id === FAVORITES_TARGET_ID) return null;
  return inventory?.plugins.find((plugin) => plugin.id === id) || null;
}

function isLogicFrameSelected() {
  return q('#launcherPluginSelect')?.value === LOGIC_FRAME_TARGET_ID;
}

function isFavoritesSelected() {
  return q('#launcherPluginSelect')?.value === FAVORITES_TARGET_ID;
}

function isManualPin(pluginId, field) {
  if (!field || field.kind === 'banner') return false;
  return pinned.has(makePinId(pluginId, field.id));
}

function fieldIsPinned(pluginId, field) {
  if (field.kind === 'banner') return false;
  return !!field.starred || isManualPin(pluginId, field);
}

function aggregateFields(plugin) {
  const dev = q('#launcherPluginDev')?.checked;
  const fields = (plugin.fields || []).filter((field) => !field.developer || dev);
  const priority = (field) => {
    if (field.kind === 'banner') return 0;
    return fieldIsPinned(plugin.id, field) ? 1 : 2;
  };
  return [...fields].sort((a, b) => priority(a) - priority(b));
}

function collectFavoriteGroups() {
  ensurePinnedLoaded();
  ensureVisitedLoaded();
  const plugins = inventory?.plugins || [];
  const byId = new Map(plugins.map((plugin) => [plugin.id, plugin]));
  const groups = [];
  const seen = new Set();

  const pushGroup = (plugin) => {
    if (!plugin || seen.has(plugin.id)) return;
    const fields = aggregateFields(plugin);
    if (fields.length === 0) return;
    seen.add(plugin.id);
    groups.push({ kind: 'plugin', plugin, fields });
  };

  for (const id of visited) pushGroup(byId.get(id));
  for (const plugin of plugins) {
    if (seen.has(plugin.id)) continue;
    if ((plugin.fields || []).some((field) => isManualPin(plugin.id, field))) pushGroup(plugin);
  }
  if (pinned.has(makePinId(LOGIC_FRAME_TARGET_ID, LOGIC_FRAME_FIELD_ID))) {
    groups.push({ kind: 'logic', logic: getLogicFrameState() });
  }
  return groups;
}

function visibleItemCount(fields) {
  return (fields || []).filter((field) => field.kind !== 'banner').length;
}

function favoritePluginCount(groups = collectFavoriteGroups()) {
  return groups.filter((group) => group.kind === 'plugin').length;
}

function countFavoriteItems(groups = collectFavoriteGroups()) {
  return groups.reduce((sum, group) => {
    if (group.kind === 'logic') return sum + 1;
    return sum + group.fields.filter((field) => field.kind !== 'banner').length;
  }, 0);
}

function favoritesOptionLabel(groups = collectFavoriteGroups()) {
  const total = favoritePluginCount(groups);
  const hasLogic = groups.some((group) => group.kind === 'logic');
  if (total === 0 && !hasLogic) return '收藏插件';
  return hasLogic
    ? `收藏插件（${total} 个插件 + 逻辑帧）`
    : `收藏插件（${total} 个插件）`;
}

function syncFavoritesOptionLabel(groups = collectFavoriteGroups()) {
  const select = q('#launcherPluginSelect');
  if (!select) return;
  const opt = [...select.options].find((item) => item.value === FAVORITES_TARGET_ID);
  if (opt) opt.textContent = favoritesOptionLabel(groups);
}

function logicOptionLabel(logic = getLogicFrameState()) {
  const fps = cleanLogicValue(logic?.value);
  if (fps) return `逻辑帧插件（${fps} FPS）`;
  if (logic?.path) return '逻辑帧插件（已关联）';
  return '逻辑帧插件（LogicFrame.ini）';
}

function syncLogicOptionLabel() {
  const select = q('#launcherPluginSelect');
  if (!select) return;
  const opt = [...select.options].find((item) => item.value === LOGIC_FRAME_TARGET_ID);
  if (opt) opt.textContent = logicOptionLabel();
}

function isLogicDirty() {
  const input = q('#logicFrameValue');
  if (!input) return false;
  return input.value !== (input.dataset.original ?? '');
}

function isBoolTruthy(value) {
  return ['1', 'true', 'on', 'yes'].includes(String(value || '').trim().toLowerCase());
}

function boolNextValue(original, checked) {
  const wasChecked = isBoolTruthy(original);
  if (checked === wasChecked) return original;
  return BOOL_VARIANTS[String(original || '').trim().toLowerCase()] || (checked ? '1' : '0');
}

function createSvgIcon(kind, filled = false) {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('width', '13');
  svg.setAttribute('height', '13');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('fill', filled ? 'currentColor' : 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '2');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');

  if (kind === 'info') {
    const circle = document.createElementNS(SVG_NS, 'circle');
    circle.setAttribute('cx', '12');
    circle.setAttribute('cy', '12');
    circle.setAttribute('r', '10');
    const line = document.createElementNS(SVG_NS, 'path');
    line.setAttribute('d', 'M12 16v-4');
    const dot = document.createElementNS(SVG_NS, 'path');
    dot.setAttribute('d', 'M12 8h.01');
    svg.append(circle, line, dot);
  } else {
    const star = document.createElementNS(SVG_NS, 'polygon');
    star.setAttribute(
      'points',
      '12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2',
    );
    svg.append(star);
  }
  return svg;
}

function renderPresets({ items = [], active = '' } = {}) {
  for (const selector of ['#launcherPluginPreset', '#launcherQuickPreset']) {
    const select = q(selector);
    if (!select) continue;
    select.replaceChildren(
      new Option('选择插件预设', ''),
      ...items.map(({ id, name }) => new Option(name, id)),
    );
    select.value = active || '';
  }
}

function readPinned(root) {
  try {
    return new Set(JSON.parse(localStorage.getItem(`launcher.pins.${root}`) || '[]'));
  } catch {
    return new Set();
  }
}

function setSaveState(text = '', tone = '', autoClearMs = 0) {
  clearTimeout(saveStatusTimer);
  const el = q('#launcherPluginSaveState');
  if (!el) return;
  el.textContent = text;
  el.className = 'plugins-save-state';
  if (tone) el.classList.add(`is-${tone}`);
  if (autoClearMs > 0 && text) {
    saveStatusTimer = setTimeout(() => {
      if (el.textContent === text) {
        el.textContent = '';
        el.className = 'plugins-save-state';
      }
    }, autoClearMs);
  }
}

function syncDirtyState() {
  if (isLogicFrameSelected()) {
    const dirty = isLogicDirty();
    q('#logicFrameValue')?.closest('.plugin-field-tile')?.classList.toggle('is-dirty', dirty);
    const saveBtn = q('#btnSavePluginValues');
    if (saveBtn) saveBtn.hidden = true;
    const statusEl = q('#launcherPluginSaveState');
    if (dirty) {
      setSaveState('1 项待保存', 'dirty');
    } else if (statusEl?.classList.contains('is-dirty')) {
      setSaveState('', '');
    }
    return dirty ? 1 : 0;
  }

  const controls = [...(q('#launcherPluginFields')?.querySelectorAll('[data-plugin-field]') || [])];
  let dirtyCount = 0;
  for (const input of controls) {
    const { kind, original } = input.dataset;
    const isDirty = kind === 'bool'
      ? input.checked !== isBoolTruthy(original)
      : input.value !== original;
    if (isDirty) dirtyCount++;
    input.closest('.plugin-field-tile')?.classList.toggle('is-dirty', isDirty);
  }
  const logicDirty = isFavoritesSelected() && isLogicDirty();
  if (isFavoritesSelected()) {
    q('#logicFrameValue')?.closest('.plugin-field-tile')?.classList.toggle('is-dirty', logicDirty);
  }
  const saveBtn = q('#btnSavePluginValues');
  if (saveBtn) {
    saveBtn.hidden = dirtyCount === 0;
    if (dirtyCount > 0) saveBtn.textContent = `保存改动 (${dirtyCount})`;
  }
  if (dirtyCount > 0) {
    setSaveState(`${dirtyCount} 项待保存`, 'dirty');
  } else if (logicDirty) {
    setSaveState('逻辑帧待保存', 'dirty');
  } else if (q('#launcherPluginSaveState')?.classList.contains('is-dirty')) {
    setSaveState('', '');
  }
  return dirtyCount + (logicDirty ? 1 : 0);
}

function optionControl(field, choices) {
  const input = document.createElement('select');
  if (!choices.some((option) => option.value === field.value)) {
    input.add(new Option(field.value || '未设置', field.value));
  }
  for (const { label, value } of choices) input.add(new Option(label, value));
  input.value = field.value;
  return input;
}

function closeHelpPopover() {
  const popover = q('#pluginHelpPopover');
  if (!popover || popover.hidden) return;
  popover.hidden = true;
  activeHelpKey = '';
  helpRequestSeq++;
}

function positionHelpPopover(popover, anchor) {
  const rect = anchor.getBoundingClientRect();
  const margin = 10;
  popover.style.left = `${margin}px`;
  popover.style.top = `${margin}px`;
  popover.hidden = false;
  const popRect = popover.getBoundingClientRect();
  const vw = window.innerWidth;
  const vh = window.innerHeight;

  let left = rect.left;
  if (left + popRect.width > vw - margin) {
    left = Math.max(margin, vw - popRect.width - margin);
  }
  let top = rect.bottom + 6;
  if (top + popRect.height > vh - margin) {
    top = Math.max(margin, rect.top - popRect.height - 6);
  }
  popover.style.left = `${Math.round(left)}px`;
  popover.style.top = `${Math.round(top)}px`;
}

function openTextHelpPopover(key, title, helpText, anchor) {
  const popover = q('#pluginHelpPopover');
  const titleEl = q('#pluginHelpPopoverTitle');
  const bodyEl = q('#pluginHelpPopoverBody');
  if (!popover || !titleEl || !bodyEl) return;

  if (!popover.hidden && activeHelpKey === key) {
    closeHelpPopover();
    return;
  }

  activeHelpKey = key;
  helpRequestSeq++;
  titleEl.textContent = title;
  const text = document.createElement('p');
  text.className = 'plugins-help-text';
  text.textContent = helpText;
  bodyEl.replaceChildren(text);
  positionHelpPopover(popover, anchor);
}

async function openHelpPopover(pluginId, field, anchor) {
  const popover = q('#pluginHelpPopover');
  const titleEl = q('#pluginHelpPopoverTitle');
  const bodyEl = q('#pluginHelpPopoverBody');
  if (!popover || !titleEl || !bodyEl) return;

  const key = `${pluginId}::${field.id}`;
  const hasImage = /\.(gif|png|jpe?g|webp)$/i.test(field.help);
  if (!hasImage) {
    openTextHelpPopover(key, field.name, field.help, anchor);
    return;
  }

  if (!popover.hidden && activeHelpKey === key) {
    closeHelpPopover();
    return;
  }

  activeHelpKey = key;
  const seq = ++helpRequestSeq;
  titleEl.textContent = field.name;

  const cached = helpImageCache.get(key);
  if (cached) {
    const img = document.createElement('img');
    img.src = cached;
    img.alt = field.name;
    bodyEl.replaceChildren(img);
    positionHelpPopover(popover, anchor);
    return;
  }

  const loading = document.createElement('p');
  loading.className = 'plugins-help-text';
  loading.textContent = '正在载入说明图片…';
  bodyEl.replaceChildren(loading);
  positionHelpPopover(popover, anchor);

  try {
    const { data } = await apiCall('launcher_plugin_action', 'help', { id: pluginId, field: field.id });
    if (seq !== helpRequestSeq || activeHelpKey !== key) return;
    if (!data?.image) {
      loading.textContent = field.help;
      positionHelpPopover(popover, anchor);
      return;
    }
    helpImageCache.set(key, data.image);
    const img = document.createElement('img');
    img.src = data.image;
    img.alt = field.name;
    img.addEventListener('load', () => {
      if (seq === helpRequestSeq && !popover.hidden) positionHelpPopover(popover, anchor);
    }, { once: true });
    bodyEl.replaceChildren(img);
    positionHelpPopover(popover, anchor);
  } catch (err) {
    if (seq !== helpRequestSeq || activeHelpKey !== key) return;
    loading.textContent = err.message;
    positionHelpPopover(popover, anchor);
  }
}

function applyControlValue(input, value) {
  const kind = input.dataset.kind;
  input.dataset.original = value;
  if (kind === 'bool') {
    const checked = isBoolTruthy(value);
    input.checked = checked;
    const labelEl = input.closest('.plugin-switch-wrap')?.querySelector('.plugin-switch-label');
    if (labelEl) labelEl.textContent = checked ? '开' : '关';
  } else {
    input.value = value;
  }
}

function queueFieldSave(pluginId, entries) {
  if (!entries.length) return;
  const reqGen = generation;
  savePendingCount++;
  setSaveState('正在保存…', 'saving');

  saveQueue = saveQueue.then(async () => {
    try {
      if (reqGen !== generation) return;
      const settings = {};
      for (const { fieldId, value } of entries) {
        settings[fieldId] = value;
      }
      try {
        const { data } = await apiCall('launcher_plugin_action', 'edit', { id: pluginId, settings });
        if (data) inventory = data;
        for (const { input, value, fieldId } of entries) {
          if (input && input.isConnected) {
            input.dataset.original = value;
            if (input.dataset.kind === 'bool') {
              const labelEl = input.closest('.plugin-switch-wrap')?.querySelector('.plugin-switch-label');
              if (labelEl) labelEl.textContent = input.checked ? '开' : '关';
            }
          }
          const modelField = inventory?.plugins
            ?.find((p) => p.id === pluginId)
            ?.fields?.find((f) => f.id === fieldId);
          if (modelField) modelField.value = value;
        }
        const remaining = syncDirtyState();
        if (remaining === 0) setSaveState('已保存', 'saved', 1600);
      } catch (err) {
        for (const { input } of entries) {
          if (input && input.isConnected) {
            applyControlValue(input, input.dataset.original);
          }
        }
        syncDirtyState();
        setSaveState('', '');
        showToast(err.message);
      }
    } finally {
      savePendingCount = Math.max(0, savePendingCount - 1);
      flushPendingExternalReload();
    }
  });
}

function createField(plugin, field) {
  if (field.kind === 'banner') {
    const banner = document.createElement('div');
    banner.className = 'plugin-field-banner';
    const badge = document.createElement('strong');
    badge.textContent = field.name;
    const text = document.createElement('span');
    text.textContent = field.value;
    banner.append(createSvgIcon('info'), badge, text);
    return banner;
  }

  const tile = document.createElement('div');
  tile.className = 'plugin-field-tile';
  tile.dataset.fieldId = field.id;
  tile.dataset.fieldName = field.name;

  const head = document.createElement('div');
  head.className = 'plugin-field-head';

  const title = document.createElement('span');
  title.className = 'plugin-field-title';
  title.textContent = field.name;
  title.title = field.name;

  const icons = document.createElement('div');
  icons.className = 'plugin-field-icons';

  if (field.help) {
    const helpBtn = document.createElement('button');
    helpBtn.type = 'button';
    helpBtn.className = 'plugin-field-icon-btn plugin-help-btn';
    helpBtn.setAttribute('aria-label', `查看说明：${field.name}`);
    helpBtn.title = /\.(gif|png|jpe?g|webp)$/i.test(field.help) ? '查看图示说明' : field.help;
    helpBtn.append(createSvgIcon('info'));
    helpBtn.addEventListener('click', (event) => {
      event.stopPropagation();
      void openHelpPopover(plugin.id, field, helpBtn);
    });
    icons.append(helpBtn);
  }

  const pinId = makePinId(plugin.id, field.id);
  const isPinned = pinned.has(pinId) || field.starred;
  const pinBtn = document.createElement('button');
  pinBtn.type = 'button';
  pinBtn.className = 'plugin-field-icon-btn plugin-pin-btn';
  if (isPinned) pinBtn.classList.add('is-pinned');
  pinBtn.setAttribute('aria-label', `置顶并收藏 ${field.name}`);
  pinBtn.setAttribute('aria-pressed', String(isPinned));
  pinBtn.title = field.starred ? '插件默认置顶项' : (isPinned ? '取消置顶与收藏' : '置顶并收藏此项');
  pinBtn.disabled = field.starred;
  pinBtn.append(createSvgIcon('star', isPinned));
  pinBtn.addEventListener('click', () => {
    ensurePinnedLoaded();
    if (pinned.has(pinId)) pinned.delete(pinId);
    else pinned.add(pinId);
    savePinned();
    syncFavoritesOptionLabel();

    const nowPinned = pinned.has(pinId);
    pinBtn.classList.toggle('is-pinned', nowPinned);
    pinBtn.setAttribute('aria-pressed', String(nowPinned));
    pinBtn.title = nowPinned ? '取消置顶与收藏' : '置顶并收藏此项';
    pinBtn.replaceChildren(createSvgIcon('star', nowPinned));

    if (isFavoritesSelected()) {
      renderFields({ preserveScroll: true });
      return;
    }

    const parent = tile.parentElement;
    if (!parent) return;
    const siblings = [...parent.children];
    const firstUnpinned = siblings.find(
      (item) =>
        item !== tile &&
        !item.classList.contains('plugin-field-banner') &&
        item.querySelector('.plugin-pin-btn')?.getAttribute('aria-pressed') === 'false',
    );
    parent.insertBefore(tile, nowPinned ? firstUnpinned || null : null);
  });
  icons.append(pinBtn);

  head.append(title, icons);

  const control = document.createElement('div');
  control.className = 'plugin-field-control';

  let input;
  if (field.kind === 'bool') {
    const checked = isBoolTruthy(field.value);
    const switchWrap = document.createElement('label');
    switchWrap.className = 'plugin-switch-wrap';

    const switchBox = document.createElement('span');
    switchBox.className = 'switch';
    input = document.createElement('input');
    input.type = 'checkbox';
    input.setAttribute('role', 'switch');
    input.setAttribute('aria-label', field.name);
    input.checked = checked;
    const slider = document.createElement('span');
    slider.className = 'switch-slider';
    slider.setAttribute('aria-hidden', 'true');
    switchBox.append(input, slider);

    const statusText = document.createElement('span');
    statusText.className = 'plugin-switch-label';
    statusText.textContent = checked ? '开' : '关';

    switchWrap.append(switchBox, statusText);
    control.append(switchWrap);

    input.addEventListener('change', () => {
      statusText.textContent = input.checked ? '开' : '关';
      const next = boolNextValue(input.dataset.original, input.checked);
      if (next !== input.dataset.original) {
        queueFieldSave(plugin.id, [{ fieldId: field.id, value: next, input }]);
      } else {
        syncDirtyState();
      }
    });
  } else if (field.kind === 'key') {
    input = optionControl(field, inventory.keys || []);
    input.setAttribute('aria-label', field.name);
    control.append(input);
    input.addEventListener('change', () => {
      if (input.value !== input.dataset.original) {
        queueFieldSave(plugin.id, [{ fieldId: field.id, value: input.value, input }]);
      } else {
        syncDirtyState();
      }
    });
  } else if ((field.kind === 'enum' || field.kind === 'gamepad') && field.options.length) {
    input = optionControl(field, field.options);
    input.setAttribute('aria-label', field.name);
    control.append(input);
    input.addEventListener('change', () => {
      if (input.value !== input.dataset.original) {
        queueFieldSave(plugin.id, [{ fieldId: field.id, value: input.value, input }]);
      } else {
        syncDirtyState();
      }
    });
  } else {
    input = document.createElement('input');
    input.type = { int: 'number', float: 'number' }[field.kind] || 'text';
    input.value = field.value;
    input.setAttribute('aria-label', field.name);
    if (field.kind === 'float') input.step = 'any';
    if (field.kind === 'int') input.step = '1';
    if (field.kind === 'gamepad') input.placeholder = '手柄按钮名称或代码';
    control.append(input);

    input.addEventListener('input', () => {
      syncDirtyState();
    });
    input.addEventListener('change', () => {
      if (!input.reportValidity()) return;
      if (input.value !== input.dataset.original) {
        queueFieldSave(plugin.id, [{ fieldId: field.id, value: input.value, input }]);
      } else {
        syncDirtyState();
      }
    });
    input.addEventListener('keydown', (event) => {
      if (event.key === 'Enter') {
        event.preventDefault();
        input.blur();
      }
    });
  }

  input.dataset.pluginId = plugin.id;
  input.dataset.pluginField = field.id;
  input.dataset.original = field.value;
  input.dataset.kind = field.kind;

  tile.append(head, control);
  return tile;
}

function applyFieldFilter() {
  const needle = (q('#launcherPluginFilter')?.value || '').trim().toLowerCase();
  const grid = q('#launcherPluginFields');
  if (!grid) return;

  if (isFavoritesSelected()) {
    const groups = [...grid.querySelectorAll('.plugins-fav-group')];
    let totalTiles = 0;
    let visibleTiles = 0;
    for (const group of groups) {
      const pluginText = `${group.dataset.favPluginName || ''} ${group.dataset.favPluginId || ''}`.toLowerCase();
      const tiles = [...group.querySelectorAll('.plugins-fav-group-grid .plugin-field-tile')];
      let groupVisible = 0;
      for (const tile of tiles) {
        totalTiles++;
        const text = `${tile.dataset.fieldName || ''} ${tile.dataset.fieldId || ''} ${pluginText}`.toLowerCase();
        const match = !needle || text.includes(needle);
        tile.hidden = !match;
        if (match) {
          groupVisible++;
          visibleTiles++;
        }
      }
      group.hidden = groupVisible === 0;
    }

    let emptyEl = grid.querySelector('.plugins-empty-filter');
    if (totalTiles > 0 && visibleTiles === 0 && needle) {
      if (!emptyEl) {
        emptyEl = document.createElement('div');
        emptyEl.className = 'plugins-empty-state plugins-empty-filter';
        grid.append(emptyEl);
      }
      emptyEl.textContent = `未找到匹配「${needle}」的收藏项`;
      emptyEl.hidden = false;
    } else if (emptyEl) {
      emptyEl.hidden = true;
    }
    return;
  }

  let visibleCount = 0;
  for (const el of grid.children) {
    if (el.classList.contains('plugin-field-banner')) {
      el.hidden = false;
      continue;
    }
    if (el.classList.contains('plugins-empty-state')) continue;
    const text = `${el.dataset.fieldName || ''} ${el.dataset.fieldId || ''}`.toLowerCase();
    const match = !needle || text.includes(needle);
    el.hidden = !match;
    if (match) visibleCount++;
  }

  let emptyEl = grid.querySelector('.plugins-empty-filter');
  const totalTiles = grid.querySelectorAll('.plugin-field-tile').length;
  if (totalTiles > 0 && visibleCount === 0 && needle) {
    if (!emptyEl) {
      emptyEl = document.createElement('div');
      emptyEl.className = 'plugins-empty-state plugins-empty-filter';
      emptyEl.textContent = `未找到匹配「${needle}」的配置项`;
      grid.append(emptyEl);
    } else {
      emptyEl.textContent = `未找到匹配「${needle}」的配置项`;
      emptyEl.hidden = false;
    }
  } else if (emptyEl) {
    emptyEl.hidden = true;
  }
}

function renderPluginHero(plugin) {
  const enableWrap = document.querySelector('.plugins-enable-control');
  if (enableWrap) enableWrap.hidden = false;
  const titleEl = q('#launcherPluginTitle');
  const compatBadge = q('#launcherPluginCompatBadge');
  const summaryEl = q('#launcherPluginSummary');
  const metaEl = q('#launcherPluginMeta');
  const devTag = q('#launcherPluginDevTag');
  const fileTag = q('#launcherPluginFileTag');
  const enabled = q('#launcherPluginEnabled');
  const enabledHint = q('#launcherPluginEnabledHint');
  const heroIcon = q('.plugins-hero-icon');

  enabled.disabled = !plugin;
  enabled.checked = !!plugin?.enabled;
  if (enabledHint) {
    enabledHint.textContent = !plugin
      ? '未选择插件'
      : plugin.enabled
        ? '启动游戏时加载插件'
        : '当前已禁用';
  }
  if (heroIcon) {
    heroIcon.classList.toggle('is-enabled', !!plugin?.enabled);
    heroIcon.classList.toggle('is-disabled', !!plugin && !plugin.enabled);
  }

  if (!plugin) {
    titleEl.textContent = inventory ? '暂无可用插件' : '无法读取插件列表';
    compatBadge.hidden = true;
    summaryEl.textContent = inventory
      ? '请将插件放入内置 Plugins/ 目录，或点击右上角「目录与预设」关联外部 Plugins 目录。'
      : '请检查插件目录路径或点击右上角「刷新」重试。';
    metaEl.hidden = true;
    return;
  }

  titleEl.textContent = plugin.name;

  compatBadge.className = 'count-badge';
  if (plugin.compatible === false) {
    compatBadge.textContent = '版本不兼容';
    compatBadge.classList.add('is-danger');
    compatBadge.hidden = false;
  } else if (plugin.compatible == null && plugin.game_version) {
    compatBadge.textContent = '兼容性未知';
    compatBadge.classList.add('is-warn');
    compatBadge.hidden = false;
  } else if (plugin.compatible === true && plugin.game_version) {
    compatBadge.textContent = `游戏 ${plugin.game_version} 兼容`;
    compatBadge.classList.add('is-ok');
    compatBadge.hidden = false;
  } else {
    compatBadge.hidden = true;
  }

  const summaryParts = [
    plugin.description,
    plugin.version && `版本 ${plugin.version}`,
    ...plugin.issues,
  ].filter(Boolean);
  summaryEl.textContent = summaryParts.length ? summaryParts.join(' · ') : '暂无插件简介';

  devTag.textContent = '';
  fileTag.textContent = [
    plugin.file,
    plugin.game_version && `要求游戏 ${plugin.game_version}`,
  ].filter(Boolean).join(' · ');
  metaEl.hidden = !devTag.textContent && !fileTag.textContent;
}

function renderLogicFrameHero(logic = getLogicFrameState()) {
  const enableWrap = document.querySelector('.plugins-enable-control');
  if (enableWrap) enableWrap.hidden = true;
  const enabled = q('#launcherPluginEnabled');
  if (enabled) {
    enabled.disabled = true;
    enabled.checked = false;
  }

  const fps = cleanLogicValue(logic?.value);
  const hasFile = !!logic?.revision && !logic?.error;
  const heroIcon = q('.plugins-hero-icon');
  if (heroIcon) {
    heroIcon.classList.toggle('is-enabled', hasFile);
    heroIcon.classList.toggle('is-disabled', !hasFile);
  }

  q('#launcherPluginTitle').textContent = '逻辑帧插件';

  const compatBadge = q('#launcherPluginCompatBadge');
  compatBadge.className = 'count-badge';
  if (logic?.error) {
    compatBadge.textContent = '读取失败';
    compatBadge.classList.add('is-danger');
    compatBadge.hidden = false;
  } else if (hasFile) {
    compatBadge.textContent = fps ? `${fps} FPS · 100ms 热重载` : '已关联文件';
    compatBadge.classList.add('is-ok');
    compatBadge.hidden = false;
  } else {
    compatBadge.textContent = '未选择文件';
    compatBadge.classList.add('is-warn');
    compatBadge.hidden = false;
  }

  q('#launcherPluginSummary').textContent = '编辑 LogicFrame.ini 的 [LogicalFps] Value · 每 100ms 自动检查配置并热重载';
  q('#launcherPluginDevTag').textContent = '100ms 自动热重载';
  q('#launcherPluginFileTag').textContent = 'LogicFrame.ini · [LogicalFps] Value';
  q('#launcherPluginMeta').hidden = false;
}

function createLogicTileHeader(key, titleText, helpText, pinOpts = null) {
  const head = document.createElement('div');
  head.className = 'plugin-field-head';

  const title = document.createElement('span');
  title.className = 'plugin-field-title';
  title.textContent = titleText;
  title.title = titleText;

  const icons = document.createElement('div');
  icons.className = 'plugin-field-icons';
  const helpBtn = document.createElement('button');
  helpBtn.type = 'button';
  helpBtn.className = 'plugin-field-icon-btn plugin-help-btn';
  helpBtn.setAttribute('aria-label', `查看说明：${titleText}`);
  helpBtn.title = helpText;
  helpBtn.append(createSvgIcon('info'));
  helpBtn.addEventListener('click', (event) => {
    event.stopPropagation();
    openTextHelpPopover(key, titleText, helpText, helpBtn);
  });
  icons.append(helpBtn);

  if (pinOpts) {
    ensurePinnedLoaded();
    const pinId = makePinId(pinOpts.pluginId, pinOpts.fieldId);
    const isPinned = pinned.has(pinId);
    const pinBtn = document.createElement('button');
    pinBtn.type = 'button';
    pinBtn.className = 'plugin-field-icon-btn plugin-pin-btn';
    if (isPinned) pinBtn.classList.add('is-pinned');
    pinBtn.setAttribute('aria-label', `收藏 ${pinOpts.name}`);
    pinBtn.setAttribute('aria-pressed', String(isPinned));
    pinBtn.title = isPinned ? '取消收藏' : '收藏到「收藏插件」';
    pinBtn.append(createSvgIcon('star', isPinned));
    pinBtn.addEventListener('click', () => {
      ensurePinnedLoaded();
      if (pinned.has(pinId)) pinned.delete(pinId);
      else pinned.add(pinId);
      savePinned();
      syncFavoritesOptionLabel();

      const nowPinned = pinned.has(pinId);
      pinBtn.classList.toggle('is-pinned', nowPinned);
      pinBtn.setAttribute('aria-pressed', String(nowPinned));
      pinBtn.title = nowPinned ? '取消收藏' : '收藏到「收藏插件」';
      pinBtn.replaceChildren(createSvgIcon('star', nowPinned));

      if (isFavoritesSelected()) renderFields({ preserveScroll: true });
    });
    icons.append(pinBtn);
  }

  head.append(title, icons);
  return head;
}

async function runLogicUiAction(call, { saved = false } = {}) {
  if (isLogicFramePending()) return;
  const buttons = ['#btnPickLogicFrame', '#btnReadLogicFrame', '#btnSaveLogicFrame'].map((sel) => q(sel)).filter(Boolean);
  const valueInput = q('#logicFrameValue');
  buttons.forEach((btn) => { btn.disabled = true; });
  if (valueInput) valueInput.disabled = true;
  if (saved) setSaveState('正在保存…', 'saving');
  try {
    const res = await call();
    if (res?.busy || res?.canceled) {
      syncDirtyState();
      return;
    }
    if (res?.ok) {
      syncLogicFrameControls(res.logic, { saved });
    } else if (res?.error) {
      if (saved) {
        if (q('#logicFrameStatus')) q('#logicFrameStatus').textContent = res.error;
        syncDirtyState();
        showToast(res.error);
      } else {
        syncLogicFrameControls(res.logic, { feedback: res.error });
      }
    }
  } finally {
    buttons.forEach((btn) => { btn.disabled = false; });
    if (isLogicFrameSelected() || isFavoritesSelected()) {
      const logic = getLogicFrameState();
      const hasFile = !!logic?.revision && !logic?.error;
      if (valueInput) valueInput.disabled = !hasFile;
      if (q('#btnSaveLogicFrame')) q('#btnSaveLogicFrame').disabled = !hasFile;
    }
    flushPendingExternalReload();
  }
}

function submitLogicSave() {
  const input = q('#logicFrameValue');
  const logic = getLogicFrameState();
  if (!input || !logic?.revision || !input.reportValidity()) return;
  void runLogicUiAction(() => saveLogicFrameValue(input.valueAsNumber), { saved: true });
}

function createLogicValueTile() {
  const valueTile = document.createElement('div');
  valueTile.className = 'plugin-field-tile plugin-field-tile-wide';
  valueTile.dataset.fieldId = LOGIC_FRAME_FIELD_ID;
  valueTile.dataset.fieldName = '逻辑 FPS LogicalFps.Value';
  const valueControl = document.createElement('div');
  valueControl.className = 'plugin-field-control plugins-logic-row plugins-logic-value-row';
  const valueInput = document.createElement('input');
  valueInput.id = 'logicFrameValue';
  valueInput.type = 'number';
  valueInput.step = '1';
  valueInput.required = true;
  valueInput.placeholder = '输入整数帧率';
  valueInput.setAttribute('aria-label', '逻辑 FPS');
  const saveBtn = document.createElement('button');
  saveBtn.id = 'btnSaveLogicFrame';
  saveBtn.className = 'mini-btn primary';
  saveBtn.type = 'button';
  saveBtn.textContent = '保存帧率';
  valueControl.append(valueInput, saveBtn);
  const statusHint = document.createElement('p');
  statusHint.id = 'logicFrameStatus';
  statusHint.className = 'field-hint plugins-logic-status';
  statusHint.setAttribute('role', 'status');
  valueTile.append(
    createLogicTileHeader(
      `${LOGIC_FRAME_TARGET_ID}::${LOGIC_FRAME_FIELD_ID}`,
      '逻辑 FPS（[LogicalFps] Value）',
      '填写整数帧率（如 120 / 220），按回车或点击「保存帧率」写入 LogicFrame.ini；外部修改会在 100ms 内自动热重载。',
      { pluginId: LOGIC_FRAME_TARGET_ID, fieldId: LOGIC_FRAME_FIELD_ID, name: '逻辑 FPS' },
    ),
    valueControl,
    statusHint,
  );

  saveBtn.addEventListener('click', submitLogicSave);
  valueInput.addEventListener('input', () => syncDirtyState());
  valueInput.addEventListener('keydown', (event) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      submitLogicSave();
    }
  });
  return valueTile;
}

function buildLogicFrameFields(grid) {
  renderedPluginId = LOGIC_FRAME_TARGET_ID;
  renderedFieldKeys = [];
  renderedFavoriteKeys = [];

  const banner = document.createElement('div');
  banner.className = 'plugin-field-banner';
  const badge = document.createElement('strong');
  badge.textContent = '逻辑帧配置';
  const bannerText = document.createElement('span');
  bannerText.id = 'logicFrameBannerText';
  banner.append(createSvgIcon('info'), badge, bannerText);

  const pathTile = document.createElement('div');
  pathTile.className = 'plugin-field-tile plugin-field-tile-full';
  pathTile.dataset.fieldId = 'LogicFramePath';
  pathTile.dataset.fieldName = 'LogicFrame.ini 路径';
  const pathControl = document.createElement('div');
  pathControl.className = 'plugin-field-control plugins-logic-row';
  const pathInput = document.createElement('input');
  pathInput.id = 'logicFramePath';
  pathInput.type = 'text';
  pathInput.readOnly = true;
  pathInput.placeholder = '选择 LogicFrame.ini';
  pathInput.setAttribute('aria-label', 'LogicFrame.ini 路径');
  const pickBtn = document.createElement('button');
  pickBtn.id = 'btnPickLogicFrame';
  pickBtn.className = 'mini-btn';
  pickBtn.type = 'button';
  pickBtn.textContent = '选择文件';
  const readBtn = document.createElement('button');
  readBtn.id = 'btnReadLogicFrame';
  readBtn.className = 'mini-btn';
  readBtn.type = 'button';
  readBtn.textContent = '重新读取';
  pathControl.append(pathInput, pickBtn, readBtn);
  pathTile.append(
    createLogicTileHeader(
      `${LOGIC_FRAME_TARGET_ID}::Path`,
      'LogicFrame.ini 路径',
      '优先使用手动选中的 LogicFrame.ini；未手动指定时会自动探测插件目录、子目录或游戏目录下的 LogicFrame.ini。',
    ),
    pathControl,
  );

  const valueTile = createLogicValueTile();
  grid.replaceChildren(banner, pathTile, valueTile);

  pickBtn.addEventListener('click', () => runLogicUiAction(() => pickLogicFrameFile()));
  readBtn.addEventListener('click', () => runLogicUiAction(() => fetchLogicFrameStatus()));
}

function syncFavoriteLogicGroupHead(groupEl, logic = getLogicFrameState()) {
  if (!groupEl) return;
  const fps = cleanLogicValue(logic?.value);
  const hasFile = !!logic?.revision && !logic?.error;
  const badgeEl = groupEl.querySelector('.plugins-fav-logic-badge');
  if (badgeEl) {
    badgeEl.className = 'count-badge plugins-fav-logic-badge';
    if (logic?.error) {
      badgeEl.textContent = '读取失败';
      badgeEl.classList.add('is-danger');
    } else if (hasFile) {
      badgeEl.textContent = fps ? `${fps} FPS` : '已关联文件';
      badgeEl.classList.add('is-ok');
    } else {
      badgeEl.textContent = '未选择文件';
      badgeEl.classList.add('is-warn');
    }
  }
  const metaEl = groupEl.querySelector('.plugins-fav-group-meta');
  if (metaEl) {
    metaEl.textContent = logic?.path || '尚未选择 LogicFrame.ini';
    metaEl.title = logic?.path || '';
  }
}

function syncLogicFrameControls(
  logic = getLogicFrameState(),
  { hotReload = false, preserveDirty = hotReload, saved = false, feedback = '' } = {},
) {
  syncLogicOptionLabel();
  syncFavoritesOptionLabel();
  const inLogicView = isLogicFrameSelected();
  const inFavoritesView = isFavoritesSelected() && !!q('#logicFrameValue');
  if (!inLogicView && !inFavoritesView) return;

  if (inLogicView) {
    renderLogicFrameHero(logic);
  } else {
    syncFavoriteLogicGroupHead(
      [...(q('#launcherPluginFields')?.querySelectorAll('.plugins-fav-group') || [])]
        .find((el) => el.dataset.favPluginId === LOGIC_FRAME_TARGET_ID),
      logic,
    );
    renderFavoritesHero(collectFavoriteGroups());
  }

  const pathInput = q('#logicFramePath');
  const valueInput = q('#logicFrameValue');
  const saveBtn = q('#btnSaveLogicFrame');
  const statusEl = q('#logicFrameStatus');
  const bannerEl = q('#logicFrameBannerText');
  if (!valueInput || !saveBtn || !statusEl) return;

  if (pathInput) pathInput.value = pathInput.title = logic?.path || '';
  const pending = isLogicFramePending();
  const fps = cleanLogicValue(logic?.value);
  const hasFile = !!logic?.revision && !logic?.error;
  const dirty = isLogicDirty();
  const prevOriginal = valueInput.dataset.original ?? '';

  if (preserveDirty && dirty) {
    valueInput.disabled = pending || !hasFile;
    saveBtn.disabled = pending || !hasFile;
    const note = logic?.error || (fps ? `磁盘已热重载为 ${fps} FPS（当前输入有未保存修改）` : '磁盘配置已更新（当前输入有未保存修改）');
    statusEl.textContent = note;
    if (bannerEl) bannerEl.textContent = note;
    syncDirtyState();
    applyFieldFilter();
    return;
  }

  valueInput.value = fps;
  valueInput.dataset.original = fps;
  valueInput.disabled = pending || !hasFile;
  saveBtn.disabled = pending || !hasFile;
  syncDirtyState();

  const statusText = feedback
    || (saved ? `已保存为 ${fps} FPS`
      : logic?.error
      || (fps ? `当前值 ${fps} FPS` : logic?.path ? '当前文件尚无 LogicalFps.Value' : '尚未选择文件'));
  statusEl.textContent = statusText;
  if (bannerEl) {
    bannerEl.textContent = hasFile
      ? (fps ? `当前逻辑帧率 ${fps} FPS · 每 100ms 自动检测配置并热重载` : '已关联 LogicFrame.ini，当前文件尚无 LogicalFps.Value')
      : (logic?.error || '尚未选择或找到 LogicFrame.ini，请点击下方「选择文件」指定配置文件');
  }

  if (saved) {
    setSaveState('已保存', 'saved', 1600);
  } else if (hotReload && prevOriginal !== fps) {
    setSaveState('已热重载', 'saved', 1600);
  } else if (inLogicView) {
    setSaveState('', '');
  }
  applyFieldFilter();
}

function fieldSignature(field) {
  return `${field.id}\0${field.kind}\0${(field.options || []).length}`;
}

function computeFavoriteKeys(groups) {
  return groups.map((group) =>
    group.kind === 'logic'
      ? `logic:${LOGIC_FRAME_TARGET_ID}`
      : `plugin:${group.plugin.id}:${group.fields.map(fieldSignature).join(',')}`,
  );
}

function openPluginTarget(targetId) {
  const select = q('#launcherPluginSelect');
  if (!select) return;
  rememberVisited(targetId);
  select.value = targetId;
  renderFields();
  if (targetId === LOGIC_FRAME_TARGET_ID) {
    void syncLogicOnly({ hotReload: false });
  }
}

function renderFavoritesHero(groups = collectFavoriteGroups()) {
  const enableWrap = document.querySelector('.plugins-enable-control');
  if (enableWrap) enableWrap.hidden = true;
  const enabled = q('#launcherPluginEnabled');
  if (enabled) {
    enabled.disabled = true;
    enabled.checked = false;
  }

  const totalItems = countFavoriteItems(groups);
  const pluginCount = favoritePluginCount(groups);
  const heroIcon = q('.plugins-hero-icon');
  if (heroIcon) {
    heroIcon.classList.toggle('is-enabled', totalItems > 0);
    heroIcon.classList.toggle('is-disabled', totalItems === 0);
  }

  q('#launcherPluginTitle').textContent = '收藏插件';

  const compatBadge = q('#launcherPluginCompatBadge');
  compatBadge.className = 'count-badge';
  if (pluginCount > 0) {
    compatBadge.textContent = `${pluginCount} 个插件 · ${totalItems} 项配置`;
    compatBadge.classList.add('is-ok');
    compatBadge.hidden = false;
  } else {
    compatBadge.textContent = '暂无插件';
    compatBadge.classList.add('is-warn');
    compatBadge.hidden = false;
  }

  q('#launcherPluginSummary').textContent =
    '汇总你在「配置目标」中点开过的全部插件，集中展示每个插件的完整配置项，可直接修改、启停与 100ms 自动热重载';
  q('#launcherPluginDevTag').textContent = `覆盖全部 ${inventory?.plugins?.length || 0} 个插件`;
  q('#launcherPluginFileTag').textContent = '点开即收集 · 单个配置项 ⭐ 置顶排序';
  q('#launcherPluginMeta').hidden = false;
}

function syncFavoritePluginGroupHead(groupEl, plugin, itemCount) {
  const nameEl = groupEl.querySelector('.plugins-fav-group-name');
  if (nameEl) nameEl.textContent = plugin.name;
  groupEl.dataset.favPluginName = plugin.name;

  const stateBadge = groupEl.querySelector('.plugins-fav-state-badge');
  if (stateBadge) {
    stateBadge.className = `count-badge plugins-fav-state-badge ${plugin.enabled ? 'is-ok' : 'is-warn'}`;
    stateBadge.textContent = plugin.enabled ? '已启用' : '已禁用';
  }

  const compatBadge = groupEl.querySelector('.plugins-fav-compat-badge');
  if (compatBadge) {
    compatBadge.hidden = plugin.compatible !== false;
  }

  const metaEl = groupEl.querySelector('.plugins-fav-group-meta');
  if (metaEl) {
    metaEl.textContent = [plugin.file, `${itemCount} 项配置`].filter(Boolean).join(' · ');
  }

  const switchInput = groupEl.querySelector('.plugins-fav-enable-switch input');
  if (switchInput) {
    switchInput.checked = !!plugin.enabled;
    switchInput.disabled = false;
  }
  const switchLabel = groupEl.querySelector('.plugins-fav-enable-switch .plugin-switch-label');
  if (switchLabel) {
    switchLabel.textContent = plugin.enabled ? '启用' : '禁用';
  }
}

function createFavoritePluginGroup({ plugin, fields }) {
  const section = document.createElement('section');
  section.className = 'plugins-fav-group';
  section.dataset.favPluginId = plugin.id;
  section.dataset.favPluginName = plugin.name;

  const head = document.createElement('header');
  head.className = 'plugins-fav-group-head';

  const titleWrap = document.createElement('div');
  titleWrap.className = 'plugins-fav-group-title-wrap';
  const nameEl = document.createElement('strong');
  nameEl.className = 'plugins-fav-group-name';
  const stateBadge = document.createElement('span');
  stateBadge.className = 'count-badge plugins-fav-state-badge';
  const compatBadge = document.createElement('span');
  compatBadge.className = 'count-badge is-danger plugins-fav-compat-badge';
  compatBadge.textContent = '版本不兼容';
  const metaEl = document.createElement('span');
  metaEl.className = 'plugins-fav-group-meta';
  titleWrap.append(nameEl, stateBadge, compatBadge, metaEl);

  const actions = document.createElement('div');
  actions.className = 'plugins-fav-group-actions';

  const switchWrap = document.createElement('label');
  switchWrap.className = 'plugin-switch-wrap plugins-fav-enable-switch';
  switchWrap.title = '切换该插件启用状态';
  const switchBox = document.createElement('span');
  switchBox.className = 'switch';
  const switchInput = document.createElement('input');
  switchInput.type = 'checkbox';
  switchInput.setAttribute('role', 'switch');
  switchInput.setAttribute('aria-label', `启用插件：${plugin.name}`);
  const slider = document.createElement('span');
  slider.className = 'switch-slider';
  slider.setAttribute('aria-hidden', 'true');
  switchBox.append(switchInput, slider);
  const switchLabel = document.createElement('span');
  switchLabel.className = 'plugin-switch-label';
  switchWrap.append(switchBox, switchLabel);

  switchInput.addEventListener('change', () => {
    const latest = inventory?.plugins?.find((item) => item.id === plugin.id) || plugin;
    const value = switchInput.checked;
    switchInput.checked = !!latest.enabled;
    void pluginAction('set_enabled', { id: plugin.id, enabled: value }, '插件状态已更新');
  });

  const openBtn = document.createElement('button');
  openBtn.type = 'button';
  openBtn.className = 'mini-btn plugins-fav-open-btn';
  openBtn.textContent = '打开插件';
  openBtn.addEventListener('click', () => openPluginTarget(plugin.id));

  const removeBtn = document.createElement('button');
  removeBtn.type = 'button';
  removeBtn.className = 'mini-btn plugins-fav-remove-btn';
  removeBtn.textContent = '取消收藏';
  removeBtn.title = '从「收藏插件」中移除该插件（不会删除插件文件）';
  removeBtn.addEventListener('click', () => removeFavoriteGroup(plugin.id));

  actions.append(switchWrap, openBtn, removeBtn);
  head.append(titleWrap, actions);

  const body = document.createElement('div');
  body.className = 'plugins-fav-group-grid';
  body.append(...fields.map((field) => createField(plugin, field)));

  section.append(head, body);
  syncFavoritePluginGroupHead(section, plugin, visibleItemCount(fields));
  return section;
}

function createFavoriteLogicGroup(logic = getLogicFrameState()) {
  const section = document.createElement('section');
  section.className = 'plugins-fav-group';
  section.dataset.favPluginId = LOGIC_FRAME_TARGET_ID;
  section.dataset.favPluginName = '逻辑帧插件';

  const head = document.createElement('header');
  head.className = 'plugins-fav-group-head';

  const titleWrap = document.createElement('div');
  titleWrap.className = 'plugins-fav-group-title-wrap';
  const nameEl = document.createElement('strong');
  nameEl.className = 'plugins-fav-group-name';
  nameEl.textContent = '逻辑帧插件';
  const badgeEl = document.createElement('span');
  badgeEl.className = 'count-badge plugins-fav-logic-badge';
  const metaEl = document.createElement('span');
  metaEl.className = 'plugins-fav-group-meta';
  titleWrap.append(nameEl, badgeEl, metaEl);

  const actions = document.createElement('div');
  actions.className = 'plugins-fav-group-actions';
  const pickBtn = document.createElement('button');
  pickBtn.id = 'btnPickLogicFrame';
  pickBtn.type = 'button';
  pickBtn.className = 'mini-btn';
  pickBtn.textContent = '选择文件';
  pickBtn.addEventListener('click', () => runLogicUiAction(() => pickLogicFrameFile()));

  const readBtn = document.createElement('button');
  readBtn.id = 'btnReadLogicFrame';
  readBtn.type = 'button';
  readBtn.className = 'mini-btn';
  readBtn.textContent = '重新读取';
  readBtn.addEventListener('click', () => runLogicUiAction(() => fetchLogicFrameStatus()));

  const openBtn = document.createElement('button');
  openBtn.type = 'button';
  openBtn.className = 'mini-btn plugins-fav-open-btn';
  openBtn.textContent = '打开插件';
  openBtn.addEventListener('click', () => openPluginTarget(LOGIC_FRAME_TARGET_ID));

  actions.append(pickBtn, readBtn, openBtn);
  head.append(titleWrap, actions);

  const body = document.createElement('div');
  body.className = 'plugins-fav-group-grid';
  body.append(createLogicValueTile());

  section.append(head, body);
  syncFavoriteLogicGroupHead(section, logic);
  return section;
}

function renderFavoritesEmptyState(grid) {
  const empty = document.createElement('div');
  empty.className = 'plugins-empty-state';
  empty.textContent = '还没有点开过任何插件。在「配置目标」中选择任意插件后，它的全部配置项会自动出现在这里。';
  grid.replaceChildren(empty);
}

function removeFavoriteGroup(pluginId) {
  closeHelpPopover();
  forgetVisited(pluginId);
  let pinsChanged = false;
  for (const pinId of [...pinned]) {
    let owner = '';
    try {
      owner = JSON.parse(pinId)[0];
    } catch { /* 跳过损坏的收藏键 */ }
    if (owner === pluginId) {
      pinned.delete(pinId);
      pinsChanged = true;
    }
  }
  if (pinsChanged) savePinned();
  renderFields({ preserveScroll: true });
  showToast('已从「收藏插件」移除');
}

function buildFavoritesFields(grid, { hotReload = false } = {}) {
  const groups = collectFavoriteGroups();
  renderedPluginId = FAVORITES_TARGET_ID;
  renderedFieldKeys = [];
  renderedFavoriteKeys = computeFavoriteKeys(groups);
  renderFavoritesHero(groups);
  setSaveState('', '');

  if (groups.length === 0) {
    renderFavoritesEmptyState(grid);
    syncDirtyState();
    return;
  }

  const elements = groups.map((group) =>
    group.kind === 'logic'
      ? createFavoriteLogicGroup(group.logic)
      : createFavoritePluginGroup(group),
  );
  grid.replaceChildren(...elements);
  if (groups.some((group) => group.kind === 'logic')) {
    syncLogicFrameControls(getLogicFrameState(), { hotReload });
  }
  applyFieldFilter();
  syncDirtyState();
}

function patchFavoritesInPlace() {
  const grid = q('#launcherPluginFields');
  if (!grid || renderedPluginId !== FAVORITES_TARGET_ID) return false;
  const groups = collectFavoriteGroups();
  const nextKeys = computeFavoriteKeys(groups);
  if (
    nextKeys.length !== renderedFavoriteKeys.length ||
    nextKeys.some((key, idx) => key !== renderedFavoriteKeys[idx])
  ) {
    return false;
  }

  syncFavoritesOptionLabel(groups);
  renderFavoritesHero(groups);
  if (groups.length === 0) return true;

  let changedAny = false;
  for (const group of groups) {
    if (group.kind === 'logic') {
      syncLogicFrameControls(group.logic, { hotReload: true });
      continue;
    }
    const { plugin, fields } = group;
    const groupEl = [...grid.querySelectorAll('.plugins-fav-group')].find(
      (el) => el.dataset.favPluginId === plugin.id,
    );
    if (!groupEl) return false;
    syncFavoritePluginGroupHead(groupEl, plugin, visibleItemCount(fields));

    for (const field of fields) {
      const input = findPluginFieldControl(field.id, plugin.id);
      if (!input) return false;
      const isDirty = field.kind === 'bool'
        ? input.checked !== isBoolTruthy(input.dataset.original)
        : input.value !== input.dataset.original;
      if (!isDirty && input.dataset.original !== field.value) {
        applyControlValue(input, field.value);
        changedAny = true;
      }
    }
  }

  const dirtyCount = syncDirtyState();
  if (changedAny && dirtyCount === 0) {
    setSaveState('已热重载', 'saved', 1600);
  }
  return true;
}

function patchRegularFieldsInPlace() {
  const plugin = selectedPlugin();
  const grid = q('#launcherPluginFields');
  if (!plugin || !grid || renderedPluginId !== plugin.id) return false;
  const dev = q('#launcherPluginDev')?.checked;
  const fields = (plugin.fields || []).filter((field) => !field.developer || dev);
  const priority = (field) => {
    if (field.kind === 'banner') return 0;
    return field.starred || pinned.has(makePinId(plugin.id, field.id)) ? 1 : 2;
  };
  const sorted = [...fields].sort((a, b) => priority(a) - priority(b));
  const nextKeys = sorted.map(fieldSignature);
  if (
    nextKeys.length !== renderedFieldKeys.length ||
    nextKeys.some((key, idx) => key !== renderedFieldKeys[idx])
  ) {
    return false;
  }

  renderPluginHero(plugin);
  const banners = [...grid.querySelectorAll('.plugin-field-banner')];
  let bannerIdx = 0;
  let changedAny = false;
  for (const field of sorted) {
    if (field.kind === 'banner') {
      const textEl = banners[bannerIdx++]?.querySelector('span');
      if (textEl && textEl.textContent !== field.value) {
        textEl.textContent = field.value;
        changedAny = true;
      }
      continue;
    }
    const input = findPluginFieldControl(field.id, plugin.id);
    if (!input) return false;
    const isDirty = field.kind === 'bool'
      ? input.checked !== isBoolTruthy(input.dataset.original)
      : input.value !== input.dataset.original;
    if (!isDirty && input.dataset.original !== field.value) {
      applyControlValue(input, field.value);
      changedAny = true;
    }
  }
  const dirtyCount = syncDirtyState();
  if (changedAny && dirtyCount === 0) {
    setSaveState('已热重载', 'saved', 1600);
  }
  return true;
}

function renderFields({ preserveScroll = false, hotReload = false } = {}) {
  const grid = q('#launcherPluginFields');
  if (!grid) return;

  if (isLogicFrameSelected()) {
    if (renderedPluginId === LOGIC_FRAME_TARGET_ID && q('#logicFramePath')) {
      syncLogicFrameControls(getLogicFrameState(), { hotReload });
    } else {
      closeHelpPopover();
      setSaveState('', '');
      buildLogicFrameFields(grid);
      syncLogicFrameControls(getLogicFrameState(), { hotReload });
    }
    q('#btnSavePluginValues').hidden = true;
    return;
  }

  if (isFavoritesSelected()) {
    if (hotReload && patchFavoritesInPlace()) {
      return;
    }
    closeHelpPopover();
    const prevScroll = preserveScroll ? grid.scrollTop : 0;
    buildFavoritesFields(grid, { hotReload });
    if (preserveScroll) grid.scrollTop = prevScroll;
    return;
  }

  if (hotReload && patchRegularFieldsInPlace()) {
    return;
  }

  closeHelpPopover();
  const prevScroll = preserveScroll ? grid.scrollTop : 0;
  const plugin = selectedPlugin();
  renderPluginHero(plugin);
  setSaveState('', '');

  const dev = q('#launcherPluginDev')?.checked;
  const fields = (plugin?.fields || []).filter((field) => !field.developer || dev);

  function priority(field) {
    if (field.kind === 'banner') return 0;
    return field.starred || pinned.has(makePinId(plugin.id, field.id)) ? 1 : 2;
  }
  const sorted = [...fields].sort((a, b) => priority(a) - priority(b));

  renderedPluginId = plugin?.id || '';
  renderedFieldKeys = sorted.map(fieldSignature);
  renderedFavoriteKeys = [];

  if (!plugin || !sorted.length) {
    const empty = document.createElement('div');
    empty.className = 'plugins-empty-state';
    empty.textContent = plugin ? '该插件没有可显示的 INI 配置项。' : '未扫描到有效插件配置（**/config.ini）。';
    grid.replaceChildren(empty);
  } else {
    grid.replaceChildren(...sorted.map((field) => createField(plugin, field)));
    applyFieldFilter();
  }

  if (preserveScroll) grid.scrollTop = prevScroll;
  q('#btnSavePluginValues').hidden = true;
}

function syncSourceTooltip() {
  const chip = q('#btnPluginSourceChip');
  if (chip) {
    const dir = pluginRoot();
    chip.title = dir ? `当前插件目录：${dir}\n点击展开目录与预设管理` : '点击展开目录与预设管理';
  }
}

function syncTargetSelectOptions(nextOptions, preferredValue) {
  const select = q('#launcherPluginSelect');
  if (!select) return;
  const sameOptions =
    select.options.length === nextOptions.length &&
    [...select.options].every(
      (opt, idx) => opt.value === nextOptions[idx].value && opt.textContent === nextOptions[idx].label,
    );
  if (!sameOptions) {
    select.replaceChildren(...nextOptions.map(({ value, label }) => new Option(label, value)));
  }
  if (preferredValue !== undefined && [...select.options].some((opt) => opt.value === preferredValue)) {
    select.value = preferredValue;
  }
}

function renderInventory(data, { hotReload = false, preserveScroll = hotReload } = {}) {
  if (data.root !== pinnedRoot) {
    pinnedRoot = data.root;
    pinned = readPinned(data.root);
  }
  inventory = data;
  ensureVisitedLoaded(data.root);
  pruneVisited(data.plugins);
  syncSourceTooltip();

  const select = q('#launcherPluginSelect');
  const previous = select.value;
  const favoriteGroups = collectFavoriteGroups();
  const nextOptions = [
    { value: FAVORITES_TARGET_ID, label: favoritesOptionLabel(favoriteGroups) },
    ...(data.plugins.length
      ? data.plugins.map((plugin) => ({
          value: plugin.id,
          label: `${plugin.name}${plugin.enabled ? '' : '（已禁用）'}`,
        }))
      : [{ value: '', label: '插件目录中没有有效的配置' }]),
    { value: LOGIC_FRAME_TARGET_ID, label: logicOptionLabel() },
  ];
  const nextValue =
    previous === FAVORITES_TARGET_ID
      ? FAVORITES_TARGET_ID
      : previous === LOGIC_FRAME_TARGET_ID
        ? LOGIC_FRAME_TARGET_ID
        : data.plugins.some((plugin) => plugin.id === previous)
          ? previous
          : data.plugins.length
            ? data.plugins[0].id
            : '';
  syncTargetSelectOptions(nextOptions, nextValue);

  const hasLoose = data.loose.length > 0;
  const hasMismatch =
    !data.ignore_versions &&
    data.plugins.some((plugin) => plugin.enabled && plugin.compatible === false);

  q('#btnQuarantinePlugins').hidden = !hasLoose;
  q('#btnDisableMismatchedPlugins').disabled = data.ignore_versions || !hasMismatch;

  const alertDot = q('#pluginsToolsAlertDot');
  if (alertDot) alertDot.hidden = !hasLoose && !hasMismatch;

  const messages = [
    ...Object.entries(data.conflicts).map(
      ([file, ids]) => `同名 DLL 冲突 ${file}（${ids.join('、')}）`,
    ),
    hasLoose && `根目录散落文件：${data.loose.join('、')}`,
    ...data.errors.map(({ id, error }) => `${id}：${error}`),
  ].filter(Boolean);

  const noticeEl = q('#launcherPluginNotice');
  if (noticeEl) {
    noticeEl.textContent = messages.join('\n');
    noticeEl.hidden = messages.length === 0;
  }

  renderFields({ preserveScroll, hotReload });
}

async function syncLogicOnly({ hotReload = false, preserveDirty = true } = {}) {
  const request = generation;
  const res = await fetchLogicFrameStatus();
  if (request !== generation) return;
  syncLogicOptionLabel();
  syncFavoritesOptionLabel();
  if (isLogicFrameSelected() || (isFavoritesSelected() && q('#logicFrameValue'))) {
    syncLogicFrameControls(res.logic, { hotReload, preserveDirty });
  }
}

export async function refreshLauncherPlugins(includeInventory = true, { hotReload = false, includeLogic = true } = {}) {
  if (includeInventory) refreshLauncherPluginTools();
  const request = ++generation;
  const root = pluginRoot();
  syncSourceTooltip();
  const results = await Promise.allSettled([
    apiCall('launcher_preset_action', 'list'),
    includeInventory ? apiCall('launcher_plugin_action', 'list') : null,
    includeInventory && includeLogic ? fetchLogicFrameStatus() : null,
  ]);
  if (request !== generation || root !== pluginRoot()) return;
  const [presets, plugins] = results;
  renderPresets(presets.value?.data);
  if (!includeInventory) return;
  if (plugins.status === 'fulfilled') {
    renderInventory(plugins.value.data, { hotReload });
  } else {
    inventory = null;
    ensurePinnedLoaded();
    ensureVisitedLoaded();
    const select = q('#launcherPluginSelect');
    const previous = select?.value;
    syncTargetSelectOptions(
      [
        { value: FAVORITES_TARGET_ID, label: favoritesOptionLabel() },
        { value: '', label: '无法读取插件列表' },
        { value: LOGIC_FRAME_TARGET_ID, label: logicOptionLabel() },
      ],
      previous === FAVORITES_TARGET_ID
        ? FAVORITES_TARGET_ID
        : previous === LOGIC_FRAME_TARGET_ID
          ? LOGIC_FRAME_TARGET_ID
          : '',
    );
    const noticeEl = q('#launcherPluginNotice');
    if (noticeEl) {
      noticeEl.textContent = plugins.reason.message;
      noticeEl.hidden = false;
    }
    q('#btnQuarantinePlugins').hidden = true;
    q('#btnDisableMismatchedPlugins').disabled = true;
    const alertDot = q('#pluginsToolsAlertDot');
    if (alertDot) alertDot.hidden = true;
    renderFields({ preserveScroll: hotReload, hotReload });
  }
  if (presets.status === 'rejected') showToast(presets.reason.message);
}

async function pluginAction(action, args = {}, success = '') {
  if (busy) return;
  busy = true;
  generation++;
  try {
    const { data } = await apiCall('launcher_plugin_action', action, args);
    renderInventory(data, { preserveScroll: isFavoritesSelected() });
    if (success) showToast(success);
  } catch (err) {
    showToast(err.message);
    renderFields();
  } finally {
    busy = false;
    flushPendingExternalReload();
  }
}

async function presetAction(action, id, name) {
  if (busy) return;
  busy = true;
  generation++;
  try {
    const { data } = await apiCall('launcher_preset_action', action, { id, name });
    renderPresets(data);
    q('#launcherPresetName').value = '';
    showToast(
      data.skipped?.length
        ? `已应用，跳过缺失的插件：${data.skipped.join('、')}`
        : '预设已更新',
    );
    if (['apply', 'reset'].includes(action) && inventory) await refreshLauncherPlugins();
  } catch (err) {
    showToast(err.message);
    await refreshLauncherPlugins(false);
  } finally {
    busy = false;
    flushPendingExternalReload();
  }
}

function toggleToolsDrawer(forceOpen) {
  const drawer = q('#pluginsToolsDrawer');
  const toggleBtn = q('#btnTogglePluginTools');
  if (!drawer || !toggleBtn) return;
  const open = typeof forceOpen === 'boolean' ? forceOpen : drawer.hidden;
  drawer.hidden = !open;
  toggleBtn.setAttribute('aria-expanded', String(open));
  toggleBtn.classList.toggle('active', open);
}

const KEY_CODE_TO_VK = {
  Backspace: 8,
  Tab: 9,
  Enter: 13,
  NumpadEnter: 13,
  ShiftLeft: 160,
  ShiftRight: 161,
  ControlLeft: 162,
  ControlRight: 163,
  AltLeft: 164,
  AltRight: 165,
  Pause: 19,
  CapsLock: 20,
  Escape: 27,
  Space: 32,
  PageUp: 33,
  PageDown: 34,
  End: 35,
  Home: 36,
  ArrowLeft: 37,
  ArrowUp: 38,
  ArrowRight: 39,
  ArrowDown: 40,
  PrintScreen: 44,
  Insert: 45,
  Delete: 46,
  MetaLeft: 91,
  MetaRight: 92,
  ContextMenu: 93,
  NumpadMultiply: 106,
  NumpadAdd: 107,
  NumpadSubtract: 109,
  NumpadDecimal: 110,
  NumpadDivide: 111,
  NumLock: 144,
  ScrollLock: 145,
  Semicolon: 186,
  Equal: 187,
  Comma: 188,
  Minus: 189,
  Period: 190,
  Slash: 191,
  Backquote: 192,
  BracketLeft: 219,
  Backslash: 220,
  BracketRight: 221,
  Quote: 222,
};

function keyboardEventToVk(event) {
  const code = String(event.code || '');
  const fnMatch = /^F([1-9]|1\d|2[0-4])$/.exec(code);
  if (fnMatch) return 111 + Number(fnMatch[1]);
  if (/^Key[A-Z]$/.test(code)) return code.charCodeAt(3);
  if (/^Digit[0-9]$/.test(code)) return code.charCodeAt(5);
  if (/^Numpad[0-9]$/.test(code)) return 96 + Number(code.slice(6));
  if (Object.hasOwn(KEY_CODE_TO_VK, code)) return KEY_CODE_TO_VK[code];
  const fallback = Number(event.keyCode) || 0;
  return fallback >= 1 && fallback <= 254 ? fallback : 0;
}

function vkMatchesBinding(pressedVk, boundVk) {
  if (!pressedVk || !boundVk) return false;
  if (pressedVk === boundVk) return true;
  if (boundVk === 16 && (pressedVk === 160 || pressedVk === 161)) return true;
  if (boundVk === 17 && (pressedVk === 162 || pressedVk === 163)) return true;
  if (boundVk === 18 && (pressedVk === 164 || pressedVk === 165)) return true;
  return false;
}

function findPluginFieldControl(fieldId, pluginId = selectedPlugin()?.id || '') {
  const controls = [...(q('#launcherPluginFields')?.querySelectorAll('[data-plugin-field]') || [])];
  return controls.find(
    (el) => el.dataset.pluginField === fieldId && (!pluginId || el.dataset.pluginId === pluginId),
  ) || null;
}

function isReloadHotkeyName(name) {
  return /重载|加载配置|reload/i.test(String(name || ''));
}

function findPluginTogglePair(plugin) {
  const fields = plugin?.fields;
  if (!Array.isArray(fields) || !fields.length) return null;
  let enableField = null;
  let hotkeyField = null;
  for (let i = fields.length - 1; i >= 0; i--) {
    const field = fields[i];
    const idLower = String(field.id || '').toLowerCase();
    if (!enableField && field.kind === 'bool' && (idLower === 'enabled' || idLower === 'enable')) {
      enableField = field;
    }
    if (
      !hotkeyField
      && field.kind === 'key'
      && (idLower === 'togglehotkey' || (idLower === 'togglekey' && !isReloadHotkeyName(field.name)))
    ) {
      hotkeyField = field;
    }
  }
  if (!enableField || !hotkeyField) return null;
  const hotkeyInput = findPluginFieldControl(hotkeyField.id, plugin.id);
  const vk = Number.parseInt(String(hotkeyInput ? hotkeyInput.value : hotkeyField.value).trim(), 10);
  if (!Number.isInteger(vk) || vk < 1 || vk > 254) return null;
  return { enableField, hotkeyField, vk };
}

function shouldSkipPluginHotkeyTarget(target, vk) {
  if (!target || typeof target.closest !== 'function') return false;
  if (target.closest('textarea, [contenteditable=""], [contenteditable="true"]')) return true;
  const isFunctionKey = vk >= 112 && vk <= 135;
  const input = target.closest('input');
  if (input && !['checkbox', 'radio', 'button', 'submit', 'reset'].includes(input.type)) {
    return !isFunctionKey;
  }
  if (target.closest('select') && !isFunctionKey) return true;
  return false;
}

function triggerPluginToggleHotkey(event) {
  if (event.repeat || event.ctrlKey || event.altKey || event.metaKey || busy) return;
  if (!q('[data-tab-page="plugins"]')?.classList.contains('active')) return;
  if (document.querySelector('.dialog-backdrop:not([hidden]), .modal:not([hidden])')) return;

  const plugin = selectedPlugin();
  const pair = findPluginTogglePair(plugin);
  if (!pair) return;

  const vk = keyboardEventToVk(event);
  if (!vkMatchesBinding(vk, pair.vk)) return;
  if (shouldSkipPluginHotkeyTarget(event.target, vk)) return;

  event.preventDefault();
  const input = findPluginFieldControl(pair.enableField.id, plugin.id);
  const currentChecked = input ? input.checked : isBoolTruthy(pair.enableField.value);
  const nextChecked = !currentChecked;
  const baseValue = input ? input.dataset.original : pair.enableField.value;
  const nextValue = boolNextValue(baseValue, nextChecked);

  if (input) {
    input.checked = nextChecked;
    const labelEl = input.closest('.plugin-switch-wrap')?.querySelector('.plugin-switch-label');
    if (labelEl) labelEl.textContent = nextChecked ? '开' : '关';
  }
  pair.enableField.value = nextValue;
  queueFieldSave(plugin.id, [{ fieldId: pair.enableField.id, value: nextValue, input }]);
  showToast(`${nextChecked ? '已开启' : '已关闭'}：${pair.enableField.name}`);
}

function flushPendingExternalReload() {
  if (!pendingExternalReload || busy || savePendingCount > 0 || isLogicFramePending()) return;
  const next = pendingExternalReload;
  pendingExternalReload = null;
  syncPluginsOnExternalChange({ detail: next });
}

function syncPluginsOnExternalChange(event) {
  const detail = event?.detail && typeof event.detail === 'object'
    ? event.detail
    : { plugins: true, logic: true, config: false };
  if (detail.config && typeof refreshOverviewCallback === 'function') {
    void refreshOverviewCallback();
    return;
  }
  if (!q('[data-tab-page="plugins"]')?.classList.contains('active')) return;
  if (busy || savePendingCount > 0 || isLogicFramePending()) {
    pendingExternalReload = {
      plugins: Boolean(pendingExternalReload?.plugins || detail.plugins),
      logic: Boolean(pendingExternalReload?.logic || detail.logic),
      config: Boolean(pendingExternalReload?.config || detail.config),
    };
    return;
  }
  const wantPlugins = detail.plugins !== false;
  const wantLogic = detail.logic !== false;
  if (wantPlugins) {
    void refreshLauncherPlugins(true, { hotReload: true, includeLogic: wantLogic });
  } else if (wantLogic) {
    void syncLogicOnly({ hotReload: true });
  }
}

export function bindLauncherPluginActions(patchConfig, refreshOverview = null) {
  refreshOverviewCallback = refreshOverview;
  bindLauncherPluginTools();
  q('#btnScanPlugins').addEventListener('click', () => refreshLauncherPlugins());
  q('#btnOpenBuiltinPluginsDir').addEventListener('click', () => {
    apiCall('launcher_open_builtin_plugins_dir').catch(error => showToast(error.message));
  });
  q('#launcherPluginSelect').addEventListener('change', () => {
    const target = q('#launcherPluginSelect').value;
    if (target === FAVORITES_TARGET_ID) rememberVisited(renderedPluginId);
    rememberVisited(target);
    renderFields();
    if (isLogicFrameSelected() || isFavoritesSelected()) void syncLogicOnly({ hotReload: false });
  });
  q('#launcherPluginDev').addEventListener('change', () => renderFields());
  q('#launcherPluginFilter')?.addEventListener('input', applyFieldFilter);

  q('#btnTogglePluginTools')?.addEventListener('click', () => toggleToolsDrawer());
  q('#btnPluginSourceChip')?.addEventListener('click', () => toggleToolsDrawer());

  q('#btnClosePluginHelp')?.addEventListener('click', closeHelpPopover);
  document.addEventListener('click', (event) => {
    const popover = q('#pluginHelpPopover');
    if (!popover || popover.hidden) return;
    if (popover.contains(event.target) || event.target.closest('.plugin-help-btn')) return;
    closeHelpPopover();
  });
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      closeHelpPopover();
      return;
    }
    triggerPluginToggleHotkey(event);
  });
  window.addEventListener('focus', syncPluginsOnExternalChange);
  window.addEventListener('superfaye-plugins-dirty', syncPluginsOnExternalChange);
  q('#launcherPluginFields')?.addEventListener('scroll', closeHelpPopover);

  q('#launcherPluginEnabled').addEventListener('change', ({ target }) => {
    const plugin = selectedPlugin();
    if (!plugin) return;
    const value = target.checked;
    target.checked = plugin.enabled;
    void pluginAction('set_enabled', { id: plugin.id, enabled: value }, '插件状态已更新');
  });

  q('#launcherIgnorePluginVersion').addEventListener('change', async ({ target }) => {
    try {
      await patchConfig({ ignore_plugin_version_guard: target.checked });
    } catch (err) {
      target.checked = !target.checked;
      showToast(err.message);
    }
  });

  q('#btnQuarantinePlugins').addEventListener('click', () => {
    if (window.confirm('将列出的散落文件移到插件根目录的隔离子目录？')) {
      void pluginAction('quarantine', {}, '已隔离散落文件');
    }
  });

  q('#btnDisableMismatchedPlugins').addEventListener('click', () => {
    if (window.confirm('禁用已确认与当前游戏版本不兼容的插件？')) {
      void pluginAction('disable_mismatches', {}, '已处理版本不兼容的插件');
    }
  });

  q('#btnSavePluginValues').addEventListener('click', () => {
    const fallbackPluginId = selectedPlugin()?.id || '';
    if (!fallbackPluginId && !isFavoritesSelected()) return;
    const controls = [...q('#launcherPluginFields').querySelectorAll('[data-plugin-field]')];
    const byPlugin = new Map();
    for (const input of controls) {
      const { kind, original, pluginField, pluginId } = input.dataset;
      const targetPluginId = pluginId || fallbackPluginId;
      if (!targetPluginId) continue;
      if (!input.reportValidity()) return;
      let value = input.value;
      if (kind === 'bool') {
        if (input.checked === isBoolTruthy(original)) continue;
        value = boolNextValue(original, input.checked);
      }
      if (value !== original) {
        if (!byPlugin.has(targetPluginId)) byPlugin.set(targetPluginId, []);
        byPlugin.get(targetPluginId).push({ fieldId: pluginField, value, input });
      }
    }
    if (byPlugin.size > 0) {
      for (const [targetPluginId, entries] of byPlugin.entries()) {
        queueFieldSave(targetPluginId, entries);
      }
      showToast('已保存插件配置');
    }
  });

  for (const button of document.querySelectorAll('[data-launcher-preset-action]')) {
    button.addEventListener('click', () => {
      const action = button.dataset.launcherPresetAction;
      const select = q('#launcherPluginPreset');
      if (action !== 'create' && action !== 'reset' && !select.value) {
        return showToast('请先选择预设');
      }
      if (['delete', 'update', 'reset'].includes(action) && !window.confirm(`确认${button.textContent}？`)) {
        return;
      }
      void presetAction(action, select.value, q('#launcherPresetName').value);
    });
  }

  q('#launcherQuickPreset')?.addEventListener('change', ({ target }) => {
    if (target.value) void presetAction('apply', target.value);
  });
}
