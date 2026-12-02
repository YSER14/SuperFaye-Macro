import { apiCall } from './api.js';

const LANG_KEY = (window.__superfayeThemeLang && window.__superfayeThemeLang.key) || 'macrodriver-ui-lang';
const FALLBACK_LANG = 'zh-CN';

// 语言清单：顺序＝下拉框顺序。
// nativeName 用于下拉显示（母语写法），englishName 用于「跟随系统」提示中的对照名。
export const SUPPORTED_LANGUAGES = [
  { code: 'zh-CN', nativeName: '简体中文', englishName: 'Simplified Chinese', bcp47: 'zh-CN', previewText: '中文预览 Aa Bb 0123456789' },
  { code: 'zh-TW', nativeName: '繁體中文', englishName: 'Traditional Chinese', bcp47: 'zh-TW', previewText: '繁體預覽 Aa Bb 0123456789' },
  { code: 'en', nativeName: 'English', englishName: 'English', bcp47: 'en-US', previewText: 'Font Preview Aa Bb 0123456789' },
  { code: 'ja', nativeName: '日本語', englishName: 'Japanese', bcp47: 'ja-JP', previewText: 'フォント見本 Aa Bb 0123456789' },
  { code: 'ko', nativeName: '한국어', englishName: 'Korean', bcp47: 'ko-KR', previewText: '글꼴 미리보기 Aa Bb 0123456789' },
  { code: 'es', nativeName: 'Español', englishName: 'Spanish', bcp47: 'es-ES', previewText: 'Vista previa Aa Bb 0123456789' },
  { code: 'pt-BR', nativeName: 'Português (Brasil)', englishName: 'Portuguese (Brazil)', bcp47: 'pt-BR', previewText: 'Prévia da fonte Aa Bb 0123456789' },
  { code: 'fr', nativeName: 'Français', englishName: 'French', bcp47: 'fr-FR', previewText: 'Aperçu police Aa Bb 0123456789' },
  { code: 'de', nativeName: 'Deutsch', englishName: 'German', bcp47: 'de-DE', previewText: 'Schriftvorschau Aa Bb 0123456789' },
  { code: 'ru', nativeName: 'Русский', englishName: 'Russian', bcp47: 'ru-RU', previewText: 'Образец шрифта Аа Бб 0123456789' },
  { code: 'it', nativeName: 'Italiano', englishName: 'Italian', bcp47: 'it-IT', previewText: 'Anteprima font Aa Bb 0123456789' },
  { code: 'vi', nativeName: 'Tiếng Việt', englishName: 'Vietnamese', bcp47: 'vi-VN', previewText: 'Xem trước phông Aa Bb 0123456789' },
  { code: 'id', nativeName: 'Bahasa Indonesia', englishName: 'Indonesian', bcp47: 'id-ID', previewText: 'Pratinjau font Aa Bb 0123456789' },
  { code: 'tr', nativeName: 'Türkçe', englishName: 'Turkish', bcp47: 'tr-TR', previewText: 'Yazı tipi önizleme Aa Bb 0123456789' },
];

const LANGUAGE_META_MAP = new Map(SUPPORTED_LANGUAGES.map((item) => [item.code, item]));

const localeCache = new Map([['zh-CN', {}]]);
let reverseIndex = null; // 译文 → 中文原文的反查缓存，加载新语言包时失效
const pendingLoads = new Map();
const changeListeners = new Set();

const textNodeRecords = new WeakMap();
const attrRecords = new WeakMap();
let titleRecord = null;
let initialized = false;
let currentLang = FALLBACK_LANG;
let currentPref = FALLBACK_LANG;

const SKIP_CONTAINER_SELECTOR = [
  '[data-i18n-skip]',
  'script',
  'style',
  'code',
  'pre',
  'svg',
  '#consoleOutput',
  '#timelineCode',
  '#launcherPluginFields',
  '#launcherScannedGameDir',
  '#paramsContainer',
  '#paramNav',
  '[data-selected-keys]',
  '[data-key-options]',
  '#ctx',
  '#docsReaderBody',
  '#docsTree',
  '#docsTocList',
  '#docsBreadcrumb',
  '#docsPager',
  '#docsRelatedBar',
].join(', ');

const TRANSLATABLE_ATTRS = ['placeholder', 'title', 'aria-label', 'alt'];

function readPreferenceRaw() {
  try {
    return localStorage.getItem(LANG_KEY);
  } catch {
    return null;
  }
}

function savePreferenceRaw(value) {
  try {
    localStorage.setItem(LANG_KEY, value);
  } catch { /* ignore */ }
}

// BCP-47 / 浏览器语言标签 → 支持的界面语言。
// 不依赖 theme.js 的解析，避免两处语言表不一致。
const LANGUAGE_ALIASES = {
  'zh': 'zh-CN', 'zh-cn': 'zh-CN', 'zh-hans': 'zh-CN', 'zh-sg': 'zh-CN', 'zh-my': 'zh-CN',
  'zh-tw': 'zh-TW', 'zh-hk': 'zh-TW', 'zh-mo': 'zh-TW', 'zh-hant': 'zh-TW',
  'en': 'en', 'en-us': 'en', 'en-gb': 'en',
  'ja': 'ja', 'ja-jp': 'ja',
  'ko': 'ko', 'ko-kr': 'ko',
  'es': 'es', 'es-es': 'es', 'es-mx': 'es', 'es-419': 'es',
  'fr': 'fr', 'fr-fr': 'fr', 'fr-ca': 'fr',
  'de': 'de', 'de-de': 'de', 'de-at': 'de', 'de-ch': 'de',
  'pt': 'pt-BR', 'pt-br': 'pt-BR', 'pt-pt': 'pt-BR',
  'ru': 'ru', 'ru-ru': 'ru',
  'it': 'it', 'it-it': 'it',
  'vi': 'vi', 'vi-vn': 'vi',
  'id': 'id', 'id-id': 'id', 'in': 'id', 'in-id': 'id',
  'tr': 'tr', 'tr-tr': 'tr',
};

/** 把任意语言标签解析成受支持的语言代码；无法识别时返回 null。 */
export function matchLanguageTag(tag) {
  const raw = String(tag ?? '').trim().replace(/_/g, '-').toLowerCase();
  if (!raw) return null;
  if (LANGUAGE_ALIASES[raw]) return LANGUAGE_ALIASES[raw];
  const base = raw.split('-')[0];
  return LANGUAGE_ALIASES[base] || null;
}

function detectSystemLanguage() {
  const list = (navigator.languages && navigator.languages.length)
    ? navigator.languages
    : [navigator.language];
  for (const tag of list) {
    const hit = matchLanguageTag(tag);
    if (hit) return hit;
  }
  return 'en';
}

export function resolveLanguagePreference(pref) {
  if (pref === 'auto') return detectSystemLanguage();
  return matchLanguageTag(pref) || FALLBACK_LANG;
}

export function getLanguagePreference() {
  const saved = readPreferenceRaw();
  if (saved === 'auto') return 'auto';
  const matched = matchLanguageTag(saved);
  if (matched) return matched;
  return currentPref || FALLBACK_LANG;
}

export function getLanguage() {
  return currentLang || resolveLanguagePreference(getLanguagePreference());
}

export function getLanguageMeta(code = getLanguage()) {
  return LANGUAGE_META_MAP.get(code) || LANGUAGE_META_MAP.get(FALLBACK_LANG);
}

function normalizeWs(text) {
  return String(text ?? '').replace(/\s+/g, ' ').trim();
}

function interpolate(template, vars) {
  const str = String(template ?? '');
  if (!vars || typeof vars !== 'object') return str;
  return str.replace(/\{([a-zA-Z0-9_]+)\}/g, (full, key) => (
    Object.prototype.hasOwnProperty.call(vars, key) ? String(vars[key] ?? '') : full
  ));
}

async function loadLocalePack(lang) {
  if (!lang || lang === 'zh-CN') return localeCache.get('zh-CN');
  if (localeCache.has(lang)) return localeCache.get(lang);
  if (pendingLoads.has(lang)) return pendingLoads.get(lang);

  const task = import(`../i18n/locales/${lang}.js`)
    .then((mod) => {
      const pack = mod?.default || {};
      localeCache.set(lang, pack);
      reverseIndex = null;
      return pack;
    })
    .catch((err) => {
      console.warn(`[i18n] Failed to load locale "${lang}":`, err);
      return null;
    })
    .finally(() => {
      pendingLoads.delete(lang);
    });
  pendingLoads.set(lang, task);
  return task;
}

// 译文 → 中文原文。用于把「已经翻译过再写入 DOM」的文本还原成词典键，
// 否则从日语切到德语时，这些节点会一直停在日语。

function ensureReverseIndex() {
  if (reverseIndex) return reverseIndex;
  reverseIndex = new Map();
  for (const [lang, pack] of localeCache) {
    if (lang === 'zh-CN' || !pack || !pack.strings) continue;
    for (const [key, value] of Object.entries(pack.strings)) {
      if (typeof value === 'string' && value && !reverseIndex.has(value)) {
        reverseIndex.set(value, key);
      }
    }
  }
  return reverseIndex;
}

function recoverSourceText(text) {
  if (!text) return text;
  const hit = ensureReverseIndex().get(text);
  return hit === undefined ? text : hit;
}

function activePack(lang = getLanguage()) {
  return localeCache.get(lang) || {};
}

function fallbackEnPack() {
  return localeCache.get('en') || {};
}

function lookupFromPack(pack, section, key) {
  if (!pack || !section || !key) return undefined;
  const bucket = pack[section];
  if (!bucket || typeof bucket !== 'object') return undefined;
  if (Object.prototype.hasOwnProperty.call(bucket, key)) return bucket[key];
  return undefined;
}

export function tr(zhText, vars) {
  const raw = String(zhText ?? '');
  if (!raw) return '';
  const lang = getLanguage();
  if (lang === 'zh-CN') return interpolate(raw, vars);

  const normalized = normalizeWs(raw);
  const pack = activePack(lang);
  const enPack = lang !== 'en' ? fallbackEnPack() : null;

  let hit = lookupFromPack(pack, 'strings', raw);
  if (hit === undefined && normalized !== raw) hit = lookupFromPack(pack, 'strings', normalized);
  if (hit === undefined && enPack) {
    hit = lookupFromPack(enPack, 'strings', raw);
    if (hit === undefined && normalized !== raw) hit = lookupFromPack(enPack, 'strings', normalized);
  }

  return interpolate(hit !== undefined ? hit : raw, vars);
}

export function tParamGroup(groupId, defaultTitle, defaultNote, defaultNavTitle) {
  const lang = getLanguage();
  if (lang === 'zh-CN') {
    return {
      title: defaultTitle,
      note: defaultNote || '',
      navTitle: defaultNavTitle || defaultTitle,
    };
  }
  const pack = activePack(lang);
  const enPack = lang !== 'en' ? fallbackEnPack() : null;
  const groupEntry = pack.params?.groups?.[groupId] || enPack?.params?.groups?.[groupId] || {};
  return {
    title: groupEntry.title || tr(defaultTitle),
    note: defaultNote ? (groupEntry.note || tr(defaultNote)) : '',
    navTitle: groupEntry.nav || groupEntry.title || tr(defaultNavTitle || defaultTitle),
  };
}

export function tParamField(fieldId, fallbackEntry, fieldMeta) {
  const lang = getLanguage();
  const baseTitle = fallbackEntry?.title || fieldMeta?.label || fieldMeta?.key || '';
  const basePlain = fallbackEntry?.plain || fieldMeta?.desc || '';
  const baseWarn = fallbackEntry?.warn || '';
  const baseOptionHints = fallbackEntry?.optionHints || null;

  if (lang === 'zh-CN') {
    return {
      group: fallbackEntry?.group || 'behavior',
      title: baseTitle,
      plain: basePlain,
      warn: baseWarn,
      optionHints: baseOptionHints,
      hint: fieldMeta?.hint || '',
      desc: fieldMeta?.desc || '',
      recommend: fieldMeta?.recommend || '',
    };
  }

  const pack = activePack(lang);
  const enPack = lang !== 'en' ? fallbackEnPack() : null;
  const fEntry = pack.params?.fields?.[fieldId] || enPack?.params?.fields?.[fieldId] || {};

  let optionHints = baseOptionHints;
  if (baseOptionHints && fEntry.optionHints) {
    optionHints = { ...baseOptionHints, ...fEntry.optionHints };
  } else if (baseOptionHints) {
    optionHints = {};
    for (const [k, v] of Object.entries(baseOptionHints)) {
      optionHints[k] = tr(v);
    }
  }

  return {
    group: fallbackEntry?.group || 'behavior',
    title: fEntry.title || tr(baseTitle),
    plain: fEntry.plain || tr(basePlain),
    warn: baseWarn ? (fEntry.warn || tr(baseWarn)) : '',
    optionHints,
    hint: fieldMeta?.hint ? (fEntry.hint || tr(fieldMeta.hint)) : '',
    desc: fieldMeta?.desc ? (fEntry.desc || tr(fieldMeta.desc)) : '',
    recommend: fieldMeta?.recommend ? (fEntry.recommend || tr(fieldMeta.recommend)) : '',
  };
}

export function tEnumLabel(rawValue, context, zhDefault) {
  const lang = getLanguage();
  if (lang === 'zh-CN') return zhDefault;
  const pack = activePack(lang);
  const enPack = lang !== 'en' ? fallbackEnPack() : null;

  if (context) {
    const ov = pack.enums?.overrides?.[context]?.[rawValue] ?? enPack?.enums?.overrides?.[context]?.[rawValue];
    if (ov !== undefined) return ov;
  }
  const hit = pack.enums?.labels?.[rawValue] ?? enPack?.enums?.labels?.[rawValue];
  if (hit !== undefined) return hit;
  return tr(zhDefault);
}

export function tNodeCategory(catId, zhDefault) {
  const lang = getLanguage();
  if (lang === 'zh-CN') return zhDefault;
  const pack = activePack(lang);
  const enPack = lang !== 'en' ? fallbackEnPack() : null;
  return pack.nodes?.categories?.[catId] ?? enPack?.nodes?.categories?.[catId] ?? tr(zhDefault);
}

export function tNodePort(portName, zhDefault) {
  const lang = getLanguage();
  if (lang === 'zh-CN') return zhDefault;
  const pack = activePack(lang);
  const enPack = lang !== 'en' ? fallbackEnPack() : null;
  return pack.nodes?.ports?.[portName] ?? enPack?.nodes?.ports?.[portName] ?? tr(zhDefault);
}

export function tNodeType(typeName, zhDefault) {
  const lang = getLanguage();
  if (lang === 'zh-CN') return zhDefault;
  const pack = activePack(lang);
  const enPack = lang !== 'en' ? fallbackEnPack() : null;
  return pack.nodes?.types?.[typeName] ?? enPack?.nodes?.types?.[typeName] ?? tr(zhDefault);
}

export function tNodeDisplayName(nodeType, zhDefault) {
  const lang = getLanguage();
  if (lang === 'zh-CN') return zhDefault;
  const pack = activePack(lang);
  const enPack = lang !== 'en' ? fallbackEnPack() : null;
  return pack.nodes?.defs?.[nodeType]?.name ?? enPack?.nodes?.defs?.[nodeType]?.name ?? tr(zhDefault);
}

export function tNodeParamLabel(nodeType, paramKey, zhDefault) {
  const lang = getLanguage();
  if (lang === 'zh-CN') return zhDefault;
  const pack = activePack(lang);
  const enPack = lang !== 'en' ? fallbackEnPack() : null;
  return (
    pack.nodes?.defs?.[nodeType]?.params?.[paramKey]
    ?? pack.nodes?.commonParams?.[paramKey]
    ?? enPack?.nodes?.defs?.[nodeType]?.params?.[paramKey]
    ?? enPack?.nodes?.commonParams?.[paramKey]
    ?? tr(zhDefault)
  );
}

export function tOverlayKey(id, zhLabel, zhKeywords = '') {
  const lang = getLanguage();
  if (lang === 'zh-CN') return { label: zhLabel, keywords: zhKeywords };
  const pack = activePack(lang);
  const enPack = lang !== 'en' ? fallbackEnPack() : null;
  const entry = pack.overlayKeys?.[id] ?? enPack?.overlayKeys?.[id];
  const label = (entry && entry.label) || tr(zhLabel);
  const extraKw = entry && entry.keywords ? entry.keywords : '';
  const combinedKw = [zhKeywords, zhLabel, label, extraKw].filter(Boolean).join(' ');
  return { label, keywords: combinedKw };
}

// 任何语言的字母都算可翻译内容（汉字、假名、谚文、西里尔、希腊、阿拉伯…）；
// 只跳过纯空白/数字/标点/符号。
const LETTER_RE = /\p{L}/u;

function shouldTranslateString(str) {
  if (!str) return false;
  return LETTER_RE.test(str);
}

function translateAttributeValue(el, attr) {
  const current = el.getAttribute(attr);
  if (current === null) return;
  let map = attrRecords.get(el);
  if (!map) {
    map = new Map();
    attrRecords.set(el, map);
  }
  const explicitKey = el.getAttribute(`data-i18n-${attr}`);
  let rec = map.get(attr);
  if (!rec) {
    const orig = explicitKey || recoverSourceText(current);
    rec = { orig, lastApplied: current };
    map.set(attr, rec);
  } else if (current !== rec.lastApplied) {
    const recovered = recoverSourceText(current);
    if (recovered !== current) {
      rec.orig = recovered;
    } else if (getLanguage() === 'zh-CN' && !explicitKey) {
      rec.orig = current;
    } else {
      return;
    }
  }

  if (!shouldTranslateString(rec.orig)) return;
  const translated = tr(rec.orig);
  if (current !== translated) {
    el.setAttribute(attr, translated);
  }
  rec.lastApplied = translated;
}

export function applyDomTranslations(root = document) {
  if (!root) return;
  const doc = root.nodeType === Node.DOCUMENT_NODE ? root : root.ownerDocument || document;

  if (root === document && doc.title) {
    if (!titleRecord) {
      titleRecord = { orig: recoverSourceText(doc.title), lastApplied: doc.title };
    } else if (doc.title !== titleRecord.lastApplied && getLanguage() === 'zh-CN') {
      titleRecord.orig = doc.title;
    }
    if (doc.title === titleRecord.lastApplied || getLanguage() === 'zh-CN') {
      const nextTitle = tr(titleRecord.orig);
      if (doc.title !== nextTitle) doc.title = nextTitle;
      titleRecord.lastApplied = nextTitle;
    }
  }

  const walkRoot = root.nodeType === Node.DOCUMENT_NODE ? (doc.body || doc.documentElement) : root;
  if (!walkRoot) return;

  const elements = [];
  if (walkRoot.nodeType === Node.ELEMENT_NODE) elements.push(walkRoot);
  elements.push(...walkRoot.querySelectorAll('*'));

  for (const el of elements) {
    if (el.closest(SKIP_CONTAINER_SELECTOR)) {
      if (el.matches('svg') && el.hasAttribute('aria-label')) {
        translateAttributeValue(el, 'aria-label');
      }
      continue;
    }

    for (const attr of TRANSLATABLE_ATTRS) {
      if (el.hasAttribute(attr)) {
        translateAttributeValue(el, attr);
      }
    }

    if (el.hasAttribute('data-i18n-dynamic-text')) continue;

    for (const child of el.childNodes) {
      if (child.nodeType !== Node.TEXT_NODE) continue;
      const raw = child.nodeValue;
      if (!raw) continue;
      const normalized = normalizeWs(raw);
      if (!normalized || !shouldTranslateString(normalized)) continue;

      let rec = textNodeRecords.get(child);
      if (!rec) {
        const explicit = el.getAttribute('data-i18n');
        rec = {
          orig: explicit || recoverSourceText(normalized),
          lead: /^\s/.test(raw) ? ' ' : '',
          trail: /\s$/.test(raw) ? ' ' : '',
          lastApplied: raw,
        };
        textNodeRecords.set(child, rec);
      } else if (raw !== rec.lastApplied) {
        const recovered = recoverSourceText(normalized);
        if (recovered !== normalized) {
          // 改写进来的是某种语言的译文（程序渲染，而非用户数据）：换回原文重新翻译
          rec.orig = recovered;
          rec.lead = /^\s/.test(raw) ? ' ' : '';
          rec.trail = /\s$/.test(raw) ? ' ' : '';
        } else if (getLanguage() === 'zh-CN' && !el.hasAttribute('data-i18n')) {
          rec.orig = normalized;
          rec.lead = /^\s/.test(raw) ? ' ' : '';
          rec.trail = /\s$/.test(raw) ? ' ' : '';
        } else {
          continue;
        }
      }

      const translated = tr(rec.orig);
      const nextValue = `${rec.lead}${translated}${rec.trail}`;
      if (child.nodeValue !== nextValue) {
        child.nodeValue = nextValue;
      }
      rec.lastApplied = nextValue;
    }
  }
}

function applyRootAttributes(pref, resolved) {
  const html = document.documentElement;
  html.lang = resolved;
  html.dataset.uiLang = resolved;
  html.dataset.uiLangPref = pref;
}

function notifyChildFrames(pref, resolved) {
  const frame = document.getElementById('automationFrame');
  if (frame && frame.contentWindow) {
    try {
      frame.contentWindow.postMessage({
        source: 'macro-forge-host',
        type: 'host-lang-change',
        pref,
        lang: resolved,
      }, '*');
    } catch { /* ignore */ }
  }
}

function emitLanguageChange(pref, resolved) {
  for (const listener of changeListeners) {
    try {
      listener(resolved, pref);
    } catch (err) {
      console.error('[i18n] language listener failed:', err);
    }
  }
  try {
    window.dispatchEvent(new CustomEvent('superfaye-lang-change', {
      detail: { lang: resolved, pref },
    }));
  } catch { /* ignore */ }
}

export function onLanguageChange(callback) {
  if (typeof callback !== 'function') return () => {};
  changeListeners.add(callback);
  return () => changeListeners.delete(callback);
}

// 界面语言是否要同步给宿主由宿主自己声明（window.__superfayeHost.caps）。
// 未声明的宿主直接跳过，避免每次切语言都发一条注定失败的 RPC。
export async function syncLanguageToBackend(lang = getLanguage()) {
  const caps = window.__superfayeHost && window.__superfayeHost.caps;
  if (!Array.isArray(caps) || !caps.includes('set_ui_language')) return;
  try {
    await apiCall('set_ui_language', lang);
  } catch { /* 静态预览 / 宿主未实现时忽略 */ }
}

// 动态渲染出来的中文（列表、弹窗、属性面板）不会被首轮翻译覆盖，
// 这里用一次节流的 MutationObserver 兜住：只在非中文界面时工作，
// 且已翻译节点会命中 lastApplied 记录，不会产生自我触发的死循环。
let domObserver = null;
let domObserverTimer = 0;

function scheduleDomTranslation() {
  if (domObserverTimer) return;
  domObserverTimer = window.setTimeout(() => {
    domObserverTimer = 0;
    if (getLanguage() === 'zh-CN') return;
    applyDomTranslations(document);
  }, 120);
}

function startDomObserver() {
  if (domObserver || typeof MutationObserver !== 'function' || !document.body) return;
  domObserver = new MutationObserver((records) => {
    for (const record of records) {
      const target = record.target;
      const host = target && target.nodeType === Node.ELEMENT_NODE
        ? target
        : (target && target.parentElement);
      // 控制台输出、宏文件列表这些容器的写入很密集且不该翻译，直接跳过。
      if (host && host.closest && host.closest(SKIP_CONTAINER_SELECTOR)) continue;
      if (record.type === 'childList' && record.addedNodes.length) {
        scheduleDomTranslation();
        return;
      }
      if (record.type === 'characterData') {
        scheduleDomTranslation();
        return;
      }
    }
  });
  domObserver.observe(document.body, {
    childList: true,
    subtree: true,
    characterData: true,
  });
}

export async function setLanguage(pref, { persist = true, syncBackend = true } = {}) {
  const normalizedPref = pref === 'auto' ? 'auto' : (matchLanguageTag(pref) || FALLBACK_LANG);
  const resolved = resolveLanguagePreference(normalizedPref);

  if (persist) {
    savePreferenceRaw(normalizedPref);
  }
  currentPref = normalizedPref;
  currentLang = resolved;
  applyRootAttributes(normalizedPref, resolved);

  const tasks = [loadLocalePack(resolved)];
  if (resolved !== 'zh-CN' && resolved !== 'en') {
    tasks.push(loadLocalePack('en'));
  }
  await Promise.all(tasks);

  applyDomTranslations(document);
  startDomObserver();
  notifyChildFrames(normalizedPref, resolved);
  emitLanguageChange(normalizedPref, resolved);

  if (syncBackend) {
    void syncLanguageToBackend(resolved);
  }
  return resolved;
}

export async function initI18n() {
  const pref = getLanguagePreference();
  const resolved = resolveLanguagePreference(pref);
  currentPref = pref;
  currentLang = resolved;
  applyRootAttributes(pref, resolved);

  const tasks = [loadLocalePack(resolved)];
  if (resolved !== 'zh-CN' && resolved !== 'en') {
    tasks.push(loadLocalePack('en'));
  }
  await Promise.all(tasks);
  applyDomTranslations(document);
  startDomObserver();

  if (!initialized) {
    initialized = true;
    window.addEventListener('storage', (ev) => {
      if (ev.key === LANG_KEY || ev.key === null) {
        const nextPref = getLanguagePreference();
        const nextResolved = resolveLanguagePreference(nextPref);
        if (nextPref !== currentPref || nextResolved !== currentLang) {
          void setLanguage(nextPref, { persist: false, syncBackend: false });
        }
      }
    });

    window.addEventListener('message', (ev) => {
      const data = ev && ev.data;
      if (!data || typeof data !== 'object') return;
      if (data.source === 'macro-forge-host' && data.type === 'host-lang-change') {
        const nextPref = data.pref || getLanguagePreference();
        void setLanguage(nextPref, { persist: false, syncBackend: false });
      }
    });
  }

  return resolved;
}
