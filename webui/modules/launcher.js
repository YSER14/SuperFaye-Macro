import { state, q, showToast, apiCall } from './app-core.js';
import { bindLauncherPluginActions, refreshLauncherPlugins } from './launcher-plugins.js';
import { bindLauncherServerActions, showLauncherServerState } from './launcher-server.js';

const SERVER_LABELS = {
  cn_official: '国服官服',
  bilibili: 'Bilibili 服',
  oversea: '国际服 (Global)',
};

let gameProcesses = null;
let gameActionPending = false;
let statusPending = false;
let perfTick = 0;

function showDiskUsage(disk) {
  const output = q('#launchStatDisk');
  if (!output) return;
  output.textContent = disk?.status === 'scanning' ? '正在统计…'
    : disk?.status === 'deferred' ? '游戏运行中已暂停'
    : disk?.status === 'idle' ? '未统计（点「刷新状态」）'
    : disk?.status === 'ready'
      ? `${(disk.bytes / 1024 ** 3).toFixed(2)} GiB${disk.unreadable ? '（部分）' : ''}` : '—';
  output.title = disk?.status === 'idle' ? '为避免启动器自动遍历上百 GB 的游戏目录，只有手动刷新时才统计'
    : disk?.unreadable ? `${disk.unreadable} 个条目无法读取` : '';
}

const PRIORITY_LABELS = {
  idle: '空闲',
  below_normal: '低于正常',
  normal: '正常',
  above_normal: '高于正常',
  high: '高',
};

function showPerformanceStatus(perf) {
  const output = q('#launcherPerfStatus');
  if (!output) return;
  if (!perf) {
    output.textContent = '';
    return;
  }
  const parts = [];
  if (perf.game_running) parts.push('游戏运行中');
  if (perf.performance_mode === false) parts.push('性能模式已关闭');
  if (perf.priority && perf.game_running) parts.push(`启动器优先级：${PRIORITY_LABELS[perf.priority] || perf.priority}`);
  if (perf.trims) parts.push(`已回收内存 ${perf.trims} 次`);
  if (perf.last_trim_epoch) {
    parts.push(`上次回收 ${new Date(perf.last_trim_epoch * 1000).toLocaleTimeString()}`);
  }
  if (Number.isFinite(perf.cpu_percent) && perf.cpu_percent > 0) {
    parts.push(`启动器 CPU ${perf.cpu_percent.toFixed(1)}%`);
  }
  output.textContent = parts.join(' · ');
}

function showGameProcesses() {
  const button = q('#btnLaunchGameHero');
  if (!button) return;
  const running = !!gameProcesses?.length;
  button.disabled = gameActionPending || gameProcesses === null;
  button.querySelector('.launcher-play-title').textContent = running ? '停止游戏' : '启动游戏';
  q('#launchPlayBadge').textContent = gameActionPending ? '正在处理…' : gameProcesses === null
    ? '正在读取进程状态…'
    : running ? `运行中 · PID ${gameProcesses.map(({ pid }) => pid).join(', ')}` : '未运行';
}

async function pollGameStatus() {
  if (statusPending) return;
  statusPending = true;
  try {
    const { status } = await apiCall('launcher_game_status');
    gameProcesses = status.processes;
    showLauncherServerState(status);
    if (status.game_dir === state.launcherOverview?.config?.game_dir) showDiskUsage(status.disk_usage);
    showGameProcesses();
    if (++perfTick % 5 === 0) {
      apiCall('launcher_performance_action', 'status')
        .then(({ status: perf }) => showPerformanceStatus(perf))
        .catch(() => {});
    }
  } catch (err) {
    q('#launchPlayBadge').textContent = `读取进程状态失败：${err.message}`;
  } finally {
    statusPending = false;
  }
}

function showResolutionPreset() {
  const width = q('#launchScreenWidth').value;
  const height = q('#launchScreenHeight').value;
  const preset = q('#launchResolutionPreset');
  const value = `${width}x${height}`;
  preset.value = !width && !height ? '' : [...preset.options].some(opt => opt.value === value) ? value : 'custom';
}

function applyLauncherData(payload) {
  if (!payload || typeof payload !== 'object') return;
  const overview = payload.overview || payload;
  const cfg = overview.config || {};
  state.launcherOverview = overview;

  const gameDir = String(cfg.game_dir || '').trim();
  const effectivePluginsDir = String(overview.effective_plugins_dir || '').trim();
  const usingCustomPlugins = !!overview.using_custom_plugins_dir;
  const serverId = cfg.selected_server_scheme || 'cn_official';
  const client = overview.client || {};

  const statGameDir = q('#launchStatGameDir');
  if (statGameDir) {
    statGameDir.textContent = gameDir || '未配置（请先选择游戏目录）';
    statGameDir.title = gameDir || '';
  }

  const statServer = q('#launchStatServer');
  if (statServer) {
    statServer.textContent = SERVER_LABELS[client.server] || '未识别';
  }

  q('#launchStatVersion').textContent = client.game_version || '未识别';
  showDiskUsage(overview.disk_usage);

  const subtitle = q('#launchHeroSubtitle');
  if (subtitle) {
    if (!gameDir) {
      subtitle.textContent = '请先在「游戏与切服」自动扫描或选择游戏安装目录。';
    } else if (overview.game_dir_exists === false) {
      subtitle.textContent = `当前配置目录暂不可访问：${gameDir}`;
    } else {
      subtitle.textContent = client.executable ? '普通启动' : '当前目录缺少游戏可执行文件。';
    }
  }

  const toggleListeners = q('#launchAutoListeners');
  if (toggleListeners) toggleListeners.checked = !!cfg.auto_start_macro_listeners;

  const toggleOverlay = q('#launchAutoOverlay');
  if (toggleOverlay) toggleOverlay.checked = !!cfg.auto_show_overlay;

  const postAction = q('#launchPostAction');
  if (postAction) postAction.value = cfg.post_launch || 'none';
  q('#launchExitHint').hidden = postAction.value !== 'exit';

  // Plugins page
  const pluginsBadge = q('#pluginsSourceBadge');
  if (pluginsBadge) {
    pluginsBadge.textContent = usingCustomPlugins ? '外部目录' : '内置目录';
  }
  const pluginsInput = q('#pluginsEffectiveDir');
  if (pluginsInput) {
    pluginsInput.value = effectivePluginsDir;
  }
  q('#launcherIgnorePluginVersion').checked = !!cfg.ignore_plugin_version_guard;

  // Game settings page
  const gameStatusBadge = q('#gameDirStatusBadge');
  if (gameStatusBadge) {
    if (!gameDir) {
      gameStatusBadge.textContent = '未设置';
    } else if (overview.game_dir_exists === false) {
      gameStatusBadge.textContent = '路径无效';
    } else if (client.executable) {
      gameStatusBadge.textContent = '已就绪';
    } else {
      gameStatusBadge.textContent = '缺少可执行文件';
    }
  }
  q('#launcherClientSummary').textContent = client.config_error || [
    client.game_version && `版本 ${client.game_version}`,
    SERVER_LABELS[client.server],
    client.channel != null && `channel=${client.channel}`,
    client.sub_channel != null && `sub_channel=${client.sub_channel}`,
    client.cps && `cps=${client.cps}`,
    client.general_sections > 1 && `已合并 ${client.general_sections} 段 [General]`,
  ].filter(Boolean).join(' · ');

  const gameDirInput = q('#launcherGameDirInput');
  if (gameDirInput) gameDirInput.value = gameDir;

  const customExeInput = q('#launcherCustomExeInput');
  if (customExeInput) customExeInput.value = cfg.custom_game_exe || '';

  const args = cfg.launch_args || {};
  const displayMode = q('#launchDisplayMode');
  if (displayMode) displayMode.value = args.display_mode || 'borderless';

  const screenWidth = q('#launchScreenWidth');
  if (screenWidth) screenWidth.value = args.width ?? '';

  const screenHeight = q('#launchScreenHeight');
  if (screenHeight) screenHeight.value = args.height ?? '';

  const monitorIdx = q('#launchMonitorIdx');
  if (monitorIdx) {
    const monitors = overview.monitors || [];
    monitorIdx.replaceChildren(new Option('使用游戏默认值', ''));
    for (const monitor of monitors) {
      monitorIdx.add(new Option(
        `${monitor.index} · ${monitor.width} × ${monitor.height}${monitor.primary ? '（主屏）' : ''} · ${monitor.device}`,
        monitor.index,
      ));
    }
    if (args.monitor && !monitors.some(({ index }) => index === args.monitor)) {
      monitorIdx.add(new Option(`${args.monitor}（当前未连接）`, args.monitor));
    }
    monitorIdx.value = args.monitor ?? '';
  }
  showResolutionPreset();

  const hdrMode = q('#launchHdrMode');
  if (hdrMode) hdrMode.value = cfg.hdr_mode || 'keep';

  const targetScheme = q('#launchTargetScheme');
  if (targetScheme) targetScheme.value = serverId;
  showLauncherServerState();

  const customArgsEnabled = q('#launchCustomArgsEnabled');
  if (customArgsEnabled) customArgsEnabled.checked = !!args.custom_args_enabled;

  const customArgsInput = q('#launchCustomArgsInput');
  if (customArgsInput) customArgsInput.value = args.custom_args || '';
}

export async function refreshLauncherOverview(refreshSize = false) {
  const res = await apiCall('launcher_get_overview', refreshSize);
  applyLauncherData(res);
  void pollGameStatus();
  void refreshLauncherPlugins(q('[data-tab-page="plugins"]')?.classList.contains('active'));
  return res;
}

async function patchLauncherConfig(patch, toastMsg = '') {
  await apiCall('launcher_update_config', patch);
  await refreshLauncherOverview();
  if (toastMsg) showToast(toastMsg);
}

function parseOptionalInt(inputEl) {
  const raw = String(inputEl?.value ?? '').trim();
  if (!raw) return null;
  const num = Number(raw);
  if (!Number.isInteger(num) || num <= 0) {
    throw new Error('请输入有效的正整数，或留空使用默认值');
  }
  return num;
}

export function bindLauncherActions() {
  bindLauncherPluginActions(patchLauncherConfig, refreshLauncherOverview);
  bindLauncherServerActions(refreshLauncherOverview, patchLauncherConfig);
  showGameProcesses();
  setInterval(() => {
    if (document.visibilityState !== 'visible') return;
    if (q('[data-tab-page="launch"]')?.classList.contains('active')
      || q('[data-tab-page="game_settings"]')?.classList.contains('active')) void pollGameStatus();
  }, 2000);

  q('#btnLaunchGameHero')?.addEventListener('click', async () => {
    if (gameActionPending || gameProcesses === null) return;
    const running = gameProcesses.slice();
    if (!running.length && !state.launcherOverview?.client?.executable) {
      showToast('请先在「游戏与切服」配置游戏安装目录');
      state.switchTab?.('game_settings');
      return;
    }
    if (running.length && !window.confirm(`结束 ${running.map(({ name, pid }) => `${name}（${pid}）`).join('、')}？`)) return;
    gameActionPending = true;
    showGameProcesses();
    try {
      if (running.length) {
        const results = await Promise.allSettled(running.map(({ pid }) => apiCall('launcher_stop_game', pid)));
        const errors = results.filter(result => result.status === 'rejected');
        if (errors.length) throw new Error(errors.map(({ reason }) => reason.message).join('；'));
      } else {
        const launch = await apiCall('launcher_launch_game');
        showToast(launch.warnings?.length ? launch.warnings.join('；') : '游戏已启动');
      }
    } catch (err) {
      showToast(err.message);
    } finally {
      gameActionPending = false;
      await pollGameStatus();
      showGameProcesses();
    }
  });

  q('#btnGoLauncherPlugins')?.addEventListener('click', () => {
    state.switchTab?.('plugins');
  });
  q('#btnGoLauncherGameSettings')?.addEventListener('click', () => {
    state.switchTab?.('game_settings');
  });
  q('#btnQuickGoMacro')?.addEventListener('click', () => {
    state.switchTab?.('macro');
  });
  q('#btnQuickGoEditor')?.addEventListener('click', () => {
    state.switchTab?.('editor');
  });
  q('#btnQuickGoOverlay')?.addEventListener('click', () => {
    state.switchTab?.('overlay');
  });
  q('#btnRefreshLauncherHome')?.addEventListener('click', () => {
    refreshLauncherOverview(true)
      .then(() => showToast('已刷新启动器状态'))
      .catch((err) => showToast(`刷新失败：${err.message}`));
  });

  q('#launchAutoListeners')?.addEventListener('change', (e) => {
    patchLauncherConfig(
      { auto_start_macro_listeners: !!e.target.checked },
      '已更新宏监听联动设置',
    ).catch((err) => showToast(`保存失败：${err.message}`));
  });

  q('#launchAutoOverlay')?.addEventListener('change', (e) => {
    patchLauncherConfig(
      { auto_show_overlay: !!e.target.checked },
      '已更新键鼠浮层联动设置',
    ).catch((err) => showToast(`保存失败：${err.message}`));
  });

  q('#launchPerformanceMode')?.addEventListener('change', (e) => {
    patchLauncherConfig(
      { performance_mode: !!e.target.checked },
      e.target.checked ? '已开启游戏性能模式' : '已关闭游戏性能模式',
    ).catch((err) => showToast(`保存失败：${err.message}`));
  });

  q('#launchGamePriority')?.addEventListener('change', (e) => {
    patchLauncherConfig(
      { game_priority: e.target.value },
      '已更新游戏运行时优先级',
    ).catch((err) => showToast(`保存失败：${err.message}`));
  });

  q('#launchMemoryTrimMinutes')?.addEventListener('change', (e) => {
    const minutes = Number(e.target.value);
    if (!Number.isInteger(minutes) || minutes < 3 || minutes > 60) {
      showToast('内存回收间隔需为 3–60 分钟');
      e.target.value = state.launcherOverview?.config?.memory_trim_minutes ?? 10;
      return;
    }
    patchLauncherConfig(
      { memory_trim_minutes: minutes },
      '已更新内存回收间隔',
    ).catch((err) => showToast(`保存失败：${err.message}`));
  });

  q('#btnTrimMemory')?.addEventListener('click', async ({ currentTarget: button }) => {
    button.disabled = true;
    try {
      const res = await apiCall('launcher_performance_action', 'trim');
      showPerformanceStatus(res?.status);
      showToast('已回收启动器工作集');
    } catch (err) {
      showToast(`内存回收失败：${err.message}`);
    } finally {
      button.disabled = false;
    }
  });

  q('#launchPostAction')?.addEventListener('change', (e) => {
    patchLauncherConfig({ post_launch: e.target.value }, '已更新启动后行为').catch((err) =>
      showToast(`保存失败：${err.message}`),
    );
  });

  q('#btnPickPluginsDir')?.addEventListener('click', async () => {
    try {
      const res = await apiCall('launcher_pick_plugins_dir');
      if (res?.canceled) return;
      await refreshLauncherOverview();
      showToast('已关联外部 Plugins 目录');
    } catch (err) {
      showToast(`选择目录失败：${err.message}`);
    }
  });

  q('#btnResetPluginsDir')?.addEventListener('click', async () => {
    try {
      await apiCall('launcher_reset_plugins_dir');
      await refreshLauncherOverview();
      showToast('已恢复使用内置 Plugins 目录');
    } catch (err) {
      showToast(`恢复失败：${err.message}`);
    }
  });

  q('#btnPickGameDir')?.addEventListener('click', async () => {
    try {
      const res = await apiCall('launcher_pick_game_dir');
      if (res?.canceled) return;
      await refreshLauncherOverview();
      showToast('已保存游戏目录');
    } catch (err) {
      showToast(`选择目录失败：${err.message}`);
    }
  });

  const useScannedDirectory = async (path) => {
    await patchLauncherConfig({ game_dir: path, custom_game_exe: '' }, '已应用扫描到的游戏目录');
    q('#launcherGameMatches').hidden = true;
  };
  q('#btnScanGameDirs')?.addEventListener('click', async ({ currentTarget: button }) => {
    button.disabled = true;
    button.textContent = '正在扫描…';
    const list = q('#launcherScannedGameDir');
    q('#launcherGameMatches').hidden = true;
    try {
      const { matches } = await apiCall('launcher_scan_game_dirs');
      if (matches.length === 1) {
        await useScannedDirectory(matches[0].path);
      } else if (matches.length) {
        list.replaceChildren(...matches.map(({ path, client }) => new Option(
          [SERVER_LABELS[client.server], client.game_version, path].filter(Boolean).join(' · '), path,
        )));
        q('#launcherGameMatches').hidden = false;
      } else {
        showToast('未找到游戏，请手动选择游戏目录');
      }
    } catch (err) {
      showToast(`扫描失败：${err.message}`);
    } finally {
      button.disabled = false;
      button.textContent = '一键自动扫描';
    }
  });
  q('#btnUseScannedGameDir')?.addEventListener('click', () => {
    useScannedDirectory(q('#launcherScannedGameDir').value).catch(err => showToast(err.message));
  });

  q('#btnClearGameDir')?.addEventListener('click', () => {
    patchLauncherConfig({ game_dir: '', custom_game_exe: '' }, '已清除游戏路径').catch((err) =>
      showToast(`清除失败：${err.message}`),
    );
  });

  q('#btnSaveGamePathManual')?.addEventListener('click', () => {
    const gameDir = String(q('#launcherGameDirInput')?.value ?? '').trim();
    const customExe = String(q('#launcherCustomExeInput')?.value ?? '').trim();
    patchLauncherConfig(
      { game_dir: gameDir, custom_game_exe: customExe },
      '已保存游戏路径设置',
    ).catch((err) => showToast(`保存失败：${err.message}`));
  });

  q('#btnSaveLaunchParams')?.addEventListener('click', () => {
    try {
      const width = parseOptionalInt(q('#launchScreenWidth'));
      const height = parseOptionalInt(q('#launchScreenHeight'));
      const monitor = parseOptionalInt(q('#launchMonitorIdx'));
      const patch = {
        hdr_mode: q('#launchHdrMode')?.value || 'keep',
        launch_args: {
          display_mode: q('#launchDisplayMode')?.value || 'borderless',
          width,
          height,
          monitor,
          custom_args_enabled: !!q('#launchCustomArgsEnabled')?.checked,
          custom_args: String(q('#launchCustomArgsInput')?.value ?? '').trim(),
        },
      };
      patchLauncherConfig(patch, '已保存启动参数配置').catch((err) =>
        showToast(`保存失败：${err.message}`),
      );
    } catch (err) {
      showToast(err.message);
    }
  });
  q('#launchScreenWidth')?.addEventListener('input', showResolutionPreset);
  q('#launchScreenHeight')?.addEventListener('input', showResolutionPreset);
  q('#launchResolutionPreset')?.addEventListener('change', ({ target }) => {
    if (target.value === 'custom') {
      q('#launchScreenWidth').focus();
      return;
    }
    const [width = '', height = ''] = target.value.split('x');
    q('#launchScreenWidth').value = width;
    q('#launchScreenHeight').value = height;
  });
}
