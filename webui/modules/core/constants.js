import { tr } from './i18n.js';

export const PARAM_GUIDE_FALLBACK = {
};

export const RECOMMENDED_RANDOM_DELAY_RULES = [
  { min: 0, max: 199, fixed_ms: 3 },
  { min: 200, max: 800, fixed_ms: 6 },
];

export const HIDE_DEFAULT_FIELD_IDS = new Set([
  'recorder.ALLOWED_KEYS',
  'executor.EXEC_SPEED_FACTOR',
  'executor.MACRO_RELOAD_KEY',
]);

export const ACTION_FORM_DEFAULTS = {
  kd: { arg1: 'w', arg2: '50' },
  ku: { arg1: 'w', arg2: '50' },
  md: { arg1: 'left', arg2: '50' },
  mu: { arg1: 'left', arg2: '50' },
  wait: { arg1: '50', arg2: '' },
  view: { arg1: '0,0', arg2: '50' },
  fps: { arg1: '131', arg2: 'plugin' },
  outbound: { arg1: '1100', arg2: '' },
  loop: { arg1: '1', arg2: '' },
  group: { arg1: '新组', arg2: '' },
  import: { arg1: '', arg2: '' },
  note: { arg1: '备注', arg2: '' },
};

export const ACTION_FORM_UI = {
  kd: { arg1Label: '按键', arg2Label: '延迟（ms）', arg1Placeholder: '如 w、space、1', arg2Placeholder: '50', showArg2: true },
  ku: { arg1Label: '按键', arg2Label: '延迟（ms）', arg1Placeholder: '如 w、space、1', arg2Placeholder: '50', showArg2: true },
  md: { arg1Label: '鼠标键', arg2Label: '延迟（ms）', arg1Placeholder: 'left（左键）、right（右键）、middle（中键）', arg2Placeholder: '50', showArg2: true },
  mu: { arg1Label: '鼠标键', arg2Label: '延迟（ms）', arg1Placeholder: 'left（左键）、right（右键）、middle（中键）', arg2Placeholder: '50', showArg2: true },
  wait: { arg1Label: '等待（ms）', arg2Label: '', arg1Placeholder: '如 50', arg2Placeholder: '', showArg2: false },
  view: { arg1Label: '位移（dx,dy）', arg2Label: '时长（ms）', arg1Placeholder: '如 120,-35', arg2Placeholder: '50', showArg2: true },
  fps: { arg1Label: '目标帧率 / 开关', arg2Label: '作用对象', arg1Placeholder: '131、220 或 restore(切回)', arg2Placeholder: 'plugin（芙芙插件）、logic（逻辑）、both（双端）', showArg2: true },
  outbound: { arg1Label: '阻断时长（ms）/ 恢复', arg2Label: '', arg1Placeholder: '100–60000（如 1100）或 restore(恢复)', arg2Placeholder: '', showArg2: false },
  loop: { arg1Label: '循环次数', arg2Label: '', arg1Placeholder: '0 表示跳过，默认 1', arg2Placeholder: '', showArg2: false },
  group: { arg1Label: '宏组名', arg2Label: '', arg1Placeholder: '如 开场、连段1', arg2Placeholder: '', showArg2: false },
  import: { arg1Label: '子宏路径', arg2Label: '', arg1Placeholder: '如 宏/录制宏/示例.json', arg2Placeholder: '', showArg2: false },
  note: { arg1Label: '注释内容', arg2Label: '', arg1Placeholder: '输入注释文本（无需输入 //）', arg2Placeholder: '', showArg2: false },
};

export function getLocalizedActionFormDefaults(type) {
  const base = ACTION_FORM_DEFAULTS[type] || ACTION_FORM_DEFAULTS.wait;
  return {
    arg1: (type === 'group' || type === 'note') ? tr(base.arg1) : base.arg1,
    arg2: base.arg2,
  };
}

export function getLocalizedActionFormUi(type) {
  const ui = ACTION_FORM_UI[type] || ACTION_FORM_UI.wait;
  return {
    arg1Label: tr(ui.arg1Label),
    arg2Label: ui.arg2Label ? tr(ui.arg2Label) : '',
    arg1Placeholder: ui.arg1Placeholder ? tr(ui.arg1Placeholder) : '',
    arg2Placeholder: ui.arg2Placeholder ? tr(ui.arg2Placeholder) : '',
    showArg2: ui.showArg2,
  };
}

export const RECOVERABLE_NOTE_PREFIX = '@action ';
