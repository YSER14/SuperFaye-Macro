import { tr } from './i18n.js';

let _toastTimer = null;

export function q(selector) {
  return document.querySelector(selector);
}

export function qa(selector) {
  return Array.from(document.querySelectorAll(selector));
}

export function showToast(text, timeout = 2800) {
  const box = q('#toast');
  if (!box) return;
  box.textContent = tr(text);
  box.classList.remove('hidden');
  if (_toastTimer) {
    clearTimeout(_toastTimer);
  }
  _toastTimer = setTimeout(() => {
    box.classList.add('hidden');
    _toastTimer = null;
  }, timeout);
}

export async function copyTextToClipboard(text) {
  const str = String(text ?? '');
  if (!str) return false;
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(str);
      return true;
    }
  } catch { /* 退回 execCommand */ }
  try {
    const area = document.createElement('textarea');
    area.value = str;
    area.setAttribute('readonly', '');
    area.style.position = 'fixed';
    area.style.opacity = '0';
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand('copy');
    area.remove();
    return Boolean(ok);
  } catch {
    return false;
  }
}
