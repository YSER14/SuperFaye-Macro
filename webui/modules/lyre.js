// 原神弹琴 · 页签控制器
//
// 后端接口（src/bridge/lyre_api.rs → LyreService）统一返回 {ok:true,...}，
// 这里只做四件事：
//   1. 渲染曲库列表、当前曲目的 21 键键盘 / 时间轴 / 统计
//   2. 把用户操作翻译成 lyre_* 调用（导入、去重、播放、参数保存）
//   3. 页签激活或播放中每 250ms 拉一次 lyre_status
//   4. 试听：本机 Web Audio 合成（lyre-audio.js），不发送按键，随时可用
//   5. 任何失败 → toast + 日志条目，页面绝不白屏

import { apiCall } from './core/api.js';
import { showToast, q, qa } from './core/dom.js';
import { tr, onLanguageChange } from './core/i18n.js';
import { openConfirmDialog, openCustomDialog } from './core/dialog.js';
import { state } from './core/state.js';
import { createLyrePreview, isPreviewSupported } from './lyre-audio.js';

const POLL_MS = 250;
const MAX_LOG = 200;
const SAVE_DEBOUNCE_MS = 420;
const TIMELINE_BUCKETS = 240;
const MAX_DRAW_EVENTS = 2000;
const TIMELINE_HEIGHT = 56;

const preview = createLyrePreview();

// 键位表与后端 model.rs 的 ROWS = ["ZXCVBNM", "ASDFGHJ", "QWERTYU"] 一致：
// 八度 0 = 低音、1 = 中音、2 = 高音；每行 7 个音 degree 1..7。
const KEY_ROWS = [
  { octave: 2, label: '高音', keys: 'QWERTYU' },
  { octave: 1, label: '中音', keys: 'ASDFGHJ' },
  { octave: 0, label: '低音', keys: 'ZXCVBNM' },
];
const SOLFEGE = ['do', 're', 'mi', 'fa', 'so', 'la', 'ti'];
const SOURCE_LABELS = { builtin: '内置', import: '导入', midi: 'MIDI', text: '简谱' };

const ui = {
  bound: false,
  songs: [],
  dir: '',
  filter: '',
  selectedId: '',
  song: null,
  songTempo: 0,
  density: null,
  durationBaseMs: 0,
  settings: null,
  followSong: true,
  playing: false,
  status: null,
  progress: 0,
  previewing: false,
  previewIndex: 0,
  previewTotal: 0,
  previewElapsed: 0,
  previewDuration: 0,
  previewNotice: '',
  pollTimer: null,
  pollBusy: false,
  stopRequested: false,
  saveTimer: null,
  saveSeq: 0,
};

// ── 小工具 ────────────────────────────────────────────────────────────────

function num(value, fallback) {
  const n = Number(value);
  return Number.isFinite(n) ? n : fallback;
}

function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}

function formatMs(ms) {
  const total = Math.max(0, Math.round(num(ms, 0)));
  const minutes = Math.floor(total / 60000);
  const seconds = Math.floor((total % 60000) / 1000);
  return `${minutes}:${String(seconds).padStart(2, '0')}`;
}

function nowClock() {
  try {
    return new Date().toLocaleTimeString('zh-CN', { hour12: false });
  } catch {
    return new Date().toISOString().slice(11, 19);
  }
}

// ── 日志 ──────────────────────────────────────────────────────────────────

function updateLogCount() {
  const badge = q('#lyreLogCount');
  const host = q('#lyreLog');
  if (badge && host) badge.textContent = String(host.childElementCount);
}

function lyreLog(kind, text) {
  const host = q('#lyreLog');
  if (!host) return;
  const atBottom = host.scrollHeight - host.scrollTop - host.clientHeight < 28;
  const line = document.createElement('div');
  line.className = `lyre-log-line lyre-log-${kind || 'info'}`;

  const time = document.createElement('span');
  time.className = 'lyre-log-time';
  time.textContent = nowClock();

  const msg = document.createElement('span');
  msg.className = 'lyre-log-msg';
  msg.textContent = String(text == null ? '' : text);

  line.append(time, msg);
  host.appendChild(line);
  while (host.childElementCount > MAX_LOG) {
    const first = host.firstElementChild;
    if (!first) break;
    first.remove();
  }
  if (atBottom) host.scrollTop = host.scrollHeight;
  updateLogCount();
}

/** 统一错误处理：toast + 日志，附带接口原始信息。 */
function fail(messageKey, err) {
  const detail = err && err.message ? String(err.message) : String(err == null ? '' : err);
  const text = tr(messageKey, { err: detail });
  showToast(text);
  lyreLog('error', text);
}

// ── 键盘 ──────────────────────────────────────────────────────────────────

function buildKeyboard() {
  const host = q('#lyreKeyboard');
  if (!host || host.childElementCount) return;
  for (const row of KEY_ROWS) {
    const rowEl = document.createElement('div');
    rowEl.className = 'lyre-key-row';

    const rowLabel = document.createElement('span');
    rowLabel.className = 'lyre-key-row-label';
    rowLabel.textContent = row.label;
    rowEl.appendChild(rowLabel);

    for (let i = 0; i < row.keys.length; i += 1) {
      const key = row.keys[i];
      const keyEl = document.createElement('span');
      keyEl.className = 'lyre-key';
      keyEl.dataset.lyreKey = key;
      keyEl.dataset.lyreOctave = String(row.octave);
      keyEl.setAttribute('role', 'img');
      keyEl.setAttribute('aria-label', `${row.label} ${SOLFEGE[i]}`);

      const letter = document.createElement('span');
      letter.className = 'lyre-key-letter';
      letter.textContent = key;

      const note = document.createElement('span');
      note.className = 'lyre-key-note';
      note.textContent = SOLFEGE[i];

      keyEl.append(letter, note);
      rowEl.appendChild(keyEl);
    }
    host.appendChild(rowEl);
  }
}

function applyKeys(keys) {
  const active = new Set((Array.isArray(keys) ? keys : []).map((key) => String(key).toUpperCase()));
  qa('#lyreKeyboard .lyre-key').forEach((el) => {
    const key = String(el.dataset.lyreKey || '').toUpperCase();
    el.classList.toggle('is-active', active.has(key));
  });
}

// ── 时间轴 canvas ─────────────────────────────────────────────────────────

function readColors(el) {
  const cs = getComputedStyle(el);
  const pick = (name, fallback) => cs.getPropertyValue(name).trim() || fallback;
  return {
    track: pick('--secondary', '#141414'),
    bar: pick('--muted-foreground', '#9a9a9a'),
    accent: pick('--primary', '#ffffff'),
    border: pick('--border', '#262626'),
  };
}

function renderTimeline() {
  const canvas = q('#lyreTimeline');
  if (!canvas) return;
  let ctx = null;
  try {
    ctx = canvas.getContext('2d');
  } catch {
    ctx = null;
  }
  if (!ctx) return;

  const cssWidth = Math.max(160, Math.round(canvas.clientWidth || canvas.parentElement?.clientWidth || 480));
  const cssHeight = TIMELINE_HEIGHT;
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const widthPx = Math.round(cssWidth * dpr);
  const heightPx = Math.round(cssHeight * dpr);
  if (canvas.width !== widthPx || canvas.height !== heightPx) {
    canvas.width = widthPx;
    canvas.height = heightPx;
    canvas.style.height = `${cssHeight}px`;
  }
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, cssWidth, cssHeight);

  const colors = readColors(canvas);

  ctx.fillStyle = colors.track;
  ctx.fillRect(0, 0, cssWidth, cssHeight);

  const density = ui.density;
  if (density && density.values && density.values.length) {
    const values = density.values;
    const barWidth = cssWidth / values.length;
    ctx.globalAlpha = 0.55;
    ctx.fillStyle = colors.bar;
    for (let i = 0; i < values.length; i += 1) {
      const h = Math.round(values[i] * (cssHeight - 10));
      if (h <= 0) continue;
      ctx.fillRect(i * barWidth, cssHeight - 4 - h, Math.max(1, barWidth - 0.6), h);
    }
    ctx.globalAlpha = 1;
  }

  const progress = clamp(num(ui.progress, 0), 0, 1);
  if (progress > 0) {
    ctx.globalAlpha = 0.2;
    ctx.fillStyle = colors.accent;
    ctx.fillRect(0, 0, cssWidth * progress, cssHeight);
    ctx.globalAlpha = 1;
    ctx.fillStyle = colors.accent;
    ctx.fillRect(Math.max(0, cssWidth * progress - 1), 0, 2, cssHeight);
  }

  ctx.strokeStyle = colors.border;
  ctx.lineWidth = 1;
  ctx.strokeRect(0.5, 0.5, cssWidth - 1, cssHeight - 1);
}

function computeDensity(events) {
  const list = Array.isArray(events) ? events : [];
  const buckets = new Float32Array(TIMELINE_BUCKETS);
  const total = Math.max(1, ui.durationBaseMs);
  const step = Math.max(1, Math.ceil(list.length / MAX_DRAW_EVENTS));
  let drawn = 0;
  for (let i = 0; i < list.length; i += step) {
    const event = list[i];
    const t = num(event && event.t, 0);
    const notes = Array.isArray(event && event.n) ? event.n.length : 1;
    const index = clamp(Math.floor((t / total) * (TIMELINE_BUCKETS - 1)), 0, TIMELINE_BUCKETS - 1);
    buckets[index] += Math.max(1, notes);
    drawn += 1;
  }
  let peak = 0;
  for (let i = 0; i < buckets.length; i += 1) peak = Math.max(peak, buckets[i]);
  if (peak > 0) {
    for (let i = 0; i < buckets.length; i += 1) buckets[i] /= peak;
  }
  ui.density = { values: buckets, sampled: step > 1, step, drawn, events: list.length };
}

// ── 参数读写 ──────────────────────────────────────────────────────────────

function readBpm() {
  const input = q('#lyreBpmNumber');
  return clamp(Math.round(num(input && input.value, 100)), 20, 300);
}

function readTranspose() {
  const input = q('#lyreTransposeRange');
  return clamp(Math.round(num(input && input.value, 0)), -2, 2);
}

function readHold() {
  const input = q('#lyreHoldNumber');
  return clamp(Math.round(num(input && input.value, 60)), 10, 500);
}

function readDelay() {
  const input = q('#lyreDelayNumber');
  const raw = num(input && input.value, 3);
  return clamp(Math.round(raw * 10) / 10, 0, 10);
}

function readStagger() {
  const input = q('#lyreStaggerNumber');
  return clamp(Math.round(num(input && input.value, 4)), 0, 50);
}

function readLoop() {
  const input = q('#lyreLoopSwitch');
  return Boolean(input && input.checked);
}

function readFocus() {
  const input = q('#lyreFocusSwitch');
  return Boolean(input && input.checked);
}

function normalizeSettings(raw) {
  const s = raw || {};
  return {
    bpm: num(s.bpm, 0),
    transpose: clamp(Math.round(num(s.transpose, 0)), -2, 2),
    hold_ms: clamp(Math.round(num(s.hold_ms, 60)), 10, 500),
    delay_s: clamp(Math.round(num(s.delay_s, 3) * 10) / 10, 0, 10),
    loop: Boolean(s.loop),
    require_focus: s.require_focus !== false,
    stagger_ms: clamp(Math.round(num(s.stagger_ms, 4)), 0, 50),
  };
}

function setBpmControls(bpm) {
  const value = clamp(Math.round(num(bpm, 100)), 20, 300);
  const range = q('#lyreBpmRange');
  const number = q('#lyreBpmNumber');
  if (range) range.value = String(value);
  if (number) number.value = String(value);
}

function syncTransposeLabel() {
  const el = q('#lyreTransposeValue');
  if (!el) return;
  const value = readTranspose();
  el.textContent = value === 0 ? tr('标准') : value > 0 ? `+${value}` : String(value);
}

function applySettingsToUi() {
  const s = ui.settings || normalizeSettings({});
  setBpmControls(s.bpm > 0 ? s.bpm : (ui.songTempo || 100));
  const transpose = q('#lyreTransposeRange');
  if (transpose) transpose.value = String(s.transpose);
  const pairs = [
    ['#lyreHoldRange', '#lyreHoldNumber', s.hold_ms],
    ['#lyreDelayRange', '#lyreDelayNumber', s.delay_s],
    ['#lyreStaggerRange', '#lyreStaggerNumber', s.stagger_ms],
  ];
  for (const [rangeId, numberId, value] of pairs) {
    const range = q(rangeId);
    const number = q(numberId);
    if (range) range.value = String(value);
    if (number) number.value = String(value);
  }
  const loop = q('#lyreLoopSwitch');
  if (loop) loop.checked = s.loop;
  const focus = q('#lyreFocusSwitch');
  if (focus) focus.checked = s.require_focus;
  syncTransposeLabel();
}

function setSettingsState(text) {
  const el = q('#lyreSettingsState');
  if (el) el.textContent = text;
}

function scheduleSave() {
  if (!ui.settings) return;
  if (ui.saveTimer) window.clearTimeout(ui.saveTimer);
  ui.saveTimer = window.setTimeout(() => {
    ui.saveTimer = null;
    void saveSettings();
  }, SAVE_DEBOUNCE_MS);
  setSettingsState(tr('保存中…'));
}

async function saveSettings() {
  if (!ui.settings) return;
  const payload = Object.assign({}, ui.settings);
  const seq = ++ui.saveSeq;
  try {
    const res = await apiCall('lyre_save_settings', payload);
    if (seq !== ui.saveSeq) return;
    if (res && res.settings) ui.settings = normalizeSettings(res.settings);
    setSettingsState(tr('已保存'));
  } catch (err) {
    if (seq !== ui.saveSeq) return;
    setSettingsState(tr('保存失败'));
    fail('保存演奏设置失败：{err}', err);
  }
}

// ── 曲目 ──────────────────────────────────────────────────────────────────

function selectedMeta() {
  return ui.songs.find((song) => song.id === ui.selectedId) || null;
}

function durationBaseFor(meta) {
  return num(meta && meta.duration_ms, 0);
}

function songSecondsAt(meta, bpm) {
  const base = durationBaseFor(meta);
  if (base <= 0) return 0;
  return (base / 1000) * 60 / Math.max(1, bpm);
}

function durationAt(bpm) {
  if (ui.durationBaseMs <= 0) return 0;
  return (ui.durationBaseMs / 1000) * 60 / Math.max(1, bpm);
}

function countOutOfRange(events, transpose) {
  const list = Array.isArray(events) ? events : [];
  let count = 0;
  for (const event of list) {
    const notes = Array.isArray(event && event.n) ? event.n : [];
    for (const note of notes) {
      if (!Array.isArray(note) || note.length < 2) continue;
      const octave = num(note[0], 0) + transpose;
      const degree = num(note[1], 0);
      if (degree < 1 || degree > 7 || octave < 0 || octave > 2) count += 1;
    }
  }
  return count;
}

function songRowNode(song) {
  const row = document.createElement('button');
  row.type = 'button';
  row.className = 'lyre-song-row';
  row.dataset.lyreSongId = String(song.id || '');
  const active = song.id === ui.selectedId;
  row.classList.toggle('active', active);
  if (active) row.setAttribute('aria-current', 'true');

  const head = document.createElement('span');
  head.className = 'lyre-song-head';

  const title = document.createElement('span');
  title.className = 'lyre-song-title';
  title.textContent = song.title || tr('未命名曲目');
  title.title = song.title || '';
  head.appendChild(title);

  const origin = String(song.origin || song.source || '');
  if (origin) {
    const chip = document.createElement('span');
    chip.className = `lyre-chip lyre-chip-${origin === 'builtin' ? 'builtin' : 'import'}`;
    chip.textContent = tr(SOURCE_LABELS[origin] || origin);
    head.appendChild(chip);
  }
  const warnings = Array.isArray(song.warnings) ? song.warnings : [];
  if (warnings.length) {
    const warn = document.createElement('span');
    warn.className = 'lyre-chip lyre-chip-warn';
    warn.textContent = tr('警告 {n}', { n: String(warnings.length) });
    warn.title = warnings.join('\n');
    head.appendChild(warn);
  }

  const meta = document.createElement('span');
  meta.className = 'lyre-song-meta';
  const notes = num(song.note_count, 0);
  const seconds = songSecondsAt(song, num(song.tempo, 60) || 60);
  meta.textContent = tr('{notes} 音符 · {dur}', {
    notes: String(notes),
    dur: formatMs(seconds * 1000),
  });

  row.append(head, meta);
  return row;
}

function renderSongList() {
  const host = q('#lyreSongList');
  if (!host) return;
  const needle = ui.filter.trim().toLowerCase();
  const rows = ui.songs.filter((song) => {
    if (!needle) return true;
    const hay = `${song.title || ''} ${song.source_file || ''}`.toLowerCase();
    return hay.includes(needle);
  });
  host.replaceChildren(...rows.map(songRowNode));

  const badge = q('#lyreSongCount');
  if (badge) badge.textContent = tr('{n} 首', { n: String(ui.songs.length) });

  const empty = q('#lyreSongEmpty');
  if (empty) {
    empty.hidden = rows.length > 0;
    empty.textContent = ui.songs.length
      ? tr('没有匹配「{q}」的曲目', { q: ui.filter.trim() })
      : tr('曲库是空的，先导入 MIDI 或粘贴简谱');
  }
}

function renderStats() {
  const notesEl = q('#lyreStatNotes');
  const durationEl = q('#lyreStatDuration');
  const tempoEl = q('#lyreStatTempo');
  if (!ui.song) {
    if (notesEl) notesEl.textContent = '—';
    if (durationEl) durationEl.textContent = '—';
    if (tempoEl) tempoEl.textContent = '—';
    const info = q('#lyreTimelineInfo');
    if (info) info.textContent = '—';
    return;
  }
  const events = Array.isArray(ui.song.events) ? ui.song.events : [];
  let notes = 0;
  for (const event of events) notes += Array.isArray(event && event.n) ? event.n.length : 0;
  const bpm = readBpm();
  if (notesEl) notesEl.textContent = String(notes);
  if (durationEl) durationEl.textContent = formatMs(durationAt(bpm) * 1000);
  if (tempoEl) tempoEl.textContent = String(Math.round(bpm));

  const info = q('#lyreTimelineInfo');
  if (info) {
    const parts = [
      tr('{n} 事件', { n: String(events.length) }),
      tr('时长 {dur}', { dur: formatMs(durationAt(bpm) * 1000) }),
    ];
    if (ui.density && ui.density.sampled) {
      parts.push(tr('抽样绘制 {drawn}/{n}', {
        drawn: String(ui.density.drawn),
        n: String(events.length),
      }));
    }
    info.textContent = parts.join(' · ');
  }
}

function renderClampHint() {
  const el = q('#lyreClampHint');
  if (!el) return;
  if (!ui.song) {
    el.hidden = true;
    el.textContent = '';
    return;
  }
  const count = countOutOfRange(ui.song.events, readTranspose());
  if (count > 0) {
    el.hidden = false;
    el.textContent = tr('当前八度设置下有 {n} 个音符超出 21 键范围，会自动夹到最近的八度。', { n: String(count) });
  } else {
    el.hidden = true;
    el.textContent = '';
  }
}

function renderSongHeader() {
  const song = ui.song;
  const meta = selectedMeta();

  const titleEl = q('#lyreSongTitle');
  if (titleEl) titleEl.textContent = (song && song.title) || (meta && meta.title) || tr('未选择曲目');

  const sourceEl = q('#lyreSongSourceBadge');
  if (sourceEl) {
    const origin = String((meta && meta.origin) || (song && song.origin) || '');
    if (origin) {
      sourceEl.hidden = false;
      sourceEl.className = `lyre-chip lyre-chip-${origin === 'builtin' ? 'builtin' : 'import'}`;
      sourceEl.textContent = tr(SOURCE_LABELS[origin] || origin);
    } else {
      sourceEl.hidden = true;
      sourceEl.textContent = '';
      sourceEl.className = 'lyre-chip';
    }
  }

  const warnEl = q('#lyreSongWarnBadge');
  if (warnEl) {
    const warnings = Array.isArray(meta && meta.warnings)
      ? meta.warnings
      : (Array.isArray(song && song.warnings) ? song.warnings : []);
    if (warnings.length) {
      warnEl.hidden = false;
      warnEl.textContent = tr('{n} 条警告', { n: String(warnings.length) });
      warnEl.title = warnings.join('\n');
    } else {
      warnEl.hidden = true;
      warnEl.textContent = '';
      warnEl.removeAttribute('title');
    }
  }

  const subEl = q('#lyreSongSubtitle');
  if (subEl) {
    if (!song) {
      subEl.textContent = tr('从左侧曲库选择一首曲目，或先导入 MIDI / 简谱。');
    } else {
      const file = String((meta && meta.source_file) || '');
      subEl.textContent = file
        ? tr('文件：{file}', { file })
        : tr('曲目已载入，可直接开始演奏。');
    }
  }

  renderClampHint();
}

function clearSong() {
  ui.song = null;
  ui.density = null;
  ui.durationBaseMs = 0;
  ui.progress = 0;
  renderSongHeader();
  renderStats();
  applyKeys([]);
  renderTimeline();
}

async function loadSong(id) {
  if (!id) {
    clearSong();
    return;
  }
  if (ui.previewing) stopPreview();
  try {
    const res = await apiCall('lyre_get_song', id);
    const song = (res && res.song) || null;
    if (!song) {
      clearSong();
      return;
    }
    ui.song = song;
    ui.songTempo = num(song.tempo, 100) || 100;

    const events = Array.isArray(song.events) ? song.events : [];
    let maxMs = 0;
    for (const event of events) {
      maxMs = Math.max(maxMs, num(event && event.t, 0) + num(event && event.d, 0));
    }
    const meta = selectedMeta();
    ui.durationBaseMs = Math.max(maxMs, durationBaseFor(meta));
    if (ui.followSong) setBpmControls(ui.songTempo);

    ui.progress = 0;
    computeDensity(events);
    renderSongHeader();
    renderStats();
    applyKeys([]);
    renderTimeline();
  } catch (err) {
    fail('读取曲目失败：{err}', err);
    clearSong();
  }
}

async function selectSong(id) {
  const next = String(id || '');
  if (!next) return;
  ui.selectedId = next;
  renderSongList();
  await loadSong(next);
}

async function refreshSongs() {
  try {
    const res = await apiCall('lyre_list_songs');
    ui.songs = Array.isArray(res && res.songs) ? res.songs : [];
    ui.dir = String((res && res.dir) || '');
    const dirEl = q('#lyreLibraryDir');
    if (dirEl) dirEl.textContent = ui.dir ? tr('曲库目录：{dir}', { dir: ui.dir }) : '';
    if (!ui.songs.some((song) => song.id === ui.selectedId)) ui.selectedId = '';
    renderSongList();
  } catch (err) {
    fail('读取曲库失败：{err}', err);
  }
}

// ── 播放状态 ──────────────────────────────────────────────────────────────

function renderPlayState() {
  const st = ui.status || {};
  const textEl = q('#lyrePlayText');
  const dotEl = q('#lyrePlayDot');
  const stopBtn = q('#lyreBtnStop');
  const playBtn = q('#lyreBtnPlay');
  const previewBtn = q('#lyreBtnPreview');
  const playing = Boolean(st.playing);
  const waiting = Boolean(st.waiting);

  let line = tr('未播放');
  if (ui.previewing) {
    line = `${tr('试听中')} ${ui.previewIndex}/${ui.previewTotal}`
      + ` · ${formatMs(ui.previewElapsed)} / ${formatMs(ui.previewDuration)}`;
  } else if (playing) {
    const countdown = num(st.countdown_ms, 0);
    if (waiting) {
      line = tr('等待切换到游戏窗口…（切到游戏后自动开始）');
    } else if (countdown > 0) {
      line = tr('倒计时 {sec} 秒', { sec: (countdown / 1000).toFixed(1) });
    } else {
      line = `${tr('演奏中')} ${num(st.index, 0)}/${num(st.total, 0)} · `
        + `${formatMs(st.elapsed_ms)} / ${formatMs(st.duration_ms)}`;
      if (st.message) line += ` · ${st.message}`;
    }
  } else if (st.message) {
    line = String(st.message);
  } else if (num(st.total, 0) > 0) {
    line = tr('已停止');
  }
  // 试听刚结束时优先显示试听结论，避免残留上一次演奏的取消/完成文案。
  if (!playing && !ui.previewing && ui.previewNotice) line = ui.previewNotice;

  if (textEl) textEl.textContent = line;
  if (dotEl) dotEl.classList.toggle('is-playing', playing || ui.previewing);
  // 停止按钮始终可点：没在演奏时点一下只会记录一条日志，
  // 绝不能再因为轮询晚到而变成灰按钮（那正是「停止失效」的旧症状）。
  if (stopBtn) {
    stopBtn.disabled = false;
    stopBtn.classList.toggle('is-idle', !playing && !ui.previewing);
  }
  if (playBtn) {
    playBtn.disabled = playing || ui.previewing;
    playBtn.setAttribute('aria-busy', String(playing));
  }
  if (previewBtn) {
    previewBtn.textContent = ui.previewing ? tr('停止试听') : tr('试听');
    previewBtn.classList.toggle('is-on', ui.previewing);
    previewBtn.setAttribute('aria-pressed', String(ui.previewing));
    previewBtn.disabled = playing;
  }
}

function applyStatus(status) {
  const st = status || {};
  const wasPlaying = ui.playing;
  ui.status = st;
  ui.playing = Boolean(st.playing);
  ui.progress = ui.previewing ? ui.progress : (num(st.duration_ms, 0) > 0
    ? clamp(num(st.elapsed_ms, 0) / num(st.duration_ms, 0), 0, 1)
    : 0);

  // 试听期间由试听回调驱动界面，不让轮询覆盖进度与键盘高亮。
  if (ui.previewing) return;

  renderPlayState();
  applyKeys(Array.isArray(st.keys) ? st.keys : []);
  renderTimeline();

  if (wasPlaying && !ui.playing) {
    if (ui.stopRequested) {
      // 停止按钮自己已经写过日志，这里不再重复「演奏结束」。
      ui.stopRequested = false;
    } else if (st.title) {
      lyreLog('ok', tr('演奏结束：{title}', { title: st.title }));
    } else {
      lyreLog('ok', tr('演奏结束'));
    }
    if (state.currentTab !== 'lyre') stopPolling();
  }
}

function ensurePolling() {
  if (ui.pollTimer) {
    void pollStatus();
    return;
  }
  ui.pollTimer = window.setInterval(() => {
    void pollStatus();
  }, POLL_MS);
  void pollStatus();
}

function stopPolling() {
  if (!ui.pollTimer) return;
  window.clearInterval(ui.pollTimer);
  ui.pollTimer = null;
}

async function pollStatus() {
  if (state.currentTab !== 'lyre' && !ui.playing) {
    stopPolling();
    return;
  }
  if (ui.pollBusy) return;
  ui.pollBusy = true;
  try {
    const res = await apiCall('lyre_status');
    applyStatus((res && res.status) || {});
  } catch (err) {
    stopPolling();
    fail('读取演奏状态失败：{err}', err);
  } finally {
    ui.pollBusy = false;
  }
}

// ── 导入 / 去重 ───────────────────────────────────────────────────────────

function handleImportResult(res, label) {
  const data = res || {};
  if (data.canceled) {
    lyreLog('info', tr('已取消选择文件'));
    return;
  }
  const imported = Array.isArray(data.imported) ? data.imported : [];
  const skipped = Array.isArray(data.skipped) ? data.skipped : [];
  const errors = Array.isArray(data.errors) ? data.errors : [];
  if (!imported.length && !skipped.length && !errors.length) {
    lyreLog('info', tr('{src}：没有可导入的新曲目', { src: label }));
    showToast(tr('没有可导入的新曲目'));
    return;
  }
  for (const song of imported) {
    lyreLog('ok', tr('已导入《{title}》（{notes} 音符）', {
      title: song.title || '',
      notes: String(num(song.note_count, 0)),
    }));
  }
  for (const item of skipped) {
    lyreLog('warn', tr('跳过 {file}：{reason}', { file: item.file || '', reason: item.reason || '' }));
  }
  for (const item of errors) {
    lyreLog('error', tr('失败 {file}：{reason}', { file: item.file || '', reason: item.reason || '' }));
  }
  showToast(tr('导入完成：新增 {n} 首，跳过 {m} 个', {
    n: String(imported.length),
    m: String(skipped.length + errors.length),
  }));
  void refreshSongs().then(() => {
    const first = imported[0];
    if (first && first.id) return selectSong(first.id);
    if (!ui.selectedId && ui.songs.length) return selectSong(ui.songs[0].id);
    return undefined;
  });
}

async function importFiles() {
  try {
    const res = await apiCall('lyre_import_files');
    handleImportResult(res, tr('导入文件'));
  } catch (err) {
    fail('导入文件失败：{err}', err);
  }
}

function openImportTextDialog() {
  if (document.getElementById('lyre-import-overlay')) return;
  const overlay = document.createElement('div');
  overlay.id = 'lyre-import-overlay';
  overlay.className = 'sd-backdrop';
  overlay.innerHTML = `
    <div class="sd-panel sd-panel-lg" role="dialog" aria-modal="true" aria-labelledby="lyre-import-title">
      <div class="sd-head sd-head-row">
        <div>
          <h3 id="lyre-import-title">粘贴简谱</h3>
          <p class="sd-desc">支持数字简谱：1–7、&lt;低音 &gt;高音、' 升八度、, 降八度、:时值、| 小节、[1 3 5] 和弦；也接受琴键字母 Q / A / Z。</p>
        </div>
        <button class="icon-btn" data-lyre-close="1" type="button" aria-label="关闭">×</button>
      </div>
      <div class="sd-body">
        <label class="sd-field">
          <span class="sd-field-label">曲名（可留空，按首行注释或「导入曲目」命名）</span>
          <input id="lyre-import-name" class="sd-input" type="text" maxlength="80" autocomplete="off" placeholder="例如：风与牧歌之城" />
        </label>
        <label class="sd-field">
          <span class="sd-field-label">简谱内容</span>
          <textarea id="lyre-import-text" class="sd-textarea" spellcheck="false" placeholder="1 2 3 5 | 6 5 3 - | [1 3 5]:2 3 2 1"></textarea>
        </label>
        <p id="lyre-import-hint" class="sd-field-hint" role="status"></p>
      </div>
      <div class="sd-foot">
        <button class="sd-btn" data-lyre-close="1" type="button">取消</button>
        <button id="lyre-import-ok" class="sd-btn sd-btn-primary" type="button">导入</button>
      </div>
    </div>`;
  document.body.appendChild(overlay);

  const close = () => {
    document.removeEventListener('keydown', onKeydown, true);
    overlay.remove();
  };
  function onKeydown(event) {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    close();
  }
  document.addEventListener('keydown', onKeydown, true);

  overlay.addEventListener('click', (event) => {
    if (event.target === overlay || event.target.closest('[data-lyre-close]')) close();
  });

  const textarea = overlay.querySelector('#lyre-import-text');
  const nameInput = overlay.querySelector('#lyre-import-name');
  const hint = overlay.querySelector('#lyre-import-hint');
  const okBtn = overlay.querySelector('#lyre-import-ok');

  const submit = async () => {
    const text = String(textarea.value || '');
    if (!text.trim()) {
      hint.textContent = tr('先粘贴一段简谱内容');
      return;
    }
    okBtn.disabled = true;
    textarea.readOnly = true;
    hint.textContent = tr('导入中…');
    try {
      const res = await apiCall('lyre_import_text', text, String(nameInput.value || '').trim());
      close();
      handleImportResult(res, tr('粘贴简谱'));
    } catch (err) {
      const detail = err && err.message ? String(err.message) : String(err);
      hint.textContent = detail;
      lyreLog('error', tr('导入简谱失败：{err}', { err: detail }));
      showToast(tr('导入简谱失败：{err}', { err: detail }));
    } finally {
      okBtn.disabled = false;
      textarea.readOnly = false;
    }
  };

  okBtn.addEventListener('click', () => {
    void submit();
  });
  textarea.addEventListener('keydown', (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
      event.preventDefault();
      void submit();
    }
  });

  requestAnimationFrame(() => textarea.focus());
}

function describeMeta(meta) {
  if (!meta) return '';
  const origin = String(meta.origin || meta.source || '');
  return tr('{notes} 音符 · {dur} · {src}', {
    notes: String(num(meta.note_count, 0)),
    dur: formatMs(songSecondsAt(meta, num(meta.tempo, 60) || 60) * 1000),
    src: tr(SOURCE_LABELS[origin] || origin || '未知来源'),
  });
}

function showDuplicateReport(groups, scanned, removable) {
  void openCustomDialog({
    title: tr('重复曲目报告'),
    description: tr('共检查 {scanned} 首，可移除 {removable} 首；每组保留更完整的版本（音符更多、来源更清晰）。', {
      scanned: String(scanned),
      removable: String(removable),
    }),
    wide: true,
    closeText: tr('关闭'),
    renderBody: (body) => {
      const list = document.createElement('div');
      list.className = 'lyre-dup-list';
      for (const group of groups) {
        const block = document.createElement('div');
        block.className = 'lyre-dup-group';

        const head = document.createElement('div');
        head.className = 'lyre-dup-head';
        const keep = document.createElement('strong');
        keep.textContent = tr('保留《{title}》', { title: (group.keep && group.keep.title) || '' });
        const reason = document.createElement('span');
        reason.className = 'lyre-chip';
        reason.textContent = group.reason || '';
        head.append(keep, reason);
        block.appendChild(head);

        const keepMeta = document.createElement('p');
        keepMeta.className = 'field-hint';
        keepMeta.textContent = describeMeta(group.keep);
        block.appendChild(keepMeta);

        const duplicates = Array.isArray(group.duplicates) ? group.duplicates : [];
        const ul = document.createElement('ul');
        ul.className = 'lyre-dup-items';
        for (const dup of duplicates) {
          const li = document.createElement('li');
          li.textContent = tr('重复：{title}（{meta}）', {
            title: (dup && dup.title) || '',
            meta: describeMeta(dup),
          });
          ul.appendChild(li);
        }
        block.appendChild(ul);
        list.appendChild(block);
      }
      body.appendChild(list);
    },
  });
}

async function scanDuplicates() {
  try {
    const res = await apiCall('lyre_scan_duplicates');
    const groups = Array.isArray(res && res.groups) ? res.groups : [];
    const scanned = num(res && res.scanned, 0);
    const removable = num(res && res.removable, 0);
    lyreLog('info', tr('扫描重复：检查 {n} 首，可移除 {m} 首', {
      n: String(scanned),
      m: String(removable),
    }));
    if (!groups.length) {
      showToast(tr('没有发现重复曲目'));
      return;
    }
    showDuplicateReport(groups, scanned, removable);
  } catch (err) {
    fail('扫描重复失败：{err}', err);
  }
}

async function dedupe() {
  const ok = await openConfirmDialog({
    title: tr('一键去重'),
    description: tr('按内容指纹与归一化标题分组，每组保留更完整的版本，其余从曲库目录删除。'),
    detail: tr('删除后无法从启动器恢复，需要的话请先备份 songs 目录。'),
    confirmText: tr('开始去重'),
    danger: true,
  });
  if (!ok) return;
  try {
    const res = await apiCall('lyre_dedupe');
    const removed = Array.isArray(res && res.removed) ? res.removed : [];
    const kept = Array.isArray(res && res.kept) ? res.kept : [];
    lyreLog('ok', tr('去重完成：删除 {n} 首，保留 {m} 首', {
      n: String(removed.length),
      m: String(kept.length),
    }));
    for (const song of removed) {
      lyreLog('warn', tr('已删除重复曲目《{title}》', { title: song.title || '' }));
    }
    showToast(tr('去重完成：删除 {n} 首', { n: String(removed.length) }));
    const selectedRemoved = removed.some((song) => song.id === ui.selectedId);
    if (selectedRemoved) {
      ui.selectedId = '';
      clearSong();
    }
    await refreshSongs();
    if (!ui.selectedId && ui.songs.length) await selectSong(ui.songs[0].id);
  } catch (err) {
    fail('去重失败：{err}', err);
  }
}

async function openSongsDir() {
  try {
    await apiCall('lyre_open_songs_dir');
    lyreLog('info', tr('已打开曲库目录'));
  } catch (err) {
    fail('打开曲库目录失败：{err}', err);
  }
}

// ── 演奏 ──────────────────────────────────────────────────────────────────

async function startPlayback() {
  if (!ui.selectedId) {
    showToast(tr('先选择一首曲目'));
    return;
  }
  if (ui.previewing) stopPreview();
  ui.previewNotice = '';
  ui.stopRequested = false;
  const opts = {
    id: ui.selectedId,
    bpm: readBpm(),
    transpose: readTranspose(),
    hold_ms: readHold(),
    delay_s: readDelay(),
    loop: readLoop(),
    require_focus: readFocus(),
    stagger_ms: readStagger(),
  };
  try {
    const res = await apiCall('lyre_play', opts);
    ui.playing = true;
    ui.progress = 0;
    const title = (res && res.title) || (ui.song && ui.song.title) || '';
    ui.status = Object.assign({}, ui.status, {
      playing: true,
      waiting: false,
      title,
      bpm: num(res && res.bpm, opts.bpm),
      index: 0,
      elapsed_ms: 0,
      keys: [],
      countdown_ms: Math.round(num(opts.delay_s, 0) * 1000),
    });
    lyreLog('ok', tr('开始演奏《{title}》· {bpm} BPM', {
      title,
      bpm: String(Math.round(num(res && res.bpm, opts.bpm))),
    }));
    if (readFocus()) {
      lyreLog('info', tr('若游戏不在前台，会先等待你切换过去（最多 30 秒）'));
    }
    showToast(tr('开始演奏：{title}', { title }));
    renderPlayState();
    ensurePolling();
    void pollStatus();
  } catch (err) {
    fail('开始演奏失败：{err}', err);
  }
}

async function stopPlayback() {
  if (ui.previewing) stopPreview();
  ui.stopRequested = true;
  try {
    const res = await apiCall('lyre_stop');
    const stopped = Boolean(res && res.stopped);
    if (!stopped) ui.stopRequested = false;
    ui.playing = false;
    ui.progress = 0;
    if (ui.status) {
      ui.status = Object.assign({}, ui.status, { playing: false, waiting: false, keys: [] });
    }
    applyKeys([]);
    renderTimeline();
    renderPlayState();
    lyreLog(stopped ? 'info' : 'warn', stopped ? tr('已停止演奏') : tr('当前没有在演奏'));
    // 立刻再拉一次真实状态，避免界面残留「演奏中」。
    void pollStatus();
  } catch (err) {
    fail('停止演奏失败：{err}', err);
  }
}

// ── 试听：本机合成发声，不发送按键 ────────────────────────────────────────

function previewDurationMs(events, bpm) {
  let last = 0;
  for (const event of Array.isArray(events) ? events : []) {
    last = Math.max(last, num(event && event.t, 0) + num(event && event.d, 0));
  }
  return last / 1000 * 60 / clamp(bpm || 100, 20, 300) * 1000;
}

function renderPreviewLine() {
  const el = q('#lyrePlayText');
  if (!el) return;
  el.textContent = `${tr('试听中')} ${ui.previewIndex}/${ui.previewTotal}`
    + ` · ${formatMs(ui.previewElapsed)} / ${formatMs(ui.previewDuration)}`;
}

function resetPreviewUi() {
  ui.previewing = false;
  ui.progress = 0;
  ui.previewIndex = 0;
  ui.previewElapsed = 0;
  applyKeys([]);
  renderTimeline();
  renderPlayState();
}

function handlePreviewTick(tick) {
  if (!ui.previewing) return;
  if (state.currentTab !== 'lyre') {
    stopPreview();
    return;
  }
  ui.previewIndex = num(tick && tick.index, 0);
  ui.previewTotal = num(tick && tick.total, ui.previewTotal);
  ui.previewElapsed = num(tick && tick.elapsedMs, 0);
  ui.previewDuration = num(tick && tick.durationMs, ui.previewDuration);
  ui.progress = ui.previewDuration > 0
    ? clamp(ui.previewElapsed / ui.previewDuration, 0, 1)
    : 0;
  renderPreviewLine();
  applyKeys(Array.isArray(tick && tick.keys) ? tick.keys : []);
  renderTimeline();
}

function handlePreviewEnd(payload) {
  const reason = payload && payload.reason;
  const wasActive = ui.previewing;
  ui.previewNotice = reason === 'ended' ? tr('试听结束') : tr('已停止试听');
  resetPreviewUi();
  if (!wasActive) return;
  if (reason === 'ended') {
    lyreLog('ok', tr('试听结束'));
  } else {
    lyreLog('info', tr('已停止试听'));
  }
}

async function startPreview() {
  const song = ui.song;
  if (!song || !Array.isArray(song.events) || !song.events.length) {
    showToast(tr('先选择一首曲目'));
    return;
  }
  if (ui.playing) {
    showToast(tr('请先停止演奏再试听'));
    return;
  }
  if (!isPreviewSupported()) {
    fail('试听不可用：当前环境不支持 Web Audio', new Error('AudioContext missing'));
    return;
  }

  const bpm = readBpm();
  const total = song.events.length;
  const duration = previewDurationMs(song.events, bpm);
  const started = await preview.start({
    song,
    bpm,
    transpose: readTranspose(),
    hold_ms: readHold(),
    stagger_ms: readStagger(),
    loop: readLoop(),
  }, { onTick: handlePreviewTick, onEnd: handlePreviewEnd });
  if (!started) {
    fail('试听启动失败：音频输出不可用', new Error('audio context suspended'));
    return;
  }

  ui.previewing = true;
  ui.previewNotice = '';
  ui.previewIndex = 0;
  ui.previewTotal = total;
  ui.previewElapsed = 0;
  ui.previewDuration = duration;
  ui.progress = 0;
  renderPlayState();
  lyreLog('ok', tr('开始试听《{title}》（仅本机发声）', { title: song.title || '' }));
}

function stopPreview() {
  if (!ui.previewing && !preview.isRunning()) return;
  if (!preview.stop()) resetPreviewUi();
}

function togglePreview() {
  if (ui.previewing) {
    stopPreview();
    return;
  }
  void startPreview();
}

// ── 事件绑定 ──────────────────────────────────────────────────────────────

function bindLibraryActions() {
  q('#lyreSongFilter')?.addEventListener('input', (event) => {
    ui.filter = String(event.target.value || '');
    renderSongList();
  });

  q('#lyreSongList')?.addEventListener('click', (event) => {
    const row = event.target.closest('[data-lyre-song-id]');
    if (!row) return;
    const id = row.dataset.lyreSongId;
    if (!id || id === ui.selectedId) return;
    selectSong(id).catch((err) => fail('读取曲目失败：{err}', err));
  });

  q('#lyreBtnRefresh')?.addEventListener('click', () => {
    void refreshSongs().then(() => {
      if (!ui.selectedId && ui.songs.length) return selectSong(ui.songs[0].id);
      if (ui.selectedId) return loadSong(ui.selectedId);
      return undefined;
    });
  });

  q('#lyreBtnImportFiles')?.addEventListener('click', () => {
    void importFiles();
  });
  q('#lyreBtnImportText')?.addEventListener('click', () => {
    openImportTextDialog();
  });
  q('#lyreBtnOpenDir')?.addEventListener('click', () => {
    void openSongsDir();
  });
  q('#lyreBtnScanDuplicates')?.addEventListener('click', () => {
    void scanDuplicates();
  });
  q('#lyreBtnDedupe')?.addEventListener('click', () => {
    void dedupe();
  });
}

function bindRangePair(rangeId, numberId, onChange) {
  const range = q(rangeId);
  const number = q(numberId);
  if (!range || !number) return;
  const min = num(range.min, 0);
  const max = num(range.max, 100);

  range.addEventListener('input', () => {
    const value = clamp(Math.round(num(range.value, min)), min, max);
    number.value = String(value);
    onChange(value);
  });
  number.addEventListener('input', () => {
    const raw = Number(number.value);
    if (!Number.isFinite(raw)) return;
    const value = clamp(Math.round(raw), min, max);
    range.value = String(value);
    onChange(value);
  });
  number.addEventListener('blur', () => {
    const value = clamp(Math.round(num(number.value, min)), min, max);
    number.value = String(value);
    range.value = String(value);
  });
}

function bindParamInputs() {
  bindRangePair('#lyreBpmRange', '#lyreBpmNumber', (value) => {
    ui.followSong = false;
    if (ui.settings) ui.settings.bpm = value;
    scheduleSave();
    renderStats();
  });

  bindRangePair('#lyreHoldRange', '#lyreHoldNumber', (value) => {
    if (ui.settings) ui.settings.hold_ms = value;
    scheduleSave();
  });

  const delayRange = q('#lyreDelayRange');
  const delayNumber = q('#lyreDelayNumber');
  const pushDelay = (value) => {
    const clamped = clamp(Math.round(value * 10) / 10, 0, 10);
    if (delayRange) delayRange.value = String(clamped);
    if (ui.settings) ui.settings.delay_s = clamped;
    scheduleSave();
  };
  delayRange?.addEventListener('input', () => {
    const value = clamp(num(delayRange.value, 3), 0, 10);
    if (delayNumber) delayNumber.value = String(Math.round(value * 10) / 10);
    pushDelay(value);
  });
  delayNumber?.addEventListener('input', () => {
    const raw = Number(delayNumber.value);
    if (!Number.isFinite(raw)) return;
    pushDelay(raw);
  });
  delayNumber?.addEventListener('blur', () => {
    const value = clamp(Math.round(num(delayNumber.value, 3) * 10) / 10, 0, 10);
    delayNumber.value = String(value);
    if (delayRange) delayRange.value = String(value);
  });

  bindRangePair('#lyreStaggerRange', '#lyreStaggerNumber', (value) => {
    if (ui.settings) ui.settings.stagger_ms = value;
    scheduleSave();
  });

  const transpose = q('#lyreTransposeRange');
  transpose?.addEventListener('input', () => {
    const value = clamp(Math.round(num(transpose.value, 0)), -2, 2);
    if (ui.settings) ui.settings.transpose = value;
    syncTransposeLabel();
    renderClampHint();
    scheduleSave();
  });

  q('#lyreLoopSwitch')?.addEventListener('change', (event) => {
    if (ui.settings) ui.settings.loop = Boolean(event.target.checked);
    scheduleSave();
  });
  q('#lyreFocusSwitch')?.addEventListener('change', (event) => {
    if (ui.settings) ui.settings.require_focus = Boolean(event.target.checked);
    scheduleSave();
  });
}

function bindPlaybackActions() {
  q('#lyreBtnPlay')?.addEventListener('click', () => {
    void startPlayback();
  });
  q('#lyreBtnPreview')?.addEventListener('click', () => {
    togglePreview();
  });
  q('#lyreBtnStop')?.addEventListener('click', () => {
    void stopPlayback();
  });
  q('#lyreBtnClearLog')?.addEventListener('click', () => {
    const host = q('#lyreLog');
    if (host) host.replaceChildren();
    updateLogCount();
  });
}

function bindResize() {
  const canvas = q('#lyreTimeline');
  if (!canvas || typeof ResizeObserver !== 'function') return;
  let frame = 0;
  const observer = new ResizeObserver(() => {
    if (frame) return;
    frame = window.requestAnimationFrame(() => {
      frame = 0;
      renderTimeline();
    });
  });
  observer.observe(canvas.parentElement || canvas);
}

function bindThemeWatch() {
  // 主题切换后 canvas 颜色需要重取一次（画布不感知 CSS 变量变化）。
  document.addEventListener('click', (event) => {
    const swatch = event.target && event.target.closest
      ? event.target.closest('.sw[data-theme-set]')
      : null;
    if (!swatch) return;
    window.setTimeout(() => {
      if (ui.song) renderTimeline();
    }, 80);
  });
}

// ── 对外入口 ──────────────────────────────────────────────────────────────

export function bindLyreActions() {
  if (ui.bound) return;
  if (!q('[data-tab-page="lyre"]')) return;
  ui.bound = true;

  buildKeyboard();
  bindLibraryActions();
  bindParamInputs();
  bindPlaybackActions();
  bindResize();
  bindThemeWatch();
  renderPlayState();
  renderSongHeader();
  renderStats();
  renderTimeline();

  onLanguageChange(() => {
    renderSongList();
    renderSongHeader();
    renderStats();
    renderPlayState();
    syncTransposeLabel();
  });
}

/** 页签激活时调用：读取设置、刷新曲库、恢复选中曲目并开始状态轮询。 */
export async function refreshLyre() {
  if (!q('[data-tab-page="lyre"]')) return;
  buildKeyboard();

  try {
    const res = await apiCall('lyre_get_settings');
    const raw = (res && res.settings) || {};
    ui.settings = normalizeSettings(raw);
    ui.followSong = !(num(raw.bpm, 0) > 0);
  } catch (err) {
    if (!ui.settings) ui.settings = normalizeSettings({});
    fail('读取演奏设置失败：{err}', err);
  }
  applySettingsToUi();

  await refreshSongs();

  if (ui.selectedId && ui.songs.some((song) => song.id === ui.selectedId)) {
    await loadSong(ui.selectedId);
  } else if (ui.songs.length) {
    await selectSong(ui.songs[0].id);
  } else {
    clearSong();
  }

  renderStats();
  renderPlayState();
  ensurePolling();
}

/** 供外部（例如快捷键面板）主动停轮询。 */
export function stopLyrePolling() {
  stopPolling();
  stopPreview();
}

/** 供外部（窗口关闭/隐藏）主动停止试听音频。 */
export function stopLyrePreview() {
  stopPreview();
}
