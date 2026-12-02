// 键鼠浮层 · 设置页控制器
//
// 后端接口（bridge/overlay_api.rs）全部是 snake_case JSON，这里只做三件事：
//   1. 把设置渲染到控件上（applyToUi）
//   2. 把用户操作转成 patch 发给后端（patch）
//   3. 定时拉一次状态，刷新顶部状态片与导航小圆点

import { q, qa, showToast } from './core/dom.js';
import { apiCall } from './core/api.js';
import { state } from './core/state.js';

const LAYOUT_LABELS = {
  classic: '经典',
  extended: '扩展',
  wide: '五列',
  wasd: 'WASD',
  custom: '自定义',
};

const ANCHOR_LABELS = {
  'bottom-left': '左下',
  'bottom-right': '右下',
  'top-left': '左上',
  'top-right': '右上',
};

const RANGE_FIELDS = [
  { name: 'Scale', key: 'scale', factor: 100, unit: '%' },
  { name: 'Opacity', key: 'opacity', factor: 100, unit: '%' },
  { name: 'Hold', key: 'hold_ms', factor: 1, unit: ' ms' },
];
const COLOR_FIELDS = [
  { name: 'Active', key: 'active_color', defaultHex: '#f3dc72' },
  { name: 'Injected', key: 'injected_color', defaultHex: '#68ddf0' },
  { name: 'Stroke', key: 'stroke_color', defaultHex: '#f3f1e9' },
];
const QUICK_SWATCHES = [
  '#f3dc72', '#ff9f43', '#ff786e', '#f398c8',
  '#b98eff', '#66a3ff', '#62ddeb', '#4ade80',
  '#b7e978', '#f3f1e9', '#94a3b8', '#151922',
];

let settings = null;
let limits = null;
let status = null;
let pollTimer = null;
let pendingPatch = null;
const queuedPatches = new Set();
let patchTimer = null;
let writeTail = Promise.resolve();
let writesPending = 0;
let editRevision = 0;
let activeColorTarget = 'active_color';

function setActiveSeg(selector, attr, value) {
  qa(selector).forEach((btn) => {
    const active = btn.dataset[attr] === value;
    btn.classList.toggle('active', active);
    btn.setAttribute('aria-pressed', String(active));
  });
}

function clampNumber(value, min, max, fallback) {
  const num = Number(value);
  if (!Number.isFinite(num)) return fallback;
  return Math.min(max, Math.max(min, num));
}

function effectiveSettings() {
  return Object.assign({}, settings, ...queuedPatches, pendingPatch);
}

function fieldValue(input, value) {
  if (document.activeElement !== input) input.value = String(value);
}

function updateRangeFill(range, value) {
  const min = Number(range.min || 0);
  const max = Number(range.max || 100);
  const pct = max > min ? ((clampNumber(value, min, max, min) - min) / (max - min)) * 100 : 0;
  range.style.setProperty('--range-pct', pct.toFixed(1) + '%');
}

function normalizeHexColor(raw) {
  const clean = String(raw || '').trim().replace(/^#/, '').toLowerCase();
  if (/^[0-9a-f]{6}$/.test(clean)) return '#' + clean;
  if (/^[0-9a-f]{3}$/.test(clean)) {
    return '#' + clean.split('').map((c) => c + c).join('');
  }
  return null;
}

function keyButton(id, label, selected, keywords = '') {
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'overlay-key-option';
  button.dataset.overlayKey = id;
  if (keywords) button.dataset.overlayKeywords = keywords;
  button.textContent = selected ? label + ' ×' : label;
  if (selected) button.setAttribute('aria-label', '移除 ' + label);
  return button;
}

function filterKeyPicker(panel) {
  const needle = panel.querySelector('[type="search"]').value.trim().toLowerCase();
  let matches = 0;
  for (const wrap of panel.querySelectorAll('.overlay-key-group-wrap')) {
    let visible = false;
    const group = wrap.querySelector('.overlay-key-group');
    for (const button of group.children) {
      const text = `${button.textContent} ${button.dataset.overlayKey} ${button.dataset.overlayKeywords || ''}`;
      const match = text.toLowerCase().includes(needle);
      button.hidden = !match;
      visible ||= match;
      matches += Number(match);
    }
    wrap.hidden = !visible;
  }
  panel.querySelector('[data-key-empty]').hidden = matches > 0;
}

function renderKeyPicker(panel, selected, catalog) {
  const container = panel.querySelector('[data-key-options]');
  const chosen = panel.querySelector('[data-selected-keys]');
  if (!container.childElementCount) {
    for (const kind of [true, false]) {
      const wrap = document.createElement('div');
      wrap.className = 'overlay-key-group-wrap';
      const title = document.createElement('div');
      title.className = 'overlay-key-group-label';
      title.textContent = kind ? '鼠标按键与滚轮' : '键盘按键';
      const group = document.createElement('div');
      group.className = 'overlay-key-group';
      group.setAttribute('role', 'group');
      group.setAttribute('aria-label', kind ? '鼠标' : '键盘');
      for (const { id, label, keywords } of catalog.filter((key) => key.mouse === kind)) {
        group.append(keyButton(id, label, false, keywords));
      }
      wrap.append(title, group);
      container.append(wrap);
    }
    filterKeyPicker(panel);
  }
  const safeSelected = Array.isArray(selected) ? selected : [];
  const signature = JSON.stringify(safeSelected);
  if (panel.dataset.selection === signature) return;
  panel.dataset.selection = signature;
  const ids = new Set(safeSelected);
  const labels = new Map(catalog.map(({ id, label }) => [id, label]));
  for (const button of container.querySelectorAll('[data-overlay-key]')) {
    button.setAttribute('aria-pressed', String(ids.has(button.dataset.overlayKey)));
  }
  chosen.replaceChildren(...safeSelected.map((id) => keyButton(id, labels.get(id) || id, true)));
  panel.querySelector('[data-key-count]').textContent = safeSelected.length + ' 个';
}

function currentLayoutKeys(s) {
  const keys = s.layout === 'custom'
    ? (Array.isArray(s.custom_keys) ? s.custom_keys : [])
    : (limits?.preset_keys?.[s.layout] || []);
  const available = new Set((limits?.keys || [])
    .filter(({ id, mouse }) => !mouse || (s.show_mouse && (s.show_wheel || !id.startsWith('wheel_'))))
    .map(({ id }) => id));
  return keys.filter((key) => available.has(key));
}

function bindKeyPicker(panel) {
  const field = panel.dataset.overlayKeyPicker;
  panel.querySelector('[type="search"]').addEventListener('input', () => filterKeyPicker(panel));
  panel.addEventListener('click', (event) => {
    if (!limits?.keys || !settings) return;
    const key = event.target.closest('[data-overlay-key]')?.dataset.overlayKey;
    const action = event.target.closest('[data-key-action]')?.dataset.keyAction;
    const s = effectiveSettings();
    const selected = Array.isArray(s[field]) ? s[field] : [];
    if (key) {
      const next = selected.includes(key) ? selected.filter((id) => id !== key) : [...selected, key];
      patch({ [field]: next });
    } else if (action === 'clear') {
      patch({ [field]: [] }, { immediate: true });
    } else if (action === 'layout') {
      patch({ [field]: currentLayoutKeys(s) }, { immediate: true });
    } else if (action === 'preset') {
      const preset = limits?.preset_keys?.extended || [];
      patch({ [field]: [...preset] }, { immediate: true });
    }
  });
}

function syncQuickSwatches(s) {
  setActiveSeg('#overlayColorTargetSeg .seg-btn', 'colorTarget', activeColorTarget);
  const currentHex = (s[activeColorTarget] || '').toLowerCase();
  qa('#overlayQuickSwatches .overlay-swatch-chip').forEach((btn) => {
    btn.classList.toggle('active', btn.dataset.swatchColor === currentHex);
  });
}

/** Render current `settings` + `status` into the static markup in index.html. */
function applyToUi() {
  if (!settings) return;
  const s = effectiveSettings();

  const enabled = q('#overlayEnabledSwitch');
  const visible = q('#overlayVisibleSwitch');
  if (enabled) enabled.checked = !!s.enabled;
  if (visible) {
    visible.checked = !!s.visible;
    visible.disabled = !s.enabled;
  }

  setActiveSeg('#overlayLayoutSeg .seg-btn', 'overlayLayout', s.layout);
  setActiveSeg('#overlayThemeSeg .seg-btn', 'overlayTheme', s.theme);
  setActiveSeg('#overlayAnchorSeg .seg-btn', 'overlayAnchor', s.anchor);

  for (const { name, key, factor, unit } of RANGE_FIELDS) {
    const range = q('#overlay' + name + 'Range');
    const input = q('#overlay' + name + 'Value');
    const value = Math.round(s[key] * factor);
    range.value = String(value);
    range.setAttribute('aria-valuetext', String(value) + unit);
    updateRangeFill(range, value);
    fieldValue(input, value);
  }
  q('#overlayCustomColors').hidden = s.theme !== 'custom';
  for (const { name, key, defaultHex } of COLOR_FIELDS) {
    const val = s[key] || defaultHex;
    const picker = q('#overlay' + name + 'Color');
    const hexInput = q('#overlay' + name + 'Hex');
    if (picker) picker.value = val;
    if (hexInput) fieldValue(hexInput, val);
  }
  syncQuickSwatches(s);
  for (const panel of qa('[data-overlay-key-picker]')) {
    const field = panel.dataset.overlayKeyPicker;
    panel.hidden = field === 'custom_keys' ? s.layout !== 'custom' : !s.whitelist_enabled;
    if (!panel.hidden && limits?.keys) renderKeyPicker(panel, s[field], limits.keys);
  }

  const bindSwitch = (selector, value) => {
    const el = q(selector);
    if (el) el.checked = !!value;
  };
  bindSwitch('#overlayWhitelistSwitch', s.whitelist_enabled);
  bindSwitch('#overlayBgSwitch', s.show_bg);
  bindSwitch('#overlayLabelsSwitch', s.show_labels);
  bindSwitch('#overlayMouseSwitch', s.show_mouse);
  bindSwitch('#overlayWheelSwitch', s.show_wheel);
  bindSwitch('#overlayInjSwitch', s.highlight_injected);
  bindSwitch('#overlayClickThroughSwitch', s.click_through);

  const offsetX = q('#overlayOffsetX');
  const offsetY = q('#overlayOffsetY');
  if (offsetX) offsetX.value = String(s.offset_x);
  if (offsetY) offsetY.value = String(s.offset_y);

  applyStatusUi();
}

function makeChip(label, on, text) {
  const span = document.createElement('span');
  span.className = on ? 'overlay-chip on' : 'overlay-chip';
  const dot = document.createElement('span');
  dot.className = 'dot';
  span.appendChild(dot);
  // textContent keeps backend-supplied strings (hook errors, layout names) inert.
  span.appendChild(document.createTextNode(`${label}：${text}`));
  return span;
}

function applyStatusUi() {
  const box = q('#overlayStatusChips');
  const st = status || {};
  const s = settings || {};
  const shown = !!st.window_visible;
  const dragging = !!st.dragging;
  if (box) {
    const hooksOn = !!st.hooks_running;
    const subOn = !!st.subscribed;
    const position =
      s.pos_x != null && s.pos_y != null
        ? '已拖动'
        : ANCHOR_LABELS[s.anchor] || s.anchor || '-';
    box.textContent = '';
    let visibility = shown ? '显示中' : s.enabled && s.visible ? '等待窗口' : '未显示';
    if (s.enabled && s.visible && st.has_visible_keys === false) visibility = '未选显示按键';
    box.appendChild(makeChip('浮层', shown, visibility));
    box.appendChild(makeChip('监听', hooksOn && subOn, hooksOn ? (subOn ? '运行中' : '未订阅') : '未运行'));
    box.appendChild(makeChip('按下', (st.pressed || 0) > 0, `${st.pressed || 0} 键`));
    box.appendChild(makeChip('布局', shown, LAYOUT_LABELS[s.layout] || s.layout || '-'));
    box.appendChild(makeChip('位置', true, position));
    if (st.hook_error) {
      const errChip = makeChip('钩子', false, st.hook_error);
      errChip.style.color = 'var(--destructive)';
      box.appendChild(errChip);
    }
  }

  const dot = q('#navOverlayLiveDot');
  if (dot) dot.hidden = !shown;

  const dragBtn = q('#btnOverlayDrag');
  if (dragBtn) {
    dragBtn.classList.toggle('active', dragging);
    dragBtn.textContent = dragging ? '结束拖动' : '拖动位置';
  }
}

function queueWrite(fn) {
  ++editRevision;
  ++writesPending;
  const task = writeTail.then(fn).finally(() => --writesPending);
  writeTail = task.catch(() => {});
  return task;
}

function flushPatch() {
  clearTimeout(patchTimer);
  patchTimer = null;
  const body = pendingPatch;
  pendingPatch = null;
  if (!body) return;
  queuedPatches.add(body);
  queueWrite(async () => {
    try {
      const res = await apiCall('overlay_update_settings', body);
      if (res.settings) settings = res.settings;
      if (res.status) status = res.status;
    } catch (err) {
      showToast('浮层设置保存失败：' + err.message);
    } finally {
      queuedPatches.delete(body);
      applyToUi();
    }
  });
}

/** Send a settings patch, coalescing slider bursts into one request. */
function patch(changes, { immediate = false } = {}) {
  ++editRevision;
  pendingPatch = { ...pendingPatch, ...changes };
  applyToUi();
  clearTimeout(patchTimer);
  if (immediate) {
    flushPatch();
  } else {
    patchTimer = setTimeout(flushPatch, 140);
  }
}

/** Pull full settings + limits + status from the backend. */
export async function refreshOverlaySettings() {
  const revision = editRevision;
  const res = await apiCall('overlay_get_settings');
  if (revision !== editRevision) return settings;
  settings = res.settings || settings;
  limits = res.limits || limits;
  status = res.status || status;
  applyToUi();
  return settings;
}

/** Cheap status-only refresh used by the polling loop. */
export async function refreshOverlayStatus() {
  if (writesPending || pendingPatch) return status;
  const revision = editRevision;
  const res = await apiCall('overlay_status');
  if (revision !== editRevision) return status;
  const settingsChanged = !settings || status?.settings_revision !== res.status?.settings_revision;
  if (res.settings) settings = res.settings;
  if (res.status) status = res.status;
  if (settingsChanged) applyToUi();
  else applyStatusUi();
  return status;
}

async function withBusy(button, fn) {
  const el = button ? q(button) : null;
  if (el) el.disabled = true;
  try {
    flushPatch();
    await queueWrite(fn);
  } finally {
    if (el) el.disabled = button === '#overlayVisibleSwitch' && !settings?.enabled;
  }
}

export function bindOverlayActions() {
  const enabledSwitch = q('#overlayEnabledSwitch');
  enabledSwitch?.addEventListener('change', () => {
    const checked = enabledSwitch.checked;
    withBusy('#overlayEnabledSwitch', async () => {
      try {
        const res = await apiCall('overlay_set_enabled', checked);
        if (res.settings) settings = res.settings;
        if (res.status) status = res.status;
        applyToUi();
        showToast(enabledSwitch.checked ? '浮层已启用' : '浮层已关闭');
      } catch (err) {
        showToast(`切换失败：${err.message}`);
        enabledSwitch.checked = !enabledSwitch.checked;
      }
    });
  });

  const visibleSwitch = q('#overlayVisibleSwitch');
  visibleSwitch?.addEventListener('change', () => {
    const checked = visibleSwitch.checked;
    withBusy('#overlayVisibleSwitch', async () => {
      try {
        const res = await apiCall('overlay_set_visible', checked);
        if (res.settings) settings = res.settings;
        if (res.status) status = res.status;
        applyToUi();
      } catch (err) {
        showToast(`切换失败：${err.message}`);
        visibleSwitch.checked = !visibleSwitch.checked;
      }
    });
  });

  const layoutSeg = q('#overlayLayoutSeg');
  layoutSeg?.addEventListener('click', (event) => {
    const btn = event.target.closest('[data-overlay-layout]');
    if (!btn) return;
    patch({ layout: btn.dataset.overlayLayout }, { immediate: true });
  });

  const themeSeg = q('#overlayThemeSeg');
  themeSeg?.addEventListener('click', (event) => {
    const btn = event.target.closest('[data-overlay-theme]');
    if (!btn) return;
    patch({ theme: btn.dataset.overlayTheme }, { immediate: true });
  });

  const anchorSeg = q('#overlayAnchorSeg');
  anchorSeg?.addEventListener('click', (event) => {
    const btn = event.target.closest('[data-overlay-anchor]');
    if (!btn) return;
    // Picking an anchor also clears any dragged position so the choice applies.
    patch({ anchor: btn.dataset.overlayAnchor, pos_x: null, pos_y: null }, { immediate: true });
  });

  for (const { name, key, factor, unit } of RANGE_FIELDS) {
    const range = q('#overlay' + name + 'Range');
    const input = q('#overlay' + name + 'Value');
    range.addEventListener('input', () => {
      patch({ [key]: range.valueAsNumber / factor });
    });
    input.addEventListener('input', () => {
      const number = input.valueAsNumber;
      const min = Number(input.min);
      const max = Number(input.max);
      if (Number.isFinite(number) && number >= min && number <= max) {
        const rounded = Math.round(number);
        range.value = String(rounded);
        range.setAttribute('aria-valuetext', String(rounded) + unit);
        updateRangeFill(range, rounded);
      }
    });
    input.addEventListener('change', () => {
      const number = input.valueAsNumber;
      const fallback = Math.round(effectiveSettings()[key] * factor);
      const value = Math.round(clampNumber(number, Number(input.min), Number(input.max), fallback));
      input.value = String(value);
      patch({ [key]: value / factor }, { immediate: true });
    });
    input.addEventListener('keydown', (event) => {
      if (event.key === 'Enter') input.blur();
    });
  }

  for (const { name, key, defaultHex } of COLOR_FIELDS) {
    const picker = q('#overlay' + name + 'Color');
    const input = q('#overlay' + name + 'Hex');
    const selectTarget = () => {
      activeColorTarget = key;
      if (settings) syncQuickSwatches(effectiveSettings());
    };
    picker?.addEventListener('focus', selectTarget);
    input?.addEventListener('focus', selectTarget);
    picker?.addEventListener('input', () => {
      activeColorTarget = key;
      patch({ [key]: picker.value });
    });
    input?.addEventListener('change', () => {
      const normalized = normalizeHexColor(input.value);
      if (!normalized) {
        input.value = effectiveSettings()[key] || defaultHex;
        showToast('请输入十六进制颜色，例如 #f3dc72');
        return;
      }
      input.value = normalized;
      patch({ [key]: normalized }, { immediate: true });
    });
    input?.addEventListener('keydown', (event) => {
      if (event.key === 'Enter') input.blur();
    });
  }

  const swatchBox = q('#overlayQuickSwatches');
  if (swatchBox && !swatchBox.childElementCount) {
    for (const hex of QUICK_SWATCHES) {
      const chip = document.createElement('button');
      chip.type = 'button';
      chip.className = 'overlay-swatch-chip';
      chip.dataset.swatchColor = hex;
      chip.style.backgroundColor = hex;
      chip.title = hex;
      chip.setAttribute('aria-label', '选择颜色 ' + hex);
      swatchBox.append(chip);
    }
    swatchBox.addEventListener('click', (event) => {
      const chip = event.target.closest('[data-swatch-color]');
      if (!chip || !settings) return;
      patch({ [activeColorTarget]: chip.dataset.swatchColor }, { immediate: true });
    });
  }

  q('#overlayColorTargetSeg')?.addEventListener('click', (event) => {
    const btn = event.target.closest('[data-color-target]');
    if (!btn) return;
    activeColorTarget = btn.dataset.colorTarget;
    if (settings) syncQuickSwatches(effectiveSettings());
  });

  q('#btnOverlaySwapColors')?.addEventListener('click', () => {
    if (!settings) return;
    const s = effectiveSettings();
    patch(
      {
        active_color: s.injected_color || '#68ddf0',
        injected_color: s.active_color || '#f3dc72',
      },
      { immediate: true },
    );
  });

  q('#btnOverlayResetColors')?.addEventListener('click', () => {
    patch(
      {
        active_color: '#f3dc72',
        injected_color: '#68ddf0',
        stroke_color: '#f3f1e9',
      },
      { immediate: true },
    );
  });

  qa('[data-overlay-key-picker]').forEach(bindKeyPicker);

  const switchPatch = (selector, key) => {
    q(selector)?.addEventListener('change', (event) => {
      patch({ [key]: event.target.checked }, { immediate: true });
    });
  };
  switchPatch('#overlayWhitelistSwitch', 'whitelist_enabled');
  switchPatch('#overlayBgSwitch', 'show_bg');
  switchPatch('#overlayLabelsSwitch', 'show_labels');
  switchPatch('#overlayMouseSwitch', 'show_mouse');
  switchPatch('#overlayWheelSwitch', 'show_wheel');
  switchPatch('#overlayInjSwitch', 'highlight_injected');
  switchPatch('#overlayClickThroughSwitch', 'click_through');

  const offsetX = q('#overlayOffsetX');
  const offsetY = q('#overlayOffsetY');
  const commitOffsets = () => {
    const min = -4000;
    const max = 4000;
    const x = clampNumber(offsetX?.value, min, max, 40);
    const y = clampNumber(offsetY?.value, min, max, 40);
    patch({ offset_x: Math.round(x), offset_y: Math.round(y) }, { immediate: true });
  };
  offsetX?.addEventListener('change', commitOffsets);
  offsetY?.addEventListener('change', commitOffsets);

  q('#btnOverlayJump')?.addEventListener('click', () =>
    withBusy('#btnOverlayJump', async () => {
      try {
        const res = await apiCall('overlay_jump_to_cursor');
        if (res.status) status = res.status;
        await refreshOverlaySettings();
        showToast('浮层已移到鼠标位置');
      } catch (err) {
        showToast(`定位失败：${err.message}`);
      }
    }),
  );

  q('#btnOverlayDrag')?.addEventListener('click', () =>
    withBusy('#btnOverlayDrag', async () => {
      try {
        const res = status?.dragging
          ? await apiCall('overlay_cancel_move')
          : await apiCall('overlay_begin_move');
        if (res.status) status = res.status;
        await refreshOverlaySettings();
        showToast(status?.dragging ? '按住浮层拖动，松手即保存' : '已结束拖动');
      } catch (err) {
        showToast(`拖动失败：${err.message}`);
      }
    }),
  );

  q('#btnOverlayResetPos')?.addEventListener('click', () =>
    withBusy('#btnOverlayResetPos', async () => {
      try {
        await apiCall('overlay_reset_position');
        await refreshOverlaySettings();
        showToast('已回到锚点位置');
      } catch (err) {
        showToast(`重置位置失败：${err.message}`);
      }
    }),
  );

  q('#btnOverlayRefresh')?.addEventListener('click', () =>
    withBusy('#btnOverlayRefresh', async () => {
      try {
        await refreshOverlaySettings();
        showToast('状态已刷新');
      } catch (err) {
        showToast(`刷新失败：${err.message}`);
      }
    }),
  );

  q('#btnOverlayReset')?.addEventListener('click', () =>
    withBusy('#btnOverlayReset', async () => {
      try {
        const res = await apiCall('overlay_reset_settings');
        if (res.settings) settings = res.settings;
        if (res.status) status = res.status;
        applyToUi();
        showToast('浮层设置已恢复默认');
      } catch (err) {
        showToast(`恢复默认失败：${err.message}`);
      }
    }),
  );

  // Keep the navigation indicator current while the overlay is enabled.
  if (!pollTimer) {
    pollTimer = setInterval(() => {
      if (document.visibilityState !== 'visible') return;
      if (settings && !settings.enabled && state.currentTab !== 'overlay') return;
      refreshOverlayStatus().catch(() => {});
    }, 1200);
  }
}
