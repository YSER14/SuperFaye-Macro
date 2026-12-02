(function () {
  'use strict';

  const bundle = window.__SUPERFAYE_DOCS__;
  const state = {
    currentDocId: null,
    orderedIds: [],
  };

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null && text !== '') node.textContent = text;
    return node;
  }

  function applyTheme(theme) {
    const valid = ['black', 'snow', 'cream'].includes(theme) ? theme : 'cream';
    document.documentElement.dataset.theme = valid;
    document.querySelectorAll('.doc-sw').forEach((btn) => {
      btn.setAttribute('aria-pressed', String(btn.dataset.themeSet === valid));
    });
    try { localStorage.setItem('superfaye-docs-theme', valid); } catch {}
  }

  function initTheme() {
    let saved = 'cream';
    try { saved = localStorage.getItem('superfaye-docs-theme') || 'cream'; } catch {}
    applyTheme(saved);
    document.querySelectorAll('.doc-sw').forEach((btn) => {
      btn.addEventListener('click', () => applyTheme(btn.dataset.themeSet));
    });
  }

  function slugifyHeading(raw, seen) {
    const cleaned = String(raw ?? '')
      .replace(/`([^`]*)`/g, '$1')
      .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
      .replace(/[*_~]+/g, '')
      .trim()
      .toLowerCase()
      .replace(/[^\p{L}\p{N}\s_-]/gu, '')
      .replace(/\s+/g, '-')
      .replace(/-+/g, '-')
      .replace(/^-|-$/g, '') || 'section';
    const count = (seen.get(cleaned) || 0) + 1;
    seen.set(cleaned, count);
    return count === 1 ? cleaned : `${cleaned}-${count}`;
  }

  function resolveRelativeDoc(currentDocId, href) {
    if (!href) return null;
    if (/^(?:https?:\/\/|mailto:)/i.test(href)) {
      return { kind: 'external', href };
    }
    if (href.startsWith('#')) {
      return { kind: 'internal', docId: currentDocId, anchor: href.slice(1) };
    }
    const parts = href.split('#');
    const relTarget = parts[0];
    const anchor = parts[1] || '';
    if (!relTarget.endsWith('.md')) return null;

    const currentFile = (bundle.docs[currentDocId] && bundle.docs[currentDocId].file) || `${currentDocId}.md`;
    const baseParts = currentFile.split('/').slice(0, -1);
    for (const seg of relTarget.split('/')) {
      if (!seg || seg === '.') continue;
      if (seg === '..') baseParts.pop();
      else baseParts.push(seg);
    }
    const normalized = baseParts.join('/');
    for (const [id, doc] of Object.entries(bundle.docs)) {
      if (doc.file === normalized) {
        return { kind: 'internal', docId: id, anchor };
      }
    }
    return null;
  }

  function appendInline(parent, text, currentDocId) {
    const src = String(text ?? '');
    let i = 0;
    let buf = '';
    const flush = () => {
      if (buf) {
        parent.append(document.createTextNode(buf));
        buf = '';
      }
    };
    while (i < src.length) {
      const ch = src[i];
      if (ch === '\\' && i + 1 < src.length) {
        buf += src[i + 1];
        i += 2;
        continue;
      }
      if (ch === '`') {
        const end = src.indexOf('`', i + 1);
        if (end > i + 1) {
          flush();
          parent.append(el('code', 'inline', src.slice(i + 1, end)));
          i = end + 1;
          continue;
        }
      }
      if (src.startsWith('**', i)) {
        const end = src.indexOf('**', i + 2);
        if (end > i + 2) {
          flush();
          const strong = el('strong');
          appendInline(strong, src.slice(i + 2, end), currentDocId);
          parent.append(strong);
          i = end + 2;
          continue;
        }
      }
      if (ch === '[') {
        const m = /^\[([^\]\n]+)\]\(([^()\s]+)\)/.exec(src.slice(i));
        if (m) {
          flush();
          const resolved = resolveRelativeDoc(currentDocId, m[2]);
          if (resolved && resolved.kind === 'external') {
            const a = el('a', '', m[1]);
            a.href = resolved.href;
            a.target = '_blank';
            a.rel = 'noreferrer noopener';
            parent.append(a);
          } else if (resolved && resolved.kind === 'internal') {
            const a = el('a', '', m[1]);
            a.href = resolved.anchor ? `#${resolved.docId}:${resolved.anchor}` : `#${resolved.docId}`;
            a.addEventListener('click', (e) => {
              e.preventDefault();
              openDoc(resolved.docId, resolved.anchor);
            });
            parent.append(a);
          } else {
            parent.append(document.createTextNode(m[1]));
          }
          i += m[0].length;
          continue;
        }
      }
      buf += ch;
      i += 1;
    }
    flush();
  }

  function parseMermaidFlow(code) {
    const lines = code.split('\n').map((l) => l.trim()).filter(Boolean);
    if (!lines.length || !/^(?:flowchart|graph)\s+/i.test(lines[0])) return null;
    const labels = new Map();
    const edges = [];
    const nodeRe = /^([A-Za-z0-9_]+)\s*(?:\["([^"]+)"\]|\[([^\]]+)\]|\(([^)]+)\))?$/;
    for (const line of lines.slice(1)) {
      const tokens = [];
      const arrowRe = /-\.\s*"([^"]+)"\s*\.->|--+>\s*(?:\|([^|]+)\|)?|\.->|--\s*"([^"]+)"\s*-->/g;
      let last = 0;
      let m;
      while ((m = arrowRe.exec(line)) !== null) {
        tokens.push({ kind: 'node', raw: line.slice(last, m.index).trim() });
        tokens.push({ kind: 'edge', label: (m[1] || m[2] || m[3] || '').trim() });
        last = m.index + m[0].length;
      }
      if (!tokens.length) continue;
      tokens.push({ kind: 'node', raw: line.slice(last).trim() });
      let prevId = null;
      let pendingLabel = '';
      for (const tok of tokens) {
        if (tok.kind === 'edge') {
          pendingLabel = tok.label;
        } else {
          const nm = nodeRe.exec(tok.raw);
          if (!nm) { prevId = null; continue; }
          const id = nm[1];
          const lbl = (nm[2] || nm[3] || nm[4] || '').replace(/<br\s*\/?>/gi, ' · ');
          if (lbl) labels.set(id, lbl);
          else if (!labels.has(id)) labels.set(id, id);
          if (prevId) edges.push({ from: prevId, to: id, label: pendingLabel });
          prevId = id;
          pendingLabel = '';
        }
      }
    }
    if (!edges.length) return null;
    return { labels, edges };
  }

  function renderCodeOrMermaid(lang, code) {
    if (lang.toLowerCase() === 'mermaid') {
      const parsed = parseMermaidFlow(code);
      if (parsed) {
        const card = el('div', 'doc-flow-card');
        const head = el('div', 'doc-flow-head');
        head.append(el('span', '', '架构 / 流程图（Mermaid）'));
        const toggle = el('button', 'doc-copy-btn', '源码');
        toggle.type = 'button';
        head.append(toggle);
        const isLinear = parsed.edges.every((e, idx) =>
          !e.label && (idx === 0 || parsed.edges[idx - 1].to === e.from)
        ) && new Set(parsed.edges.map((e) => e.from)).size === parsed.edges.length;
        const body = el('div', isLinear ? 'doc-flow-steps' : 'doc-flow-edges');
        if (isLinear) {
          const order = [parsed.edges[0].from, ...parsed.edges.map((e) => e.to)];
          order.forEach((id, idx) => {
            if (idx > 0) body.append(el('span', 'doc-flow-arrow', '→'));
            body.append(el('div', 'doc-flow-node', parsed.labels.get(id) || id));
          });
        } else {
          for (const edge of parsed.edges) {
            const row = el('div', 'doc-flow-edge-row');
            row.append(el('span', 'doc-flow-node', parsed.labels.get(edge.from) || edge.from));
            row.append(
              el('span', 'doc-flow-arrow', edge.label ? `─ ${edge.label} →` : '→'),
              el('span', 'doc-flow-node', parsed.labels.get(edge.to) || edge.to),
            );
            body.append(row);
          }
        }
        const preWrap = el('div', 'doc-code-block');
        preWrap.hidden = true;
        const pre = el('pre');
        pre.append(el('code', '', code));
        preWrap.append(pre);
        toggle.addEventListener('click', () => {
          const showSrc = preWrap.hidden;
          preWrap.hidden = !showSrc;
          body.hidden = showSrc;
          toggle.textContent = showSrc ? '视图' : '源码';
        });
        card.append(head, body, preWrap);
        return card;
      }
    }

    const wrap = el('div', 'doc-code-block');
    const head = el('div', 'doc-code-head');
    head.append(el('span', '', (lang || 'TEXT').toUpperCase()));
    const copyBtn = el('button', 'doc-copy-btn', '复制');
    copyBtn.type = 'button';
    copyBtn.addEventListener('click', async () => {
      try {
        await navigator.clipboard.writeText(code);
        copyBtn.textContent = '已复制';
      } catch {
        copyBtn.textContent = '复制失败';
      }
      setTimeout(() => { copyBtn.textContent = '复制'; }, 1400);
    });
    head.append(copyBtn);
    const pre = el('pre');
    pre.append(el('code', '', code));
    wrap.append(head, pre);
    return wrap;
  }

  function renderMarkdown(container, markdown, currentDocId) {
    container.replaceChildren();
    const lines = String(markdown ?? '').replace(/\r\n?/g, '\n').split('\n');
    const seenHeadings = new Map();
    let i = 0;

    const isTableSep = (s) => typeof s === 'string' && /^[ \t]*\|?[ \t]*:?-{2,}:?[ \t]*(?:\|[ \t]*:?-{2,}:?[ \t]*)+\|?[ \t]*$/.test(s);

    while (i < lines.length) {
      const line = lines[i];
      if (!line.trim()) { i += 1; continue; }

      const fence = /^[ \t]*(`{3,}|~{3,})[ \t]*([^\s`]*)/.exec(line);
      if (fence) {
        const ch = fence[1][0];
        const len = fence[1].length;
        const lang = fence[2] || '';
        const body = [];
        i += 1;
        while (i < lines.length && !new RegExp(`^[ \\t]*${ch}{${len},}[ \\t]*$`).test(lines[i])) {
          body.push(lines[i]);
          i += 1;
        }
        if (i < lines.length) i += 1;
        container.append(renderCodeOrMermaid(lang, body.join('\n')));
        continue;
      }

      const h = /^[ \t]{0,3}(#{1,6})[ \t]+(.+?)[ \t]*#*[ \t]*$/.exec(line);
      if (h) {
        const level = h[1].length;
        const node = el(`h${level}`);
        node.id = slugifyHeading(h[2], seenHeadings);
        appendInline(node, h[2], currentDocId);
        container.append(node);
        i += 1;
        continue;
      }

      if (/^[ \t]*(?:-{3,}|\*{3,}|_{3,})[ \t]*$/.test(line)) {
        container.append(el('hr'));
        i += 1;
        continue;
      }

      if (line.includes('|') && isTableSep(lines[i + 1] || '')) {
        const splitRow = (row) => {
          const cells = [];
          let cur = '';
          for (let k = 0; k < row.length; k += 1) {
            if (row[k] === '\\' && row[k + 1] === '|') { cur += '|'; k += 1; continue; }
            if (row[k] === '|') { cells.push(cur.trim()); cur = ''; continue; }
            cur += row[k];
          }
          cells.push(cur.trim());
          if (cells[0] === '') cells.shift();
          if (cells[cells.length - 1] === '') cells.pop();
          return cells;
        };
        const headers = splitRow(line);
        i += 2;
        const wrap = el('div', 'doc-table-wrap');
        const table = el('table', 'doc-table');
        const thead = el('thead');
        const hr = el('tr');
        headers.forEach((cell) => {
          const th = el('th');
          appendInline(th, cell, currentDocId);
          hr.append(th);
        });
        thead.append(hr);
        const tbody = el('tbody');
        while (i < lines.length && lines[i].trim() && lines[i].includes('|')) {
          const tr = el('tr');
          splitRow(lines[i]).forEach((cell) => {
            const td = el('td');
            appendInline(td, cell, currentDocId);
            tr.append(td);
          });
          tbody.append(tr);
          i += 1;
        }
        table.append(thead, tbody);
        wrap.append(table);
        container.append(wrap);
        continue;
      }

      if (/^[ \t]*>/.test(line)) {
        const body = [];
        while (i < lines.length && /^[ \t]*>[ \t]?(.*)$/.test(lines[i])) {
          body.push(lines[i].replace(/^[ \t]*>[ \t]?/, ''));
          i += 1;
        }
        const alert = /^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\][ \t]*(.*)$/i.exec(body[0] || '');
        if (alert) {
          const toneMap = { note: 'info', tip: 'tip', important: 'warning', warning: 'warning', caution: 'caution' };
          const tone = toneMap[alert[1].toLowerCase()] || 'info';
          const box = el('div', 'doc-callout');
          box.dataset.tone = tone;
          box.append(el('span', 'doc-callout-title', alert[1].toUpperCase()));
          const rest = [alert[2], ...body.slice(1)].filter(Boolean).join('\n');
          const inner = el('div');
          renderMarkdown(inner, rest, currentDocId);
          box.append(inner);
          container.append(box);
        } else {
          const q = el('blockquote', 'doc-quote');
          renderMarkdown(q, body.join('\n'), currentDocId);
          container.append(q);
        }
        continue;
      }

      const listMatch = /^([ \t]*)([-*+]|\d+[.)])[ \t]+(.*)$/.exec(line);
      if (listMatch) {
        const ordered = /\d/.test(listMatch[2]);
        const listEl = el(ordered ? 'ol' : 'ul');
        while (i < lines.length) {
          const m = /^([ \t]*)([-*+]|\d+[.)])[ \t]+(.*)$/.exec(lines[i]);
          if (!m) break;
          const li = el('li');
          appendInline(li, m[3], currentDocId);
          listEl.append(li);
          i += 1;
        }
        container.append(listEl);
        continue;
      }

      const para = [];
      while (
        i < lines.length
        && lines[i].trim()
        && !/^[ \t]{0,3}#{1,6}[ \t]+/.test(lines[i])
        && !/^[ \t]*(`{3,}|~{3,})/.test(lines[i])
        && !/^[ \t]*>/.test(lines[i])
        && !/^([ \t]*)([-*+]|\d+[.)])[ \t]+/.test(lines[i])
        && !(lines[i].includes('|') && isTableSep(lines[i + 1] || ''))
      ) {
        para.push(lines[i].trim());
        i += 1;
      }
      const p = el('p');
      appendInline(p, para.join(' '), currentDocId);
      container.append(p);
    }
  }

  function renderSidebar() {
    const sidebar = document.getElementById('docSidebar');
    sidebar.replaceChildren();
    state.orderedIds = [];
    for (const sec of bundle.sections || []) {
      const group = el('div', 'doc-nav-group');
      group.append(el('div', 'doc-nav-group-title', sec.title));
      for (const item of sec.items || []) {
        state.orderedIds.push(item.id);
        const btn = el('button', 'doc-nav-btn');
        btn.type = 'button';
        btn.dataset.docId = item.id;
        btn.append(el('span', '', item.title));
        if (item.generated) {
          btn.append(el('span', 'doc-nav-tag', '自动'));
        }
        btn.addEventListener('click', () => {
          document.getElementById('docShell').classList.remove('mobile-nav-open');
          openDoc(item.id);
        });
        group.append(btn);
      }
      sidebar.append(group);
    }
  }

  function renderToc(headings) {
    const tocList = document.getElementById('docTocList');
    tocList.replaceChildren();
    for (const h of headings || []) {
      const li = el('li');
      const a = el('a', `doc-toc-link lvl-${h.level}`, h.text);
      a.href = `#${state.currentDocId}:${h.id}`;
      a.addEventListener('click', (e) => {
        e.preventDefault();
        const target = document.getElementById(h.id);
        if (target) target.scrollIntoView({ behavior: 'smooth', block: 'start' });
      });
      li.append(a);
      tocList.append(li);
    }
  }

  function renderPager(docId) {
    const pager = document.getElementById('docPager');
    pager.replaceChildren();
    const idx = state.orderedIds.indexOf(docId);
    const prevId = idx > 0 ? state.orderedIds[idx - 1] : null;
    const nextId = idx >= 0 && idx + 1 < state.orderedIds.length ? state.orderedIds[idx + 1] : null;

    if (prevId && bundle.docs[prevId]) {
      const btn = el('button', 'doc-pager-btn');
      btn.type = 'button';
      btn.append(el('span', '', '← 上一篇'), el('strong', '', bundle.docs[prevId].title));
      btn.addEventListener('click', () => openDoc(prevId));
      pager.append(btn);
    } else {
      pager.append(el('div'));
    }

    if (nextId && bundle.docs[nextId]) {
      const btn = el('button', 'doc-pager-btn next');
      btn.type = 'button';
      btn.append(el('span', '', '下一篇 →'), el('strong', '', bundle.docs[nextId].title));
      btn.addEventListener('click', () => openDoc(nextId));
      pager.append(btn);
    }
  }

  function openDoc(docId, anchor) {
    const doc = bundle.docs[docId] || bundle.docs[bundle.defaultDoc];
    if (!doc) return;
    state.currentDocId = doc.id;

    const hashTarget = anchor ? `#${doc.id}:${anchor}` : `#${doc.id}`;
    if (window.location.hash !== hashTarget) {
      history.replaceState(null, '', hashTarget);
    }

    document.querySelectorAll('.doc-nav-btn').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.docId === doc.id);
    });

    document.getElementById('docBreadcrumb').textContent = `${doc.sectionTitle} / ${doc.file}`;
    document.getElementById('docPageTitle').textContent = doc.title;
    document.getElementById('docPageSummary').textContent = doc.summary || '';

    const chips = document.getElementById('docMetaChips');
    chips.replaceChildren();
    if (doc.generated) {
      chips.append(el('span', 'doc-chip auto', '由 assets/*.json 自动同步'));
    }
    for (const kw of (doc.keywords || []).slice(0, 6)) {
      chips.append(el('span', 'doc-chip', kw));
    }

    renderMarkdown(document.getElementById('docContent'), doc.content, doc.id);
    renderToc(doc.headings);
    renderPager(doc.id);

    if (anchor) {
      const target = document.getElementById(anchor);
      if (target) {
        target.scrollIntoView({ behavior: 'smooth', block: 'start' });
        return;
      }
    }
    window.scrollTo({ top: 0, behavior: 'auto' });
  }

  function initSearch() {
    const input = document.getElementById('docSearchInput');
    const popover = document.getElementById('docSearchResults');

    function close() { popover.hidden = true; }

    function runSearch(q) {
      const term = q.trim().toLowerCase();
      if (!term) { close(); return; }
      const hits = [];
      for (const id of state.orderedIds) {
        const doc = bundle.docs[id];
        if (!doc) continue;
        let score = 0;
        if (doc.title.toLowerCase().includes(term)) score += 10;
        if ((doc.summary || '').toLowerCase().includes(term)) score += 5;
        if ((doc.keywords || []).some((k) => k.toLowerCase().includes(term))) score += 6;
        const bodyIdx = (doc.plainText || '').toLowerCase().indexOf(term);
        if (bodyIdx >= 0) score += 2;
        if (!score) continue;
        const snippet = bodyIdx >= 0
          ? doc.plainText.slice(Math.max(0, bodyIdx - 28), bodyIdx + 72)
          : doc.summary;
        hits.push({ doc, score, snippet });
      }
      hits.sort((a, b) => b.score - a.score);
      popover.replaceChildren();
      if (!hits.length) {
        popover.append(el('div', 'doc-search-empty', '未找到匹配文档'));
      } else {
        for (const hit of hits.slice(0, 12)) {
          const item = el('button', 'doc-search-item');
          item.type = 'button';
          const head = el('div', 'doc-search-item-head');
          head.append(el('span', '', hit.doc.title), el('span', 'doc-search-item-cat', hit.doc.sectionTitle));
          item.append(head, el('div', 'doc-search-item-snippet', hit.snippet));
          item.addEventListener('click', () => {
            close();
            input.value = '';
            openDoc(hit.doc.id);
          });
          popover.append(item);
        }
      }
      popover.hidden = false;
    }

    input.addEventListener('input', () => runSearch(input.value));
    input.addEventListener('focus', () => { if (input.value.trim()) runSearch(input.value); });
    document.addEventListener('click', (e) => {
      if (!e.target.closest('.doc-search-wrap')) close();
    });
    document.addEventListener('keydown', (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        input.focus();
        input.select();
      } else if (e.key === 'Escape') {
        close();
      }
    });
  }

  function init() {
    if (!bundle || !bundle.docs) {
      document.getElementById('docPageTitle').textContent = '未找到 docs-bundle.js 数据包，请先运行 node scripts/sync-docs.mjs';
      return;
    }
    initTheme();
    document.getElementById('docVersionBadge').textContent = `文档系统 · v${bundle.version || '2.0.0'}`;
    renderSidebar();
    initSearch();

    document.getElementById('btnMobileNav').addEventListener('click', () => {
      document.getElementById('docShell').classList.toggle('mobile-nav-open');
    });

    const rawHash = decodeURIComponent(window.location.hash.replace(/^#/, ''));
    const [docId, anchor] = rawHash.split(':');
    openDoc(bundle.docs[docId] ? docId : bundle.defaultDoc, anchor);
  }

  document.addEventListener('DOMContentLoaded', init);
})();
