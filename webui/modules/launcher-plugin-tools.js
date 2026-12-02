import { apiCall, q, state } from './app-core.js';

let logic = { path: null, value: null, revision: null, error: '' };
let logicPending = false;
let logicSeq = 0;

let outbound = null;
let outboundPending = false;
let outboundTimer = 0;
let outboundRequest = null;

const pluginTool = (action, args) => apiCall('launcher_plugin_tool', action, args ?? {});

export function cleanLogicValue(raw) {
  const value = String(raw ?? '').replace(/^"(.*)"$/, '$1').trim();
  return /^-?\d+$/.test(value) ? String(Number(value)) : '';
}

export function getLogicFrameState() {
  return logic;
}

export function isLogicFramePending() {
  return logicPending;
}

function fallbackLogicPath() {
  return state.launcherOverview?.config?.logic_frame_ini || logic?.path || null;
}

export async function fetchLogicFrameStatus() {
  const seq = ++logicSeq;
  try {
    const { data } = await pluginTool('logic_status');
    if (seq === logicSeq) {
      logic = { path: data?.path ?? null, value: data?.value ?? null, revision: data?.revision ?? null, error: '' };
    }
    return { ok: true, logic };
  } catch (err) {
    if (seq === logicSeq) {
      logic = { path: fallbackLogicPath(), value: null, revision: null, error: err.message };
    }
    return { ok: false, logic, error: err.message };
  }
}

export async function pickLogicFrameFile() {
  if (logicPending) return { busy: true, logic };
  logicPending = true;
  const seq = ++logicSeq;
  try {
    const { data, canceled } = await apiCall('launcher_pick_logic_frame');
    if (!canceled && seq === logicSeq) {
      logic = { path: data?.path ?? null, value: data?.value ?? null, revision: data?.revision ?? null, error: '' };
    }
    return { ok: true, canceled: !!canceled, logic };
  } catch (err) {
    if (seq === logicSeq) {
      logic = { ...logic, error: err.message };
    }
    return { ok: false, canceled: false, logic, error: err.message };
  } finally {
    logicPending = false;
  }
}

export async function saveLogicFrameValue(fpsNumber) {
  if (logicPending) return { busy: true, logic };
  if (!logic?.path || !logic?.revision) {
    return { ok: false, logic, error: '请先读取有效的 LogicFrame.ini' };
  }
  logicPending = true;
  const seq = ++logicSeq;
  try {
    const { data } = await pluginTool('logic_save', {
      value: fpsNumber,
      path: logic.path,
      revision: logic.revision,
    });
    if (seq === logicSeq) {
      logic = { path: data?.path ?? logic.path, value: data?.value ?? null, revision: data?.revision ?? null, error: '' };
    }
    return { ok: true, logic };
  } catch (err) {
    return { ok: false, logic, error: err.message };
  } finally {
    logicPending = false;
  }
}

function renderOutbound() {
  const target = q('#outboundPauseTarget');
  if (!target) return;
  target.value = target.title = outbound?.target ?? '';
  const active = outbound?.phase && outbound.phase !== 'idle';
  q('#btnStartOutboundPause').disabled = outboundPending || active || !outbound?.available;
  q('#btnRestoreOutboundPause').disabled = outboundPending || !active || outbound?.phase === 'restoring';
  q('#outboundPauseSeconds').disabled = outboundPending || active;
  const remaining = Math.ceil(Number(outbound?.remaining_ms ?? 0) / 100) / 10;
  q('#outboundPauseStatus').textContent = outbound?.error
    || (outbound?.phase === 'starting' ? '正在等待管理员权限确认'
      : outbound?.phase === 'restoring' ? '正在恢复连接'
      : outbound?.phase === 'active' ? `出站已阻断 · 剩余 ${remaining.toFixed(1)} 秒`
      : outbound?.available ? '未阻断' : '请先配置游戏客户端');
}

async function outboundAction(action, args) {
  if (outboundRequest) {
    if (action === 'outbound_status' || outboundPending) return;
    await outboundRequest.catch(() => {});
    return outboundAction(action, args);
  }
  clearTimeout(outboundTimer);
  outboundPending = action !== 'outbound_status';
  if (outboundPending) renderOutbound();
  outboundRequest = pluginTool(action, args);
  try {
    const { data } = await outboundRequest;
    outbound = data;
  } catch (err) {
    outbound = { ...outbound, error: err.message };
  } finally {
    outboundRequest = null;
    outboundPending = false;
    renderOutbound();
    if (outbound?.phase && outbound.phase !== 'idle') {
      outboundTimer = setTimeout(() => outboundAction('outbound_status'), 160);
    }
  }
}

export function refreshLauncherPluginTools() {
  const drawer = q('#pluginSystemTools');
  if (!drawer || drawer.hidden) return;
  void outboundAction('outbound_status');
}

export function bindLauncherPluginTools() {
  q('#btnPluginSystemTools')?.addEventListener('click', ({ currentTarget }) => {
    const drawer = q('#pluginSystemTools');
    if (!drawer) return;
    drawer.hidden = !drawer.hidden;
    currentTarget.setAttribute('aria-expanded', String(!drawer.hidden));
    currentTarget.classList.toggle('active', !drawer.hidden);
    refreshLauncherPluginTools();
  });
  q('#btnStartOutboundPause')?.addEventListener('click', () => {
    const seconds = q('#outboundPauseSeconds');
    if (!seconds.reportValidity() || !outbound?.target) return;
    void outboundAction('outbound_start', { duration_ms: Math.round(seconds.valueAsNumber * 1000), target: outbound.target });
  });
  q('#btnRestoreOutboundPause')?.addEventListener('click', () => outboundAction('outbound_restore'));
}
