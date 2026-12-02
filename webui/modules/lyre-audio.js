// 原神弹琴 · 试听引擎（Web Audio 合成）
//
// 定位：**只在本机发声**，不调用任何 IPC、不发送按键，因此不受「游戏是否在前台」限制。
// 时间轴与真实演奏一致：音乐毫秒 → 秒 = ms/1000 * 60/bpm，和弦按 stagger_ms 依次错开，
// 单音时长复用后端的 clamp(hold_ms, 8, d*0.9*60/bpm)，听感即实际演奏的节奏。
//
// 调度方式：所有音符都排进 AudioContext 的绝对时间轴（精度由音频硬件时钟保证），
// 用一个 25ms 的定时器做 250ms 前瞻排期，避免一次性排上千个音符卡住主线程。
// 停止时立刻掐掉主增益节点，不会留下残响尾音。

const SCALE = [0, 2, 4, 5, 7, 9, 11]; // 大调音阶（半音）
const OCTAVE_BASE_MIDI = 48; // 低音行 = C3
const MIN_HOLD_MS = 8;
const LOOKAHEAD_S = 0.25;
const SCHEDULE_TICK_MS = 25;
const LOOP_GAP_S = 0.6;
const MASTER_GAIN = 0.5;
const ATTACK_S = 0.006;
const DECAY_S = 0.075;

function clamp(value, min, max) {
  return Math.min(max, Math.max(min, value));
}

function num(value, fallback) {
  const n = Number(value);
  return Number.isFinite(n) ? n : fallback;
}

/** 音符 (八度 0..2, 音级 1..7) → 频率；越界八度夹到 0..2，与后端 keys_for_notes 一致。 */
export function frequencyForNote(note, transpose) {
  if (!Array.isArray(note) || note.length < 2) return 0;
  const octave = num(note[0], 1);
  const degree = num(note[1], 0);
  if (!(degree >= 1 && degree <= 7)) return 0;
  const shift = clamp(Math.round(num(transpose, 0)), -2, 2);
  const oct = clamp(Math.round(octave) + shift, 0, 2);
  const midi = OCTAVE_BASE_MIDI + oct * 12 + SCALE[degree - 1];
  return 440 * 2 ** ((midi - 69) / 12);
}

/** 音符 → 琴键字母（试听时高亮键盘用），与后端 ROWS 一一对应。 */
const KEY_ROWS = ['ZXCVBNM', 'ASDFGHJ', 'QWERTYU'];

export function keysForNotes(notes, transpose) {
  const list = Array.isArray(notes) ? notes : [];
  const shift = clamp(Math.round(num(transpose, 0)), -2, 2);
  const out = [];
  for (const note of list) {
    if (!Array.isArray(note) || note.length < 2) continue;
    const degree = Math.round(num(note[1], 0));
    if (degree < 1 || degree > 7) continue;
    const oct = clamp(Math.round(num(note[0], 1)) + shift, 0, 2);
    const key = KEY_ROWS[oct][degree - 1];
    if (key && !out.includes(key)) out.push(key);
  }
  return out;
}

/** 单音时长（秒）：与后端 resolve_hold_ms 同一公式，再留一点释音尾巴。 */
export function noteSeconds(holdMs, dMs, bpm) {
  const safeBpm = clamp(num(bpm, 100) || 100, 20, 300);
  const upper = Math.max(MIN_HOLD_MS, num(dMs, 0) * 0.9 * 60 / safeBpm);
  const hold = clamp(num(holdMs, 60), MIN_HOLD_MS, upper);
  return hold / 1000 * 1.35 + 0.02;
}

function musicMsToSec(ms, bpm) {
  const safeBpm = clamp(num(bpm, 100) || 100, 20, 300);
  return num(ms, 0) / 1000 * 60 / safeBpm;
}

export function isPreviewSupported() {
  const Ctor = window.AudioContext || window.webkitAudioContext;
  return typeof Ctor === 'function';
}

export function createLyrePreview() {
  let ctx = null;
  let master = null;
  let timer = 0;
  let frame = 0;
  let voices = [];
  let state = null;

  function ensureContext() {
    if (ctx) return ctx;
    const Ctor = window.AudioContext || window.webkitAudioContext;
    if (typeof Ctor !== 'function') return null;
    ctx = new Ctor({ latencyHint: 'interactive' });
    return ctx;
  }

  function newMaster() {
    const gain = ctx.createGain();
    const filter = ctx.createBiquadFilter();
    filter.type = 'lowpass';
    filter.frequency.value = 6200;
    filter.Q.value = 0.4;
    gain.gain.setValueAtTime(0.0001, ctx.currentTime);
    gain.gain.linearRampToValueAtTime(MASTER_GAIN, ctx.currentTime + 0.03);
    gain.connect(filter);
    filter.connect(ctx.destination);
    return gain;
  }

  function killMaster(node) {
    if (!node) return;
    const now = ctx.currentTime;
    try {
      node.gain.cancelScheduledValues(now);
      node.gain.setTargetAtTime(0.0001, now, 0.008);
    } catch {
      /* 节点可能已断开 */
    }
    window.setTimeout(() => {
      try {
        node.disconnect();
      } catch {
        /* 已断开 */
      }
    }, 160);
  }

  function scheduleVoice(freq, when, durationSec) {
    if (!freq || !(durationSec > 0)) return;
    const osc = ctx.createOscillator();
    osc.type = 'triangle';
    osc.frequency.setValueAtTime(freq, when);

    const harmonic = ctx.createOscillator();
    harmonic.type = 'sine';
    harmonic.frequency.setValueAtTime(freq * 2, when);

    const gain = ctx.createGain();
    const peak = 0.42;
    gain.gain.setValueAtTime(0.0001, when);
    gain.gain.linearRampToValueAtTime(peak, when + ATTACK_S);
    gain.gain.exponentialRampToValueAtTime(peak * 0.34, when + DECAY_S);
    gain.gain.exponentialRampToValueAtTime(0.0001, when + durationSec);

    const harmonicGain = ctx.createGain();
    harmonicGain.gain.setValueAtTime(0.16, when);

    osc.connect(gain);
    harmonic.connect(harmonicGain);
    harmonicGain.connect(gain);
    gain.connect(master);

    const stopAt = when + durationSec + 0.03;
    osc.start(when);
    harmonic.start(when);
    osc.stop(stopAt);
    harmonic.stop(stopAt);
    voices.push(osc, harmonic);
    osc.onended = () => {
      voices = voices.filter((node) => node !== osc && node !== harmonic);
    };
  }

  function scheduleEvent(event, when) {
    const notes = Array.isArray(event && event.n) ? event.n : [];
    if (!notes.length) return;
    const holdSec = noteSeconds(state.holdMs, event.d, state.bpm);
    const staggerSec = clamp(num(state.staggerMs, 0), 0, 500) / 1000;
    notes.forEach((note, index) => {
      const freq = frequencyForNote(note, state.transpose);
      scheduleVoice(freq, when + staggerSec * index, holdSec);
    });
  }

  function pump() {
    if (!state) return;
    const now = ctx.currentTime;
    const horizon = now + LOOKAHEAD_S;
    while (state.nextIndex < state.events.length) {
      const event = state.events[state.nextIndex];
      const when = state.startAt + musicMsToSec(event.t, state.bpm);
      if (when > horizon) break;
      scheduleEvent(event, Math.max(when, now));
      state.nextIndex += 1;
    }
    if (state.nextIndex >= state.events.length && now >= state.endAt) {
      if (state.loop) {
        state.startAt = now + LOOP_GAP_S;
        state.endAt = state.startAt + state.totalSec;
        state.nextIndex = 0;
      } else {
        finish('ended');
      }
    }
  }

  function tick() {
    if (!state) return;
    const now = ctx.currentTime;
    const elapsedReal = Math.max(0, now - state.startAt);
    const elapsedMusic = elapsedReal * 1000 * state.bpm / 60;
    while (
      state.cursor + 1 < state.events.length
      && num(state.events[state.cursor + 1].t, 0) <= elapsedMusic
    ) {
      state.cursor += 1;
      state.lastKeys = keysForNotes(state.events[state.cursor].n, state.transpose);
    }
    if (state.onTick) {
      state.onTick({
        index: state.cursor + 1,
        total: state.events.length,
        elapsedMs: Math.min(elapsedReal * 1000, state.totalSec * 1000),
        durationMs: state.totalSec * 1000,
        keys: state.lastKeys,
      });
    }
    frame = window.requestAnimationFrame(tick);
  }

  function clearTimers() {
    if (timer) {
      window.clearInterval(timer);
      timer = 0;
    }
    if (frame) {
      window.cancelAnimationFrame(frame);
      frame = 0;
    }
  }

  function releaseVoices() {
    for (const node of voices) {
      try {
        node.stop();
      } catch {
        /* 已停止 */
      }
    }
    voices = [];
  }

  function finish(reason) {
    const ended = state;
    clearTimers();
    killMaster(master);
    master = null;
    state = null;
    releaseVoices();
    if (ended && ended.onEnd) ended.onEnd({ reason });
  }

  return {
    isSupported: isPreviewSupported,

    isRunning() {
      return Boolean(state);
    },

    /**
     * 开始试听。
     * @returns {Promise<boolean>} 是否成功开始（false 表示环境不支持或声卡被挂起）。
     */
    async start(options, handlers) {
      const opts = options || {};
      const song = opts.song;
      const events = Array.isArray(song && song.events) ? song.events : [];
      if (!events.length) return false;
      if (!ensureContext()) return false;
      if (ctx.state === 'suspended') {
        try {
          await ctx.resume();
        } catch {
          return false;
        }
      }
      if (ctx.state === 'suspended') return false;

      this.stop();

      const bpm = clamp(num(opts.bpm, 100) || 100, 20, 300);
      let lastMusicMs = 0;
      for (const event of events) {
        lastMusicMs = Math.max(lastMusicMs, num(event.t, 0) + num(event.d, 0));
      }
      const totalSec = Math.max(0.2, musicMsToSec(lastMusicMs, bpm));

      master = newMaster();
      state = {
        events,
        bpm,
        transpose: num(opts.transpose, 0),
        holdMs: num(opts.hold_ms, 60),
        staggerMs: num(opts.stagger_ms, 0),
        loop: Boolean(opts.loop),
        startAt: ctx.currentTime + 0.12,
        nextIndex: 0,
        cursor: 0,
        lastKeys: [],
        totalSec,
        endAt: ctx.currentTime + 0.12 + totalSec,
        onTick: handlers && handlers.onTick,
        onEnd: handlers && handlers.onEnd,
      };
      timer = window.setInterval(pump, SCHEDULE_TICK_MS);
      pump();
      frame = window.requestAnimationFrame(tick);
      return true;
    },

    stop() {
      if (!state) return false;
      finish('stopped');
      return true;
    },
  };
}
