/* QuickCaps static UI i18n: zh-CN source strings -> en-US display strings. */
(function () {
  'use strict';

  const SUPPORTED = ['zh-CN', 'en-US'];

  /* 中文源串 → 英文。长串优先，避免短词把长句拆坏。 */
  const DICT = {
    '关于 快键 QuickCaps': 'About QuickCaps',
    '退出 快键 QuickCaps': 'Quit QuickCaps',
    '暂停 快键 QuickCaps': 'Pause QuickCaps',
    '恢复 快键 QuickCaps': 'Resume QuickCaps',
    '快键 QuickCaps': 'QuickCaps',

    '打开偏好设置': 'Open Preferences',
    '快捷键速查表': 'Cheat Sheet',
    '编辑键位': 'Edit Keymap',
    '键盘图': 'Keyboard Map',
    '无动作（吞键）': 'No Action (Swallow Key)',
    '切换 CapsLock': 'Toggle CapsLock',
    '发送按键 ': 'Send Keys ',
    '发送按键': 'Send Keys',
    '输入文本': 'Type Text',
    '复制到槽位': 'Copy to Slot',
    '剪切到槽位': 'Cut to Slot',
    '粘贴槽位': 'Paste Slot',
    '无格式粘贴槽位': 'Paste Unformatted Slot',
    '绑定当前窗口': 'Bind Current Window',
    '激活窗口': 'Activate Window',
    '进入层': 'Enter Layer',
    '切换层': 'Toggle Layer',
    '替换层': 'Swap Layer',
    '退出当前层': 'Exit Current Layer',
    '运行命令': 'Run Command',
    '包裹选区': 'Wrap Selection',
    '动作序列': 'Action Sequence',
    '无动作': 'No Action',
    '继续': 'Continue',
    '吞掉按键': 'Swallow Key',
    '透传给系统': 'Pass Through to OS',
    '（无）': '(None)',
    '轻按 ': 'Tap ',
    '短按 ': 'Short Press ',
    '按住 ': 'Hold ',
    '长按 ': 'Long Press ',
    '双击 ': 'Double Tap ',
    ' 步）': ' steps)',
    '（': ' (',
    '）': ')',

    '加载中…': 'Loading…',
    '设置': 'Settings',
    '状态': 'Status',
    '通用': 'General',
    '键位': 'Keys',
    '方案': 'Schemes',
    '高级': 'Advanced',
    '应用规则': 'App Rules',
    '关于': 'About',
    '引擎已连接': 'Engine Connected',
    '未连接': 'Not Connected',

    '外观': 'Appearance',
    '主题': 'Theme',
    '跟随系统会随 Windows 的浅色/深色设置自动切换': 'Follows the Windows light/dark setting automatically',
    '跟随系统': 'System',
    '浅色': 'Light',
    '深色': 'Dark',
    '语言': 'Language',
    '中文': 'Chinese',
    '界面语言会同步到所有窗口': 'The interface language is synced to all windows',
    '启动': 'Startup',
    '开机自动启动': 'Start at Login',
    '写入 HKCU\\...\\Run，随 Windows 启动': 'Writes HKCU\\...\\Run to start with Windows',
    '窗口关闭时直接重开程序': 'Reopen App When Window Closes',
    '开启后直接重开；关闭时需要连按两次': 'When enabled, reopen directly; when disabled, press twice to close',
    '快捷键行为': 'Shortcut Behavior',
    '速查表随 CapsLock 收起': 'Hide Cheat Sheet with CapsLock',
    '松开别名修饰键时隐藏速查表': 'Hide the cheat sheet when the alias modifier key is released',
    '速查表常驻': 'Keep Cheat Sheet Open',
    '开启后不会自动收起': 'When enabled, it will not auto-hide',
    '剪贴板': 'Clipboard',
    '历史条数上限': 'History Limit',
    '超出后自动丢弃最旧的记录': 'Oldest entries are discarded automatically when the limit is reached',
    '缩略图尺寸': 'Thumbnail Size',
    '图片历史的缩略图最大宽高': 'Maximum thumbnail width and height for image history',
    '保存': 'Save',
    '运行状态': 'Runtime Status',
    '引擎端口 ': 'Engine Port ',
    '数据目录': 'Data Directory',
    '配置文件': 'Config File',
    '已运行 ': 'Uptime ',
    ' 秒 · 键位 ': 's · Keymap ',
    ' 条 / ': ' bindings / ',
    ' 条绑定': ' bindings',
    ' 层 / ': ' layers / ',
    ' 层': ' layers',
    ' 条': ' entries',
    ' 个问题': ' issues',
    ' 次请求': ' requests',
    '配置有效': 'Config Valid',
    '保存并生效': 'Save & Apply',
    '重新读取': 'Reload',
    '恢复默认方案': 'Restore Default Scheme',
    '用系统编辑器打开': 'Open in System Editor',
    '配置文件夹': 'Config Folder',
    '当前生效的键位': 'Current Effective Keymap',
    '配置已写盘但热重载失败，仍在使用上一份可用配置：\n': 'Config saved to disk but hot reload failed; still using the last valid config:\n',
    '未知错误': 'Unknown Error',
    '键位已保存并热重载': 'Keymap saved and hot-reloaded',
    '恢复内置默认方案？当前配置会备份为 keymap.jsonc.bak': 'Restore the built-in default scheme? Current config will be backed up as keymap.jsonc.bak',
    '已暂停': 'Paused',
    '已启用': 'Enabled',
    '暂停切换失败: ': 'Toggle pause failed: ',
    '剪贴板设置已保存': 'Clipboard settings saved',
    '保存失败: ': 'Save failed: ',
    '剪贴板历史已清空': 'Clipboard history cleared',
    '语言切换失败: ': 'Language switch failed: ',

    '序列与时间参数': 'Sequence & Timing',
    '键序列超时 (ms)': 'Key Sequence Timeout (ms)',
    'which-key 等待下一段按键的上限': 'Upper limit for which-key waiting for the next key',
    '别名轻按阈值 (ms)': 'Alias Tap Threshold (ms)',
    '小于该时长算“轻按 caps”': 'Durations below this are treated as a "caps tap"',
    '启用实验性动作': 'Enable Experimental Actions',
    '对应设置项 experimental_actions': 'Corresponds to the experimental_actions setting',
    '保存到配置文件': 'Save to Config File',
    '调试': 'Debug',
    '打开 IPC 调试': 'Open IPC Debug',
    '查看引擎日志': 'View Engine Log',
    '清空剪贴板历史': 'Clear Clipboard History',
    'IPC：': 'IPC: ',
    ' · 路由 ': ' · Routes ',
    ' 命令、': ' commands, ',
    ' 窗口、': ' windows, ',
    ' 事件。托盘右键菜单里也有「IPC 调试」。': ' events. The tray right-click menu also has "IPC Debug".',
    '高级参数已保存': 'Advanced settings saved',
    '（空）': '(Empty)',

    'IPC 调试': 'IPC Debug',
    '全部流水': 'All Traffic',
    '只看界面进程': 'UI Process Only',
    '只看引擎': 'Engine Only',
    '刷新': 'Refresh',
    '跟随': 'Follow',
    '跟随：开': 'Follow: On',
    '跟随：关': 'Follow: Off',
    '清空': 'Clear',
    '复制 JSON': 'Copy JSON',
    '请求流水': 'Request Log',
    '事件推送': 'Event Push',
    '手动发送': 'Send Manually',
    '直接调引擎 /qxe 路由': 'Call engine /qxe routes directly',
    'JSON 请求体，可留空': 'JSON request body, may be empty',
    '发送': 'Send',
    '格式化': 'Format',
    '回显最后一条': 'Load Last Request',
    '详情': 'Details',
    '点上面任意一行也可以看': 'Click any row above to inspect it',
    '发送结果': 'Send Result',
    '（还没发过请求）': '(No request sent yet)',
    '还没有请求。左侧窗口发出任意操作就会出现在这里。': 'No requests yet. Any action from another window will appear here.',
    '界面 ': 'UI ',
    ' 条 · 引擎 ': ' entries · Engine ',
    '存活 ': 'Alive ',
    '没有活动会话（引擎没连上？）': 'No active sessions (engine not connected?)',
    '还没有事件推送。改配置、按键、切层都会触发 /qxf/*。': 'No event pushes yet. Config changes, key presses, and layer switches trigger /qxf/*.',
    '路径: ': 'Path: ',
    '耗时: ': 'Duration: ',
    '请求:\n': 'Request:\n',
    '响应': 'Response',
    '错误': 'Error',
    '来源: ': 'Source: ',
    '状态: ': 'Status: ',
    '流水已复制': 'Log copied',
    '复制失败: ': 'Copy failed: ',
    'JSON 不合法: ': 'Invalid JSON: ',
    '还没有请求': 'No requests yet',
    '先填一个路由': 'Enter a route first',
    '请求体不是合法 JSON:\n': 'Invalid JSON request body:\n',

    '还没有应用规则': 'No app rules yet',
    '在 keymap.jsonc 里给层加 ': 'Add ',
    '或给条目加 ': ' or add ',
    '，或给条目加 ': ', or add ',
    '层自动激活：': 'Layer auto-activates: ',

    'CapsLock 增强工具：别名修饰键、层、窗口槽位、剪贴板槽位、which-key 键序列、速查表、命令面板、多方案切换。': 'CapsLock enhancement tool: alias modifier keys, layers, window slots, clipboard slots, which-key sequences, cheat sheet, command pad, and multi-scheme switching.',
    '引擎': 'Engine',
    '界面': 'UI',
    '设计系统': 'design system',
    '打开速查表': 'Open Cheat Sheet',
    '切换明/暗主题': 'Toggle Light/Dark Theme',
    '主题：': 'Theme: ',

    '读取方案列表失败': 'Failed to read scheme list',
    '键位方案': 'Keymap Schemes',
    '当前生效': 'Currently Active',
    '勾选即切换，多个方案会合并': 'Check to switch; multiple schemes are merged',
    '内置': 'Built-in',
    '层级': 'Layer',
    '某个层': 'a layer',
    '有效': 'Valid',
    '合并规则：层按 ': 'Merge rules: layers are ',
    ' 覆盖或追加；': ' overridden or appended; ',
    ' 与': ' and ',
    ' 逐键覆盖（后面的方案优先）。': ' overridden key by key (later schemes take precedence).',
    '新建方案': 'New Scheme',
    '名称': 'Name',
    '例如 vim、idea、游戏宏': 'e.g. vim, idea, game macro',
    '只能是字母/数字/-/_，会生成 ': 'Only letters, digits, - and _ are allowed; generates ',
    'schemes/<名称>.jsonc': 'schemes/<name>.jsonc',
    '模板': 'Template',
    '复制当前默认方案': 'Copy Current Default Scheme',
    '空白方案（一个示例层）': 'Blank Scheme (One Example Layer)',
    '创建': 'Create',
    '打开方案目录': 'Open Scheme Directory',
    '生效方案：': 'Active Schemes: ',
    '切换失败: ': 'Switch failed: ',
    '至少要有一个生效方案': 'At least one scheme must be active',
    '删除方案 ': 'Delete scheme ',
    '？（文件会一起删掉）': '? (The file will be deleted too)',
    '删除失败: ': 'Delete failed: ',
    '请填名称': 'Enter a name',
    '方案已创建，勾选即可生效': 'Scheme created; check it to activate',
    '创建失败: ': 'Create failed: ',

    '搜索键位 / 动作 / 层…': 'Search keys / actions / layers…',
    '0 条': '0 entries',
    '当前版本未提供速查表。请通过 keymap 编辑器查看你当前的快捷键配置。': 'The cheat sheet is unavailable in this version. Check your current shortcut configuration in the keymap editor.',
    '默认层': 'Default Layer',
    '没有匹配的快捷键': 'No matching shortcuts',

    '剪贴板历史': 'Clipboard History',
    '还没有历史记录': 'No history yet',
    '复制一段文字或一张图片试试': 'Copy some text or an image to try it',
    '最近': 'Newest',
    '（图片）': '(Image)',

    '命令面板': 'Command Pad',
    '搜索键位 / 动作…': 'Search keys / actions…',
    '没有匹配的命令': 'No matching commands',

    '等待按键…': 'Waiting for keys…',
    '没有后续按键': 'No further keys',

    '1. 录制按键': '1. Record Keys',
    '点开始后按下组合键，下面会显示可以写进 keymap.jsonc 的键名。': 'After you start recording, press a chord; key names you can write into keymap.jsonc appear below.',
    '点击开始录制': 'Click Start Recording',
    '开始录制': 'Start Recording',
    '停止': 'Stop',
    '2. 写入层': '2. Write to Layer',
    '目标层': 'Target Layer',
    '动作': 'Action',
    '或键序列': 'Or Key Sequence',
    '例如 ctrl-a / down*5': 'e.g. ctrl-a / down*5',
    '写入 keymap.jsonc': 'Write to keymap.jsonc',
    '请先录制按键': 'Record keys first',
    '已写入 ': 'Wrote to ',
    '写入失败: ': 'Write failed: ',

    '键盘图（基础层）': 'Keyboard Map (Base Layer)',
    '高亮 = 基础层已绑定（悬停看动作）': 'Highlighted = bound on the base layer (hover to see the action)',
    '基础层': 'Base Layer',

    '返回偏好设置': 'Back to Preferences',
    '写进 keymap.jsonc：层用 ': 'Write in keymap.jsonc: layers use ',
    '，条目用 ': '; bindings use ',
    '新增规则': 'Add Rule',
    '作用对象': 'Applies To',
    '整层：匹配应用时自动激活该层': 'Entire layer: auto-activate the layer when the app matches',
    '单个键位：只在匹配应用里换动作': 'Single binding: change the action only in matching apps',
    '应用': 'Apps',
    '可执行文件名或窗口标题片段，逗号分隔': 'Executable name or window title fragment, comma-separated',
    '例如 cx-a': 'e.g. cx-a',
    '例如 ctrl-left 或 clipboard_paste': 'e.g. ctrl-left or clipboard_paste',
    '添加规则': 'Add Rule',
    '还没有规则': 'No rules yet',
    '比如：让 ': 'For example: make ',
    ' 自动进入某个层，': ' automatically enter a layer, ',
    ' 或让 ': ' or make ',
    ' 在终端里改成 ': ' in the terminal change to ',
    '类型': 'Type',
    '整层自动激活': 'Auto-activate Entire Layer',
    '整层': 'Entire Layer',
    '匹配时自动激活该层': 'Auto-activate this layer when matched',
    '删除': 'Delete',
    '规则已删除': 'Rule deleted',
    '请填写应用': 'Enter an app',
    '键位模式下需要填键位': 'Keys are required in binding mode',
    '规则已写入 keymap.jsonc': 'Rule written to keymap.jsonc',
    '添加失败: ': 'Add failed: ',

    '，': ', ',
    '、': ', ',
    '；': '; ',
    '？': '?',
    '：': ': ',
    '“': '"',
    '”': '"',
    '「': '"',
    '」': '"'
  };

  const ENTRY_KEYS = Object.keys(DICT).sort((a, b) => b.length - a.length);
  const TOKEN_RE_SOURCE = /(https?:\/\/[^\s"'<>]+|wss?:\/\/[^\s"'<>]+|[A-Za-z]:\\[^\s"'<>]*|\\\\[^\s"'<>]+|\/q[xbf]\/[A-Za-z0-9_\-/.*]+|[A-Za-z0-9_.\/-]+\.(?:jsonc(?:\.bak)?|json|exe|png|jpe?g|gif|svg|ttf|woff2|bak)|\b(?:ctrl|alt|shift|win|cmd|cx)-[A-Za-z0-9]+(?:-[A-Za-z0-9]+)*)/gi;
  const KEY_KEYS = [];
  const PLAIN_KEYS = [];
  for (let i = 0; i < ENTRY_KEYS.length; i += 1) {
    const key = ENTRY_KEYS[i];
    const matcher = new RegExp(TOKEN_RE_SOURCE.source, 'i');
    if (matcher.test(key)) KEY_KEYS.push(key);
    else PLAIN_KEYS.push(key);
  }
  const WATCHED_ATTRS = ['title', 'placeholder', 'aria-label', 'alt', 'value'];
  const WATCHED_ATTR_SET = new Set(WATCHED_ATTRS);
  const SKIP_TAGS = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'TEXTAREA', 'TITLE']);
  const SKIP_IDS = new Set(['raw', 'logbox']);

  const sources = new WeakMap();       // Node -> { text, attrs:Object }
  const lastOutputs = new WeakMap();   // Node -> { text, attrs:Object }，识别自己的 DOM 写入
  const protectedValues = new Map();   // id -> 用户/引擎原始数据，t() 还原但不翻译
  const PROTECTED_RE = /\uE000(\d+)\uE001/g;
  let protectedSeq = 0;

  let locale = detectLocale();
  let observer = null;
  let applying = false;

  translateDocumentTitle();

  function normalizeLocale(value) {
    if (typeof value !== 'string') return null;
    const v = value.trim().toLowerCase();
    if (v === 'zh-cn' || v === 'zh' || v.indexOf('zh-') === 0) return 'zh-CN';
    if (v === 'en-us' || v === 'en' || v.indexOf('en-') === 0) return 'en-US';
    return null;
  }

  function detectLocale() {
    try {
      const engineLocale = normalizeLocale(window.__CK_LOCALE);
      if (engineLocale) return engineLocale;
    } catch (e) {}
    try {
      const saved = localStorage.getItem('cx-locale');
      const savedLocale = normalizeLocale(saved);
      if (savedLocale) return savedLocale;
    } catch (e) {}
    const lang = (navigator.language || navigator.userLanguage || '').toLowerCase();
    if (lang.indexOf('zh') === 0) return 'zh-CN';
    if (lang) return 'en-US';
    return 'zh-CN';
  }

  function replaceKeys(text, keys) {
    let out = text;
    for (let i = 0; i < keys.length; i += 1) {
      const key = keys[i];
      if (out.indexOf(key) >= 0) out = out.split(key).join(DICT[key]);
    }
    return out;
  }

  /* 含代码 token 的固定文案先整条替换；其余动态 token 占位后再翻译，最后原样还原。 */
  function renderEnglish(text) {
    let out = replaceKeys(String(text), KEY_KEYS);
    const tokens = [];
    out = out.replace(new RegExp(TOKEN_RE_SOURCE.source, 'gi'), function (match) {
      tokens.push(match);
      return '\u0000' + (tokens.length - 1) + '\u0000';
    });
    out = replaceKeys(out, PLAIN_KEYS);
    return out.replace(/\u0000(\d+)\u0000/g, function (_, i) {
      return tokens[Number(i)];
    });
  }

  function protect(value) {
    protectedSeq += 1;
    const id = String(protectedSeq);
    protectedValues.set(id, value == null ? '' : String(value));
    return '\uE000' + id + '\uE001';
  }

  function translatePlain(text) {
    if (locale === 'zh-CN' || typeof text !== 'string') return text;
    return renderEnglish(text);
  }

  function t(text) {
    if (typeof text !== 'string') return text;
    if (!PROTECTED_RE.test(text)) return translatePlain(text);
    PROTECTED_RE.lastIndex = 0;
    let out = '';
    let last = 0;
    let match;
    while ((match = PROTECTED_RE.exec(text)) !== null) {
      out += translatePlain(text.slice(last, match.index));
      out += protectedValues.has(match[1]) ? protectedValues.get(match[1]) : match[0];
      last = match.index + match[0].length;
    }
    out += translatePlain(text.slice(last));
    return out;
  }

  function translateDocumentTitle() {
    const current = document.title;
    if (typeof current !== 'string') return;
    const translated = t(current);
    if (translated !== current) document.title = translated;
  }

  function getState(node) {
    let state = sources.get(node);
    if (!state) {
      state = { text: null, attrs: Object.create(null) };
      sources.set(node, state);
    }
    return state;
  }

  function isButtonValue(el) {
    if (!el || el.nodeType !== 1) return false;
    if (el.tagName === 'BUTTON') return true;
    return el.tagName === 'INPUT' && ['button', 'submit', 'reset'].indexOf((el.getAttribute('type') || '').toLowerCase()) >= 0;
  }

  function watchedAttrs(el) {
    return isButtonValue(el) ? WATCHED_ATTRS : WATCHED_ATTRS.slice(0, 4);
  }

  function isSkippedNode(node) {
    if (!node) return false;
    let cur = node.nodeType === 1 ? node : node.parentNode;
    while (cur && cur.nodeType === 1) {
      if (SKIP_TAGS.has(cur.tagName)) return true;
      if (cur.id && SKIP_IDS.has(cur.id)) return true;
      if (cur.hasAttribute && cur.hasAttribute('data-i18n-ignore')) return true;
      cur = cur.parentNode;
    }
    return false;
  }

  function applyTextNode(node, force) {
    if (!node) return;
    if (isSkippedNode(node)) {
      sources.delete(node);
      lastOutputs.delete(node);
      return;
    }
    const state = getState(node);
    const current = node.nodeValue;
    const outputs = lastOutputs.get(node) || { attrs: Object.create(null) };
    const last = outputs.text;
    if (!force && last !== undefined && current === last) return;
    const source = (last !== undefined && current === last && state.text !== null) ? state.text : current;
    state.text = source;
    const output = t(source);
    outputs.text = output;
    lastOutputs.set(node, outputs);
    if (node.nodeValue !== output) node.nodeValue = output;
  }

  function applyElement(el, force, onlyAttrs) {
    if (!el || el.nodeType !== 1 || isSkippedNode(el)) return;
    const state = getState(el);
    const outputs = lastOutputs.get(el) || { attrs: Object.create(null) };
    const attrs = onlyAttrs || watchedAttrs(el);
    for (let i = 0; i < attrs.length; i += 1) {
      const name = attrs[i];
      if (!el.hasAttribute(name)) continue;
      const current = el.getAttribute(name);
      const last = outputs.attrs[name];
      const source = (last !== undefined && current === last && state.attrs[name] !== undefined) ? state.attrs[name] : current;
      state.attrs[name] = source;
      const output = t(source);
      outputs.attrs[name] = output;
      if (current !== output) el.setAttribute(name, output);
    }
    lastOutputs.set(el, outputs);
  }

  function applyNode(node, force) {
    if (!node) return;
    if (isSkippedNode(node)) {
      forgetSubtree(node);
      return;
    }
    if (node.nodeType === 3) {
      applyTextNode(node, force);
      return;
    }
    if (node.nodeType !== 1) return;
    applyElement(node, force);
    const children = node.childNodes;
    for (let i = 0; i < children.length; i += 1) applyNode(children[i], force);
  }

  function forgetSubtree(node) {
    sources.delete(node);
    lastOutputs.delete(node);
    if (!node || node.nodeType !== 1) return;
    const children = node.childNodes;
    for (let i = 0; i < children.length; i += 1) forgetSubtree(children[i]);
  }

  function translateRoot(root) {
    applyNode(root || document.documentElement, false);
  }

  function applyAll(force) {
    if (!document.documentElement) return;
    applyNode(document.documentElement, force === true);
  }

  function handleMutations(records) {
    if (applying) return;
    applying = true;
    try {
      for (let i = 0; i < records.length; i += 1) {
        const rec = records[i];
        if (rec.type === 'childList') {
          for (let j = 0; j < rec.addedNodes.length; j += 1) applyNode(rec.addedNodes[j], false);
        } else if (rec.type === 'characterData') {
          applyNode(rec.target, false);
        } else if (rec.type === 'attributes') {
          const name = rec.attributeName;
          if (!WATCHED_ATTR_SET.has(name)) continue;
          if (name === 'value' && !isButtonValue(rec.target)) continue;
          if (isSkippedNode(rec.target)) continue;
          applyElement(rec.target, false, [name]);
        }
      }
    } finally {
      applying = false;
    }
  }

  function ensureObserver() {
    if (observer || !window.MutationObserver || !document.documentElement) return;
    observer = new MutationObserver(handleMutations);
    observer.observe(document.documentElement, {
      childList: true,
      subtree: true,
      characterData: true,
      characterDataOldValue: true,
      attributes: true,
      attributeFilter: WATCHED_ATTRS
    });
  }

  function setLocale(next, persist) {
    const normalized = normalizeLocale(next);
    if (!normalized) return locale;
    const changed = normalized !== locale;
    locale = normalized;
    try { document.documentElement.lang = locale; } catch (e) {}
    translateDocumentTitle();
    if (persist) {
      try { localStorage.setItem('cx-locale', locale); } catch (e) {}
    }
    applyAll(true);
    try {
      window.dispatchEvent(new CustomEvent('ck-i18n:localechange', { detail: { locale: locale, changed: changed } }));
    } catch (e) {}
    return locale;
  }

  function getLocale() {
    return locale;
  }

  window.addEventListener('storage', function (e) {
    if (e.key !== 'cx-locale' || !e.newValue) return;
    if (normalizeLocale(window.__CK_LOCALE)) return;
    const next = normalizeLocale(e.newValue);
    if (next && next !== locale) setLocale(next, false);
  });

  try { document.documentElement.lang = locale; } catch (e) {}
  ensureObserver();
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', function () {
      ensureObserver();
      applyAll(true);
    }, { once: true });
  } else {
    applyAll(true);
  }

  window.CKI18n = {
    getLocale: getLocale,
    setLocale: setLocale,
    protect: protect,
    t: t,
    translateRoot: translateRoot
  };
})();
