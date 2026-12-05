import { state } from '../core/state.js';
import { q } from '../core/dom.js';
import { parseNumber, parseLoopCount, isContainerAction, cloneAction, parseFpsSettingInput, parseFpsTargetInput, parseOutboundSettingInput } from './action-model.js';
import { ACTION_FORM_DEFAULTS, ACTION_FORM_UI } from '../core/constants.js';

export function getDefaultForType(type) {
  return ACTION_FORM_DEFAULTS[type] || ACTION_FORM_DEFAULTS.wait;
}

export function getActionFormUi(type) {
  return ACTION_FORM_UI[type] || ACTION_FORM_UI.wait;
}

export function updateActionFormUiForType(type) {
  const ui = getActionFormUi(type);
  const arg1Wrap = q('#actionArg1Wrap');
  const arg2Wrap = q('#actionArg2Wrap');
  const arg1Label = q('#actionArg1Label');
  const arg2Label = q('#actionArg2Label');
  const arg1 = q('#actionArg1');
  const arg2 = q('#actionArg2');
  const row = arg1Wrap?.closest('.field-row.triple');

  if (arg1Label) arg1Label.textContent = ui.arg1Label || '参数1';
  if (arg2Label) arg2Label.textContent = ui.arg2Label || '参数2';
  if (arg1) arg1.placeholder = ui.arg1Placeholder || '';
  if (arg2) arg2.placeholder = ui.arg2Placeholder || '';

  if (arg2Wrap) {
    arg2Wrap.style.display = ui.showArg2 ? '' : 'none';
  }
  if (arg1Wrap) {
    arg1Wrap.style.gridColumn = ui.showArg2 ? '' : '2 / 4';
  }
  if (row) {
    row.classList.toggle('single-arg', !ui.showArg2);
  }
}

export function ensureActionFormDefaultsForType(type, force = false) {
  const defaults = getDefaultForType(type);
  const arg1 = q('#actionArg1');
  const arg2 = q('#actionArg2');
  updateActionFormUiForType(type);
  if (force || !arg1.value.trim()) arg1.value = defaults.arg1;
  if (force || !arg2.value.trim()) arg2.value = defaults.arg2;
}

export function fillActionEditorByAction(action) {
  if (!Array.isArray(action) || !action.length) return;
  const type = String(action[0]).trim().toLowerCase();
  q('#actionType').value = type;
  updateActionFormUiForType(type);

  if (type === 'wait') {
    q('#actionArg1').value = String(action[1] ?? 50);
    q('#actionArg2').value = '';
    return;
  }

  if (type === 'fps') {
    const defaultTarget = String(action[1] ?? '').trim().toLowerCase() === 'restore' ? 'both' : 'plugin';
    q('#actionArg1').value = String(action[1] ?? '131');
    q('#actionArg2').value = String(action[2] ?? defaultTarget);
    return;
  }

  if (type === 'outbound') {
    q('#actionArg1').value = String(action[1] ?? '1100');
    q('#actionArg2').value = '';
    return;
  }

  if (type === 'view') {
    const vec = Array.isArray(action[1]) ? action[1] : [0, 0];
    q('#actionArg1').value = `${parseNumber(vec[0], 0)},${parseNumber(vec[1], 0)}`;
    q('#actionArg2').value = String(action[2] ?? 50);
    return;
  }

  if (type === 'loop') {
    q('#actionArg1').value = String(parseLoopCount(action[1]));
    q('#actionArg2').value = '';
    return;
  }

  if (type === 'group') {
    q('#actionArg1').value = String(action[1] ?? '新组');
    q('#actionArg2').value = '';
    return;
  }

  if (type === 'import') {
    q('#actionArg1').value = String(action[1] ?? '');
    q('#actionArg2').value = '';
    return;
  }

  if (type === 'note') {
    q('#actionArg1').value = String(action[1] ?? '');
    q('#actionArg2').value = '';
    return;
  }

  if (['kd', 'ku', 'md', 'mu'].includes(type)) {
    q('#actionArg1').value = String(action[1] ?? getDefaultForType(type).arg1);
    q('#actionArg2').value = String(action[2] ?? 50);
    return;
  }

  ensureActionFormDefaultsForType(type, true);
}

/**
 * 换成容器类型（循环 / 宏组）时要装进容器体的东西：
 * - 本来就是容器 → 原样带过来（loop ↔ group 互转不丢内容）
 * - 是普通动作 → 把它自己收进新容器体（以前直接给空数组，等于把动作吃掉了）
 * - 新建（没有 existingAction）→ 空
 */
function containerBodyFor(existingAction) {
  if (isContainerAction(existingAction)) return cloneAction(existingAction[2]);
  if (Array.isArray(existingAction) && existingAction.length) return [cloneAction(existingAction)];
  return [];
}

export function buildActionFromInputs(options = {}) {
  const existingAction = options.existingAction || null;
  const type = q('#actionType').value;
  const arg1 = q('#actionArg1').value.trim();
  const arg2 = q('#actionArg2').value.trim();

  if (type === 'wait') {
    const ms = Math.max(0, parseNumber(arg1 || '50', 50));
    return ['wait', ms];
  }

  if (type === 'fps') {
    const setting = parseFpsSettingInput(arg1);
    if (setting == null) {
      throw new Error('fps 指令请填写 1–10000 的帧率或 restore（切回原帧率）');
    }
    const target = parseFpsTargetInput(arg2, setting === 'restore' ? 'both' : 'plugin');
    if (target == null) {
      throw new Error('作用对象仅支持 plugin（芙芙插件）、logic（逻辑）或 both（双端）');
    }
    if (target === 'logic' && setting === 'off') {
      throw new Error('逻辑帧率 (logic) 不支持关闭开关，请填写帧率、restore，或将对象改为 plugin');
    }
    return ['fps', setting, target];
  }

  if (type === 'outbound') {
    const setting = parseOutboundSettingInput(arg1);
    if (setting == null) {
      throw new Error('outbound 指令请填写 100–60000 毫秒时长，或 restore（恢复出站）');
    }
    return ['outbound', setting];
  }

  if (type === 'view') {
    const [dxText = '0', dyText = '0'] = (arg1 || '0,0').split(',');
    const dx = parseNumber(dxText, 0);
    const dy = parseNumber(dyText, 0);
    const dur = Math.max(1, parseNumber(arg2 || '50', 50));
    return ['view', [dx, dy], dur];
  }

  if (type === 'import') {
    if (!arg1) throw new Error('import 指令需要填写子宏路径');
    return ['import', arg1];
  }

  if (type === 'note') {
    if (!arg1) throw new Error('note 注释内容不能为空');
    return ['note', arg1];
  }

  if (type === 'loop') {
    const count = parseLoopCount(arg1);
    return ['loop', count, containerBodyFor(existingAction)];
  }

  if (type === 'group') {
    const name = arg1 || '新组';
    return ['group', name, containerBodyFor(existingAction)];
  }

  if (['kd', 'ku', 'md', 'mu'].includes(type)) {
    const fallbackKey = getDefaultForType(type).arg1;
    const key = arg1 || fallbackKey;
    const delay = Math.max(0, parseNumber(arg2 || '50', 50));
    return [type, key, delay];
  }

  throw new Error('未知动作类型');
}
