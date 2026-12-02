import { q } from './core/dom.js';
import {
  SUPPORTED_LANGUAGES,
  getLanguage,
  getLanguageMeta,
  getLanguagePreference,
  onLanguageChange,
  resolveLanguagePreference,
  setLanguage,
  tr,
} from './core/i18n.js';
import LOCALE_META from './i18n/locale-meta.js';

function optionLabel(item) {
  if (!item) return '';
  // 中文两种写法本身可辨识；其它语言补一个英文名，方便对不上母语写法的人查找。
  if (item.code.startsWith('zh') || item.nativeName === item.englishName) {
    return item.nativeName;
  }
  return `${item.nativeName} · ${item.englishName}`;
}

function coverageText(code) {
  const meta = LOCALE_META && LOCALE_META.langs ? LOCALE_META.langs[code] : null;
  const total = (LOCALE_META && LOCALE_META.total) || 0;
  if (!meta || !total) return '';
  return tr('{done}/{total} 条已翻译', { done: meta.count, total });
}

function renderLanguageOptions() {
  const select = q('#uiLangSelect');
  const hint = q('#uiLangHint');
  const preview = q('.appearance-font-preview');

  const pref = getLanguagePreference();
  const resolved = getLanguage();
  const activeMeta = getLanguageMeta(resolved);

  if (select) {
    const autoResolvedMeta = getLanguageMeta(resolveLanguagePreference('auto'));
    const options = [
      new Option(`${tr('跟随系统')} (${autoResolvedMeta.nativeName})`, 'auto'),
      ...SUPPORTED_LANGUAGES.map((item) => new Option(optionLabel(item), item.code)),
    ];
    select.replaceChildren(...options);
    select.value = pref;
  }

  if (hint) {
    const parts = [];
    if (pref === 'auto') {
      parts.push(tr('跟随系统（当前：{name}）· 自动保存', { name: activeMeta.nativeName }));
    } else {
      parts.push(tr('选择后立即生效并自动保存'));
    }
    if (resolved !== 'zh-CN') {
      const coverage = coverageText(resolved);
      if (coverage) parts.push(coverage);
    }
    hint.textContent = parts.join(' · ');
  }

  if (preview) {
    preview.textContent = activeMeta.previewText;
  }
}

export function bindLanguageSettings({ onAfterLanguageChange } = {}) {
  const select = q('#uiLangSelect');
  if (select) {
    select.addEventListener('change', async () => {
      await setLanguage(select.value);
      renderLanguageOptions();
      if (typeof onAfterLanguageChange === 'function') {
        void onAfterLanguageChange();
      }
    });
  }
  onLanguageChange(renderLanguageOptions);
  renderLanguageOptions();
}

export { renderLanguageOptions };
