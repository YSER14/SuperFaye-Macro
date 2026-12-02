#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT = path.resolve(__dirname, '..');
const DOCS_DIR = path.join(ROOT, 'docs');
const ASSETS_DIR = path.join(ROOT, 'assets');
const WEBUI_DOCS_DIR = path.join(ROOT, 'webui', 'docs');

const CHECK_ONLY = process.argv.includes('--check');

function readJson(relPath) {
  const full = path.join(ROOT, relPath);
  return JSON.parse(fs.readFileSync(full, 'utf8'));
}

function normalizeLf(text) {
  return String(text ?? '').replace(/\r\n?/g, '\n');
}

function escapeCell(value) {
  return String(value ?? '')
    .replace(/\r\n?/g, ' ')
    .replace(/\n/g, ' ')
    .replace(/\|/g, '\\|')
    .trim();
}

function formatJsonInline(val) {
  if (val === undefined) return '`undefined`';
  const raw = JSON.stringify(val);
  if (raw.length > 64) {
    return `\`${escapeCell(raw.slice(0, 61))}...\``;
  }
  return `\`${escapeCell(raw)}\``;
}

export function slugifyHeading(raw, seen = new Map()) {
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

function stripInlineMarkdown(text) {
  return String(text ?? '')
    .replace(/`([^`]*)`/g, '$1')
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/\*\*([^*]+)\*\*/g, '$1')
    .replace(/__([^_]+)__/g, '$1')
    .replace(/\*([^*]+)\*/g, '$1')
    .replace(/~~([^~]+)~~/g, '$1')
    .replace(/==([^=]+)==/g, '$1')
    .trim();
}

function extractHeadings(markdown) {
  const lines = normalizeLf(markdown).split('\n');
  const headings = [];
  const seen = new Map();
  let inFence = false;
  let fenceChar = '';
  let fenceLen = 0;

  for (const line of lines) {
    const fence = /^[ \t]*(`{3,}|~{3,})/.exec(line);
    if (fence) {
      const ch = fence[1][0];
      const len = fence[1].length;
      if (!inFence) {
        inFence = true;
        fenceChar = ch;
        fenceLen = len;
      } else if (ch === fenceChar && len >= fenceLen) {
        inFence = false;
      }
      continue;
    }
    if (inFence) continue;
    const m = /^[ \t]{0,3}(#{1,6})[ \t]+(.+?)[ \t]*#*[ \t]*$/.exec(line);
    if (!m) continue;
    const level = m[1].length;
    const text = stripInlineMarkdown(m[2]);
    const id = slugifyHeading(text, seen);
    if (level >= 2 && level <= 4) {
      headings.push({ level, text, id });
    }
  }
  return headings;
}

function extractAllHeadingIds(markdown) {
  const lines = normalizeLf(markdown).split('\n');
  const ids = new Set();
  const seen = new Map();
  let inFence = false;
  let fenceChar = '';
  let fenceLen = 0;
  for (const line of lines) {
    const fence = /^[ \t]*(`{3,}|~{3,})/.exec(line);
    if (fence) {
      const ch = fence[1][0];
      const len = fence[1].length;
      if (!inFence) {
        inFence = true;
        fenceChar = ch;
        fenceLen = len;
      } else if (ch === fenceChar && len >= fenceLen) {
        inFence = false;
      }
      continue;
    }
    if (inFence) continue;
    const m = /^[ \t]{0,3}(#{1,6})[ \t]+(.+?)[ \t]*#*[ \t]*$/.exec(line);
    if (!m) continue;
    ids.add(slugifyHeading(stripInlineMarkdown(m[2]), seen));
  }
  return ids;
}

function markdownToPlainText(markdown) {
  return normalizeLf(markdown)
    .replace(/```[\s\S]*?```/g, (block) => {
      return block.replace(/^```[^\n]*\n?/, '').replace(/```$/, '');
    })
    .replace(/\[!([A-Za-z]+)\]/g, '$1')
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/^[ \t]*#{1,6}[ \t]+/gm, '')
    .replace(/^[ \t]*>[ \t]?/gm, '')
    .replace(/[*_`~|>]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

function generateNodesDoc() {
  const nodes = readJson('assets/node_catalog.json');
  const categoryOrder = [
    'flow',
    'action',
    'control',
    'script_block',
    'detection',
    'monitor',
    'preset',
    'variable',
    'utility',
    'plugin',
  ];
  const categoryTitles = {
    flow: '流程起止（flow）',
    action: '键鼠与基础动作（action）',
    control: '控制流与状态机（control）',
    script_block: '宏脚本块（script_block）',
    detection: '屏幕检测（detection）',
    monitor: '持续监视（monitor）',
    preset: '高频预设组合（preset）',
    variable: '变量读写与处理（variable）',
    utility: '常量与运算工具（utility）',
    plugin: '启动器插件联动（plugin）',
  };

  const grouped = new Map();
  for (const cat of categoryOrder) grouped.set(cat, []);
  for (const node of nodes) {
    const cat = node.category || 'utility';
    if (!grouped.has(cat)) grouped.set(cat, []);
    grouped.get(cat).push(node);
  }

  const lines = [];
  lines.push('# 自动化节点目录（自动同步）');
  lines.push('');
  lines.push('> [!NOTE]');
  lines.push(`> 本页由 \`scripts/sync-docs.mjs\` 从 \`assets/node_catalog.json\` 自动生成，当前共收录 **${nodes.length} 个独立节点**、**${grouped.size} 个分类**。修改节点定义后请执行 \`node scripts/sync-docs.mjs\` 同步更新。`);
  lines.push('');
  lines.push('## 分类总览');
  lines.push('');
  lines.push('| 分类 | 数量 | 包含节点 |');
  lines.push('| --- | --- | --- |');
  for (const [cat, items] of grouped.entries()) {
    if (!items.length) continue;
    const label = categoryTitles[cat] || cat;
    const names = items.map((n) => `\`${n.display_name}\``).join(' · ');
    lines.push(`| ${escapeCell(label)} | ${items.length} | ${names} |`);
  }
  lines.push('');

  for (const [cat, items] of grouped.entries()) {
    if (!items.length) continue;
    lines.push(`## ${categoryTitles[cat] || cat}`);
    lines.push('');
    lines.push('| 节点名称 | 类型标识 (`type`) | 输入端口 | 输出端口 | 参数数量 |');
    lines.push('| --- | --- | --- | --- | --- |');
    for (const node of items) {
      const ins = (node.inputs || []).map((p) => `\`${p.name}:${p.type}\``).join(', ') || '无';
      const outs = (node.outputs || []).map((p) => `\`${p.name}:${p.type}\``).join(', ') || '无';
      const pCount = Object.keys(node.params_schema || {}).length;
      lines.push(`| **${escapeCell(node.display_name)}** | \`${escapeCell(node.type)}\` | ${ins} | ${outs} | ${pCount} |`);
    }
    lines.push('');

    for (const node of items) {
      lines.push(`### ${node.display_name}（\`${node.type}\`）`);
      lines.push('');
      const ins = (node.inputs || []).map((p) => `\`${p.name}\` (${p.type})`).join('、') || '无';
      const outs = (node.outputs || []).map((p) => `\`${p.name}\` (${p.type})`).join('、') || '无';
      lines.push(`- **输入端口**：${ins}`);
      lines.push(`- **输出端口**：${outs}`);
      if (node.handler) {
        lines.push(`- **执行处理器**：\`${node.handler}\``);
      }

      const params = Object.entries(node.params_schema || {});
      if (!params.length) {
        lines.push('- **节点参数**：该节点无额外配置参数。');
        lines.push('');
        continue;
      }

      lines.push('');
      lines.push('| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |');
      lines.push('| --- | --- | --- | --- | --- |');
      for (const [key, spec] of params) {
        const typeStr = `\`${escapeCell(spec.type || 'any')}\``;
        const defStr = formatJsonInline(spec.default);
        const notes = [];
        const enumVals = spec.enum || spec.options;
        if (Array.isArray(enumVals) && enumVals.length) {
          notes.push(`枚举: ${enumVals.map((v) => `\`${escapeCell(v)}\``).join(' / ')}`);
        }
        if (spec.format) notes.push(`格式: \`${escapeCell(spec.format)}\``);
        if (spec.varRef) notes.push('支持变量/数据线引用');
        if (spec.showWhen) notes.push(`显示条件: \`${escapeCell(spec.showWhen)}\``);
        const condStr = notes.join('；') || '—';
        const descParts = [];
        if (spec.label && spec.label !== spec.description) descParts.push(`**${escapeCell(spec.label)}**`);
        if (spec.description) descParts.push(escapeCell(spec.description));
        lines.push(`| \`${escapeCell(key)}\` | ${typeStr} | ${defStr} | ${condStr} | ${descParts.join('：') || '—'} |`);
      }
      lines.push('');
    }
  }

  return `${lines.join('\n').trimEnd()}\n`;
}

function formatDependsOn(dependsOn) {
  if (!Array.isArray(dependsOn) || !dependsOn.length) return '';
  return dependsOn
    .map((d) => {
      const ref = d.section ? `${d.section}.${d.key}` : d.key;
      return `\`${ref} == ${JSON.stringify(d.value)}\``;
    })
    .join(' 且 ');
}

function generateParamsDoc() {
  const defaults = readJson('assets/param_defaults.json');
  const meta = readJson('assets/metadata_catalog.json');
  const sectionMeta = meta.SECTION_META || {};
  const paramDocs = meta.PARAM_DOCS || {};
  const paramSchema = meta.PARAM_SCHEMA || {};

  const sections = Object.keys(defaults);
  const totalCount = sections.reduce((sum, s) => sum + Object.keys(defaults[s] || {}).length, 0);

  const lines = [];
  lines.push('# 全局参数参考（自动同步）');
  lines.push('');
  lines.push('> [!NOTE]');
  lines.push(`> 本页由 \`scripts/sync-docs.mjs\` 从 \`assets/param_defaults.json\` 与 \`assets/metadata_catalog.json\` 自动生成，共包含 **${sections.length} 个分组**、**${totalCount} 项参数**。所有默认值均为脱敏后的开箱安全值，运行时持久化在项目根目录 \`webui_param_config.json\`。`);
  lines.push('');
  lines.push('## 参数分组总览');
  lines.push('');
  lines.push('| 分组键 (`section`) | 界面标题 | 后端模块 | 参数数量 |');
  lines.push('| --- | --- | --- | --- |');
  for (const sec of sections) {
    const sm = sectionMeta[sec] || {};
    const count = Object.keys(defaults[sec] || {}).length;
    lines.push(`| \`${sec}\` | ${escapeCell(sm.title || sec)} | \`${escapeCell(sm.source || sec)}\` | ${count} |`);
  }
  lines.push('');

  for (const sec of sections) {
    const sm = sectionMeta[sec] || {};
    const secDefaults = defaults[sec] || {};
    const secSchema = paramSchema[sec] || {};
    const keys = Object.keys(secDefaults);

    lines.push(`## ${sm.title || sec}（\`${sec}\`）`);
    lines.push('');
    lines.push('| 参数键 | 界面名称 | 层级 / 类型 | 默认值 | 说明与建议 |');
    lines.push('| --- | --- | --- | --- | --- |');

    const extraNotes = [];
    for (const key of keys) {
      const defVal = secDefaults[key];
      const schema = secSchema[key] || {};
      const doc = paramDocs[`${sec}.${key}`] || {};
      const tier = schema.tier === 'basic' ? '基础' : schema.tier === 'advanced' ? '高级' : '通用';
      const type = schema.type || (Array.isArray(defVal) ? 'list' : typeof defVal);
      const label = schema.label || key;
      const summaryParts = [];
      if (doc.desc) summaryParts.push(escapeCell(doc.desc));
      else if (schema.hint) summaryParts.push(escapeCell(schema.hint));
      if (doc.recommend) summaryParts.push(`**建议**：${escapeCell(doc.recommend)}`);
      if (Array.isArray(schema.options) && schema.options.length) {
        summaryParts.push(`可选值：${schema.options.map((o) => `\`${escapeCell(o)}\``).join(' / ')}`);
      }
      const dep = formatDependsOn(schema.depends_on);
      if (dep) summaryParts.push(`依赖：${dep}`);

      lines.push(`| \`${escapeCell(key)}\` | ${escapeCell(label)} | ${tier} · \`${escapeCell(type)}\` | ${formatJsonInline(defVal)} | ${summaryParts.join('；') || '—'} |`);

      if (schema.hint && doc.desc && schema.hint !== doc.desc) {
        extraNotes.push(`- \`${sec}.${key}\` 提示：${schema.hint}`);
      }
      if (doc.example) {
        extraNotes.push(`- \`${sec}.${key}\` 示例：\`${doc.example}\``);
      }
    }
    lines.push('');
    if (extraNotes.length) {
      lines.push('**补充说明与示例**：');
      lines.push('');
      lines.push(...extraNotes);
      lines.push('');
    }
  }

  return `${lines.join('\n').trimEnd()}\n`;
}

function classifyKey(name, vk) {
  if (/^[a-z]$/.test(name)) return '字母键（A–Z）';
  if (/^[0-9]$/.test(name)) return '主键盘数字（0–9）';
  if (name.startsWith('num_') || name.startsWith('numpad')) return '小键盘（Numpad）';
  if (/^f\d{1,2}$/.test(name)) return '功能键（F1–F24）';
  if (name.startsWith('mouse_') || ['lbutton', 'rbutton', 'mbutton', 'xbutton1', 'xbutton2'].includes(name)) return '鼠标按键';
  if (['ctrl', 'lctrl', 'rctrl', 'ctrl_l', 'ctrl_r', 'shift', 'lshift', 'rshift', 'shift_l', 'shift_r', 'alt', 'lalt', 'ralt', 'alt_l', 'alt_r', 'win', 'lwin', 'rwin', 'cmd', 'apps', 'menu'].includes(name)) {
    return '修饰键与系统键';
  }
  if (['left', 'right', 'up', 'down', 'left_arrow', 'right_arrow', 'up_arrow', 'down_arrow', 'home', 'end', 'page_up', 'page_down', 'insert', 'delete', 'back', 'backspace', 'tab', 'enter', 'return', 'esc', 'space', 'caps_lock', 'scroll_lock', 'num_lock', 'pause', 'print_screen'].includes(name)) {
    return '导航与编辑控制键';
  }
  if (name.startsWith('media_') || name.startsWith('volume_') || name.startsWith('browser_') || name.startsWith('launch_')) {
    return '多媒体与浏览器键';
  }
  if (vk >= 0xBA && vk <= 0xE2) return '标点与 OEM 符号键';
  return '其他特殊键';
}

function formatScanOverride(rawVal) {
  if (rawVal === undefined || rawVal === null) return null;
  const scan = Number(rawVal);
  if (!Number.isFinite(scan)) return null;
  if (scan === 0) return '回退为虚拟键码 `VIRTUAL_KEY` (`0`)';
  const high = (scan >>> 8) & 0xFF;
  const low = scan & 0xFF;
  const hex = `0x${scan.toString(16).toUpperCase().padStart(4, '0')}`;
  const lowHex = `0x${low.toString(16).toUpperCase().padStart(2, '0')}`;
  if (high === 0xE0) {
    return `\`${hex}\`（扫描码 \`${lowHex}\` + 扩展键 \`E0\`）`;
  }
  return `\`${hex}\`（扫描码 \`${lowHex}\`）`;
}

function generateKeysDoc() {
  const keyCat = readJson('assets/key_catalog.json');
  const vkMap = keyCat.VK_MAP || {};
  const aliases = keyCat.KEY_ALIASES || {};
  const scanOverrides = keyCat.KEY_SCAN_OVERRIDES || {};

  const vkToNames = new Map();
  for (const [name, vk] of Object.entries(vkMap)) {
    const key = String(vk);
    if (!vkToNames.has(key)) vkToNames.set(key, []);
    vkToNames.get(key).push(name);
  }

  const groups = new Map();
  const groupOrder = [
    '修饰键与系统键',
    '导航与编辑控制键',
    '字母键（A–Z）',
    '主键盘数字（0–9）',
    '功能键（F1–F24）',
    '小键盘（Numpad）',
    '标点与 OEM 符号键',
    '多媒体与浏览器键',
    '其他特殊键',
  ];
  for (const g of groupOrder) groups.set(g, []);

  for (const [name, vk] of Object.entries(vkMap)) {
    const g = classifyKey(name, vk);
    if (!groups.has(g)) groups.set(g, []);
    groups.get(g).push([name, vk]);
  }

  const lines = [];
  lines.push('# 键位名称与扫描码（自动同步）');
  lines.push('');
  lines.push('> [!NOTE]');
  lines.push(`> 本页由 \`scripts/sync-docs.mjs\` 从 \`assets/key_catalog.json\` 自动生成：共收录 **${Object.keys(vkMap).length} 个键盘键名入口**、**${Object.keys(aliases).length} 条别名映射**、**${Object.keys(scanOverrides).length} 条扫描码显式覆盖**。在宏 JSON 行（\`kd\` / \`ku\`）与绑定配置中请使用标准小写键名或别名。`);
  lines.push('');
  lines.push('## 鼠标按键与触发键命名');
  lines.push('');
  lines.push('- **宏动作 `md` / `mu`**：支持 `left`（左键）、`right`（右键）、`middle`（中键）、`x1`（侧键 1）、`x2`（侧键 2）。');
  lines.push('- **绑定方案触发键 / 浮层键位**：鼠标事件使用 `mouse_left`、`mouse_right`、`mouse_middle`、`mouse_x1`、`mouse_x2`、`wheel_up`、`wheel_down`。');
  lines.push('');
  lines.push('## 标准虚拟键码表（`VK_MAP`）');
  lines.push('');

  for (const [groupName, entries] of groups.entries()) {
    if (!entries.length) continue;
    lines.push(`### ${groupName}`);
    lines.push('');
    lines.push('| 键名 | 十六进制 VK | 十进制 VK | 显式扫描码覆盖 |');
    lines.push('| --- | --- | --- | --- |');
    for (const [name, vk] of entries) {
      const hex = `0x${Number(vk).toString(16).toUpperCase().padStart(2, '0')}`;
      const ovStr = formatScanOverride(scanOverrides[String(vk)]) || '默认 `MapVirtualKeyW`';
      lines.push(`| \`${escapeCell(name)}\` | \`${hex}\` | ${vk} | ${ovStr} |`);
    }
    lines.push('');
  }

  lines.push('## 常用键名别名（`KEY_ALIASES`）');
  lines.push('');
  lines.push('输入别名会自动归一化为右侧标准键名：');
  lines.push('');
  lines.push('| 输入别名 | 归一化标准键名 |');
  lines.push('| --- | --- |');
  for (const [alias, canonical] of Object.entries(aliases)) {
    lines.push(`| \`${escapeCell(alias)}\` | \`${escapeCell(canonical)}\` |`);
  }
  lines.push('');

  lines.push('## 扫描码覆盖表（`KEY_SCAN_OVERRIDES`）');
  lines.push('');
  lines.push('以下按键在 `SendInput` 与 `Interception` 驱动注入时通过虚拟键码（VK）命中显式扫描码覆盖规则（避免 `MapVirtualKeyW` 对扩展键返回不完整扫描码）：');
  lines.push('');
  lines.push('| VK 码 | 对应键名 | 覆盖说明 |');
  lines.push('| --- | --- | --- |');
  for (const [vkStr, rawVal] of Object.entries(scanOverrides)) {
    const vkNum = Number(vkStr);
    const hexVk = `0x${vkNum.toString(16).toUpperCase().padStart(2, '0')}`;
    const names = (vkToNames.get(String(vkNum)) || []).map((n) => `\`${escapeCell(n)}\``).join(' / ') || '—';
    const desc = formatScanOverride(rawVal) || '—';
    lines.push(`| \`${hexVk}\` (${vkNum}) | ${names} | ${desc} |`);
  }
  lines.push('');

  return `${lines.join('\n').trimEnd()}\n`;
}

function checkRelativeLinks(docId, fileRel, markdown, idByRelFile, headingIdsByDoc) {
  const errors = [];
  const lines = normalizeLf(markdown).split('\n');
  let inFence = false;
  let fenceChar = '';
  let fenceLen = 0;

  for (let lineIdx = 0; lineIdx < lines.length; lineIdx += 1) {
    const line = lines[lineIdx];
    const fence = /^[ \t]*(`{3,}|~{3,})/.exec(line);
    if (fence) {
      const ch = fence[1][0];
      const len = fence[1].length;
      if (!inFence) {
        inFence = true;
        fenceChar = ch;
        fenceLen = len;
      } else if (ch === fenceChar && len >= fenceLen) {
        inFence = false;
      }
      continue;
    }
    if (inFence) continue;

    // Strip inline code spans before scanning links
    const stripped = line.replace(/`[^`]*`/g, '');
    const re = /\[[^\]]+\]\(([^()\s]+)\)/g;
    let match;
    while ((match = re.exec(stripped)) !== null) {
      const href = match[1];
      if (/^(?:https?:\/\/|mailto:)/i.test(href)) continue;
      if (href.startsWith('#')) {
        const anchor = href.slice(1).toLowerCase();
        const ownIds = headingIdsByDoc.get(docId);
        if (ownIds && !ownIds.has(anchor)) {
          errors.push(`${fileRel}:${lineIdx + 1}: 找不到页内锚点 "${href}"`);
        }
        continue;
      }

      const [rawTarget, rawAnchor] = href.split('#');
      if (rawTarget.endsWith('.md')) {
        const resolvedRel = path.posix.normalize(
          path.posix.join(path.posix.dirname(fileRel.replace(/\\/g, '/')), rawTarget),
        );
        const targetId = idByRelFile.get(resolvedRel);
        if (!targetId) {
          errors.push(`${fileRel}:${lineIdx + 1}: 相对链接 "${href}" 未命中 manifest 中的文档 (${resolvedRel})`);
          continue;
        }
        if (rawAnchor) {
          const targetIds = headingIdsByDoc.get(targetId);
          if (targetIds && !targetIds.has(rawAnchor.toLowerCase())) {
            errors.push(`${fileRel}:${lineIdx + 1}: 跨页锚点 "${href}" 在 ${targetId} 中不存在`);
          }
        }
      }
    }
  }
  return errors;
}

function writeOrCheck(filePath, content, drifted) {
  const normalized = normalizeLf(content);
  const existing = fs.existsSync(filePath) ? normalizeLf(fs.readFileSync(filePath, 'utf8')) : null;
  if (existing === normalized) return false;
  if (CHECK_ONLY) {
    drifted.push(path.relative(ROOT, filePath).replace(/\\/g, '/'));
    return false;
  }
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, normalized, 'utf8');
  return true;
}

function main() {
  const drifted = [];
  const updated = [];

  const generatedFiles = [
    [path.join(DOCS_DIR, 'reference', 'nodes.md'), generateNodesDoc()],
    [path.join(DOCS_DIR, 'reference', 'params.md'), generateParamsDoc()],
    [path.join(DOCS_DIR, 'reference', 'keys.md'), generateKeysDoc()],
  ];

  for (const [targetPath, content] of generatedFiles) {
    if (writeOrCheck(targetPath, content, drifted)) {
      updated.push(path.relative(ROOT, targetPath).replace(/\\/g, '/'));
    }
  }

  const manifest = readJson('docs/manifest.json');
  const idByRelFile = new Map();
  const docs = {};
  const headingIdsByDoc = new Map();

  for (const section of manifest.sections || []) {
    for (const item of section.items || []) {
      const rel = item.file.replace(/\\/g, '/');
      idByRelFile.set(rel, item.id);
    }
  }

  const missingFiles = [];
  for (const section of manifest.sections || []) {
    for (const item of section.items || []) {
      const rel = item.file.replace(/\\/g, '/');
      const fullPath = path.join(DOCS_DIR, rel);
      if (!fs.existsSync(fullPath)) {
        missingFiles.push(rel);
        continue;
      }
      const raw = normalizeLf(fs.readFileSync(fullPath, 'utf8'));
      const headings = extractHeadings(raw);
      headingIdsByDoc.set(item.id, extractAllHeadingIds(raw));
      docs[item.id] = {
        id: item.id,
        file: rel,
        sectionId: section.id,
        sectionTitle: section.title,
        title: item.title,
        summary: item.summary || '',
        keywords: item.keywords || [],
        generated: Boolean(item.generated),
        relatedTabs: item.relatedTabs || [],
        headings,
        content: raw,
        plainText: markdownToPlainText(raw),
      };
    }
  }

  if (missingFiles.length) {
    console.error('Missing manifest doc files:\n  - ' + missingFiles.join('\n  - '));
    process.exit(1);
  }

  const linkErrors = [];
  for (const doc of Object.values(docs)) {
    linkErrors.push(...checkRelativeLinks(doc.id, doc.file, doc.content, idByRelFile, headingIdsByDoc));
  }
  if (linkErrors.length) {
    console.error('Broken internal doc links detected:\n  - ' + linkErrors.join('\n  - '));
    process.exit(1);
  }

  const bundle = {
    title: manifest.title,
    version: manifest.version,
    defaultDoc: manifest.defaultDoc,
    tabDefaultDoc: manifest.tabDefaultDoc || {},
    sections: manifest.sections,
    docs,
  };

  const jsonPayload = `${JSON.stringify(bundle, null, 2)}\n`;
  const jsPayload = `/* Auto-generated by scripts/sync-docs.mjs — do not edit manually. */\nwindow.__SUPERFAYE_DOCS__ = ${JSON.stringify(bundle)};\n`;

  if (writeOrCheck(path.join(WEBUI_DOCS_DIR, 'docs-data.json'), jsonPayload, drifted)) {
    updated.push('webui/docs/docs-data.json');
  }
  if (writeOrCheck(path.join(DOCS_DIR, 'docs-bundle.js'), jsPayload, drifted)) {
    updated.push('docs/docs-bundle.js');
  }

  if (CHECK_ONLY) {
    if (drifted.length) {
      console.error('Generated docs are out of sync. Run `node scripts/sync-docs.mjs`:\n  - ' + drifted.join('\n  - '));
      process.exit(1);
    }
    console.log(`[sync-docs] OK (${Object.keys(docs).length} docs verified, 0 broken links)`);
    return;
  }

  console.log(`[sync-docs] Synced ${Object.keys(docs).length} docs` + (updated.length ? ` (updated: ${updated.join(', ')})` : ' (all up to date)'));
}

main();
