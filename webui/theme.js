/* 主题、字体与语言偏好在主控台和自动化编辑器之间共享。 */
'use strict';

(function () {
    var THEME_KEY = 'macrodriver-theme';
    var FONT_KEY = 'macrodriver-ui-font';
    var LANG_KEY = 'macrodriver-ui-lang';
    var THEMES = ['black', 'snow', 'cream'];
    var SUPPORTED_LANGS = [
        'zh-CN', 'zh-TW', 'en', 'ja', 'ko', 'es', 'pt-BR',
        'fr', 'de', 'ru', 'it', 'vi', 'id', 'tr'
    ];
    // 浏览器语言标签 → 界面语言。与 modules/core/i18n.js 的 matchLanguageTag 保持一致。
    var LANG_ALIASES = {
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
        'tr': 'tr', 'tr-tr': 'tr'
    };
    var LEGACY_FONTS = new Map([
        ['yahei', 'Microsoft YaHei'], ['dengxian', 'DengXian'], ['simhei', 'SimHei'],
        ['simsun', 'SimSun'], ['kaiti', 'KaiTi'],
    ]);
    var html = document.documentElement;

    function readPreference(key) {
        try { return localStorage.getItem(key); } catch (e) { return null; }
    }

    function savePreference(key, value) {
        try { localStorage.setItem(key, value); } catch (e) { /* 忽略 */ }
    }

    function matchLanguageTag(tag) {
        var raw = String(tag == null ? '' : tag).replace(/_/g, '-').toLowerCase();
        if (!raw) return null;
        if (LANG_ALIASES[raw]) return LANG_ALIASES[raw];
        var base = raw.split('-')[0];
        return LANG_ALIASES[base] || null;
    }

    function resolveLanguagePreference(pref) {
        if (pref === 'auto') {
            var list = (navigator.languages && navigator.languages.length) ? navigator.languages : [navigator.language];
            for (var i = 0; i < list.length; i++) {
                var hit = matchLanguageTag(list[i]);
                if (hit) return hit;
            }
            return 'en';
        }
        return matchLanguageTag(pref) || 'zh-CN';
    }

    function applyLanguageToRoot(pref) {
        var resolved = resolveLanguagePreference(pref);
        html.lang = resolved;
        html.dataset.uiLang = resolved;
        html.dataset.uiLangPref = (pref === 'auto' || matchLanguageTag(pref)) ? pref : 'zh-CN';
        return resolved;
    }

    window.__superfayeThemeLang = {
        key: LANG_KEY,
        supported: SUPPORTED_LANGS.slice(),
        resolve: resolveLanguagePreference,
        applyRoot: applyLanguageToRoot,
    };

    function applyThemeToRoot(theme) {
        if (theme === 'cream') {
            html.removeAttribute('data-theme');
        } else {
            html.setAttribute('data-theme', theme);
        }
    }

    function applyTheme(theme) {
        if (THEMES.indexOf(theme) < 0) theme = 'black';
        html.classList.add('theme-anim');
        applyThemeToRoot(theme);
        document.querySelectorAll('.sw[data-theme-set]').forEach(function (btn) {
            btn.setAttribute('aria-pressed', String(btn.dataset.themeSet === theme));
        });
        window.setTimeout(function () { html.classList.remove('theme-anim'); }, 300);
    }

    function currentTheme() {
        var saved = readPreference(THEME_KEY);
        if (THEMES.indexOf(saved) >= 0) return saved;
        return window.matchMedia && window.matchMedia('(prefers-color-scheme: light)').matches
            ? 'snow' : 'black';
    }

    function applyFont(preference) {
        var font = LEGACY_FONTS.get(preference);
        if (!font && preference) {
            try { font = JSON.parse(preference); } catch (e) { /* 忽略旧的无效设置 */ }
        }
        if (typeof font === 'string' && font.trim() && !/[\x00-\x1f\x7f]/.test(font)) {
            var family = '"' + font.replace(/["\\]/g, '\\$&') + '"';
            html.style.setProperty('--font-sans', family + ', var(--font-sans-default)');
            html.dataset.uiFont = font;
        } else {
            html.style.removeProperty('--font-sans');
            html.removeAttribute('data-ui-font');
        }
    }

    function init() {
        applyTheme(currentTheme());
        document.querySelectorAll('.sw[data-theme-set]').forEach(function (btn) {
            btn.addEventListener('click', function () {
                var theme = btn.dataset.themeSet;
                savePreference(THEME_KEY, theme);
                applyTheme(theme);
            });
        });

        var fontSelect = document.getElementById('uiFontSelect');
        applyFont(readPreference(FONT_KEY));
        if (fontSelect) {
            fontSelect.addEventListener('change', function () {
                var preference = JSON.stringify(fontSelect.value);
                savePreference(FONT_KEY, preference);
                applyFont(preference);
            });
        }

        window.addEventListener('storage', function (ev) {
            if (ev.key === THEME_KEY && ev.newValue) applyTheme(ev.newValue);
            if (ev.key === FONT_KEY || ev.key === null) applyFont(ev.newValue);
            if (ev.key === LANG_KEY || ev.key === null) applyLanguageToRoot(readPreference(LANG_KEY));
        });
    }

    // 在样式表加载前应用已保存的外观。
    applyThemeToRoot(currentTheme());
    applyFont(readPreference(FONT_KEY));
    applyLanguageToRoot(readPreference(LANG_KEY));

    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', init);
    } else {
        init();
    }
})();
