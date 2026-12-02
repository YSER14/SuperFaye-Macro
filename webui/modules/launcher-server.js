import { apiCall, q, showToast, state } from './app-core.js';

const PHASES = {
  manifest: '正在读取官方清单',
  planning: '正在比对源端与目标端文件',
  ready: '已完成下载预估，等待确认',
  downloading: '正在校验、下载与重组文件',
  sdk: '正在检查和准备渠道 SDK',
  committing: '正在提交客户端文件',
  finalizing: '正在清理事务备份',
  completed: '已完成切服',
  canceled: '已取消',
  failed: '切服失败',
};

const ACTIVE = ['manifest', 'planning', 'ready', 'downloading', 'sdk', 'committing', 'finalizing'];
let serverStatus;
let processes;
let transactionPending = false;
let busy = false;
let polling = false;
let refreshOverview;

function size(bytes) {
  return bytes < 1024 ** 3 ? `${(bytes / 1024 ** 2).toFixed(1)} MiB` : `${(bytes / 1024 ** 3).toFixed(2)} GiB`;
}

function render() {
  const overview = state.launcherOverview;
  const source = overview?.client?.server;
  const target = q('#launchTargetScheme').value;
  const cross = (source === 'oversea') !== (target === 'oversea');
  const phase = serverStatus?.phase;
  const active = ACTIVE.includes(phase);
  const preparing = active && phase !== 'ready';
  const prepare = q('#btnPrepareServerChange');
  q('#launchTargetScheme').disabled = busy || active;
  prepare.textContent = cross && source ? '预估跨端转换' : '切换服务器';
  prepare.disabled = busy || active || transactionPending || !processes || !!processes.length || !source || source === target;
  q('#btnApplyServerChange').hidden = phase !== 'ready';
  q('#btnApplyServerChange').disabled = busy || !!processes?.length;
  q('#btnCancelServerChange').hidden = !active || phase === 'finalizing';
  q('#btnCancelServerChange').disabled = busy || !!serverStatus?.cancel_requested;
  q('#btnRecoverServerChange').hidden = !transactionPending || active;
  q('#btnRecoverServerChange').disabled = busy || !!processes?.length;
  const status = q('#launcherServerPhase');
  status.textContent = [
    serverStatus?.cancel_requested ? '正在取消，等待安全停止…' : PHASES[phase],
    phase !== 'canceled' && serverStatus?.message,
    !active && transactionPending && '检测到需要恢复的事务',
    !active && !!processes?.length && '请先关闭游戏',
  ].filter(Boolean).join(' · ') || '—';
  const progress = q('#launcherServerProgress');
  progress.hidden = !preparing;
  if (serverStatus?.total_chunks && ['downloading', 'sdk', 'committing'].includes(phase)) {
    progress.max = serverStatus.total_chunks;
    progress.value = serverStatus.completed_chunks;
  } else {
    progress.removeAttribute('value');
  }
  const numbers = q('#launcherServerNumbers');
  numbers.hidden = !serverStatus?.total_chunks || !['ready', 'downloading', 'sdk', 'committing'].includes(phase);
  numbers.textContent = phase === 'ready'
    ? `版本 ${serverStatus.version} · 预计下载 ${size(serverStatus.estimate_bytes)} · 预计暂存 ${size(serverStatus.stage_bytes)}（渠道 SDK 另计）`
    : serverStatus ? [
      `已校验块 ${serverStatus.completed_chunks}/${serverStatus.total_chunks}`,
      `已下载 ${size(serverStatus.downloaded_bytes)} / 预计 ${size(serverStatus.estimate_bytes)}`,
      serverStatus.bytes_per_second && `${size(serverStatus.bytes_per_second)}/s`,
    ].filter(Boolean).join(' · ') : '';
}

export function showLauncherServerState(status) {
  if (status) {
    processes = status.processes;
    transactionPending = status.server_transaction_pending;
  } else {
    transactionPending = !!state.launcherOverview?.server_transaction_pending;
  }
  render();
}

async function updateStatus(status) {
  const changed = status.phase !== serverStatus?.phase;
  serverStatus = status;
  render();
  if (changed && status.phase === 'completed') {
    await refreshOverview(true);
    showToast('已完成切服');
  }
}

async function poll() {
  if (polling || busy) return;
  if (!ACTIVE.includes(serverStatus?.phase)
    && !q('[data-tab-page="game_settings"]')?.classList.contains('active')) return;
  polling = true;
  try {
    const { status } = await apiCall('launcher_server_action', 'status');
    await updateStatus(status);
  } catch (err) {
    q('#launcherServerPhase').textContent = err.message;
  } finally {
    polling = false;
  }
}

async function serverAction(action, target) {
  if (busy) return;
  busy = true;
  render();
  try {
    const { status } = await apiCall('launcher_server_action', action, target);
    await updateStatus(status);
    if (action === 'recover') {
      await refreshOverview(true);
      showToast('事务已恢复');
    }
  } catch (err) {
    showToast(err.message);
  } finally {
    busy = false;
    render();
  }
}

export function bindLauncherServerActions(refresh, patchConfig) {
  refreshOverview = refresh;
  setInterval(() => {
    if (document.visibilityState !== 'visible') return;
    if (!q('[data-tab-page="launch"]')?.classList.contains('active')
      && !q('[data-tab-page="game_settings"]')?.classList.contains('active')) return;
    void poll();
  }, 1000);
  q('#launchTargetScheme').addEventListener('change', ({ target }) => {
    patchConfig({ selected_server_scheme: target.value }).catch(err => showToast(err.message));
    render();
  });
  q('#btnPrepareServerChange').addEventListener('click', () => {
    const select = q('#launchTargetScheme');
    const source = state.launcherOverview?.client?.server;
    const cross = (source === 'oversea') !== (select.value === 'oversea');
    if (cross || window.confirm(`将当前游戏目录切换为${select.selectedOptions[0].textContent}？`)) {
      void serverAction('prepare', select.value);
    }
  });
  q('#btnApplyServerChange').addEventListener('click', () => {
    if (window.confirm('开始下载、校验并替换当前目录的客户端文件？')) void serverAction('apply');
  });
  q('#btnCancelServerChange').addEventListener('click', () => serverAction('cancel'));
  q('#btnRecoverServerChange').addEventListener('click', () => serverAction('recover'));
}
