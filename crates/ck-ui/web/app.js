/* QuickCaps · 前端
 * 布局/配色/字体用 Bulma + Buefy 与主题 CSS token，逻辑接自己的引擎 IPC。 */
const T = window.__TAURI__;
const winAction = (window, action) => T.core.invoke('window_action', { window, action });

/* ────────────── IPC 调试：界面进程侧的请求流水 ──────────────
 * 调试能力分为三个页面：请求流水 / socket 请求 / 事件流，
 * 这里把它们合到一个「IPC 调试」窗口里：每次 invoke 都进环形缓冲，
 * 再和引擎侧 /qxe/debug/ipc-log 的流水合并显示。
 */
const IPC_LOG_MAX = 400;
const IPC_LOG = [];
const IPC_SUBS = new Set();
let IPC_SEQ = 0;

function ipcLogPush(entry) {
  IPC_LOG.push(entry);
  if (IPC_LOG.length > IPC_LOG_MAX) IPC_LOG.splice(0, IPC_LOG.length - IPC_LOG_MAX);
  IPC_SUBS.forEach((fn) => {
    try {
      fn(entry);
    } catch (e) {
      /* 监听方自己炸了不能影响主流程 */
    }
  });
}

/** 调试页自己的轮询不进流水，否则两秒一条会把日志刷满 */
const IPC_QUIET = new Set(['/qxe/debug/ipc-log', '/qxe/debug/socket-sessions']);

async function invoke(path, data) {
  const quiet = IPC_QUIET.has(path);
  const started = Date.now();
  const t0 = performance.now();
  const id = ++IPC_SEQ;
  try {
    const res = await T.core.invoke('socket_request', { path, data: data ?? null });
    if (!quiet) {
      ipcLogPush({ id, at: started, path, ok: true, ms: Math.round(performance.now() - t0), req: data ?? null, res });
    }
    return res;
  } catch (e) {
    const msg = String((e && e.message) || e);
    if (!quiet) {
      ipcLogPush({ id, at: started, path, ok: false, ms: Math.round(performance.now() - t0), req: data ?? null, err: msg });
    }
    throw e;
  }
}

/** 供外部脚本 / 自动化测试检查（CDP 里直接读 window.__CK_IPC_LOG__） */
window.__CK_IPC_LOG__ = IPC_LOG;

/* 引擎 → 界面的事件推送（/qxf/*） */
const IPC_EVENT_MAX = 200;
const IPC_EVENTS = [];
window.__CK_IPC_EVENTS__ = IPC_EVENTS;

function ipcEventPush(evt) {
  IPC_EVENTS.push({ at: Date.now(), path: evt.path, data: evt.data });
  if (IPC_EVENTS.length > IPC_EVENT_MAX) IPC_EVENTS.splice(0, IPC_EVENTS.length - IPC_EVENT_MAX);
}

const VIEW =
  window.__CK_VIEW ||
  (location.hash || '').slice(1) ||
  (window.__TAURI__ && window.__TAURI__.window && window.__TAURI__.window.getCurrentWindow
    ? window.__TAURI__.window.getCurrentWindow().label
    : '') ||
  'preferences';
function syncDocumentTitle() {
  const source = '快键 QuickCaps · ' + VIEW;
  document.title = window.CKI18n ? window.CKI18n.t(source) : source;
}
syncDocumentTitle();
window.addEventListener('ck-i18n:localechange', syncDocumentTitle);
function syncLocalePickers() {
  const curLocale = window.CKI18n ? window.CKI18n.getLocale() : 'zh-CN';
  document.querySelectorAll('[data-locale-pick]').forEach((b) => {
    b.classList.toggle('is-primary', b.dataset.localePick === curLocale);
  });
}
window.addEventListener('ck-i18n:localechange', syncLocalePickers);
// 透明浮层（HUD / Toast / which-key）靠这个属性把 html/body/#app 的背景清掉，
// 以前只写了 CSS 规则却没人设置 data-view，浮层一直是实心方块。
document.documentElement.dataset.view = VIEW;

const app = document.getElementById('app');
const store = {
  env: {},
  config: null,
  raw: '',
  status: null,
  settings: null,
  clip: [],
  layer: 'base',
  tab: 'general',
  activeLayer: 0,
  connected: false,
  ipc: { engine: [], sessions: [], uptime: 0, filter: 'all', follow: true, selected: null },
};

const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const userText = (value) => `<span data-i18n-ignore>${esc(value)}</span>`;
const tr = (value) => (window.CKI18n ? window.CKI18n.t(value) : String(value ?? ''));
const protect = (value) => (window.CKI18n && typeof window.CKI18n.protect === 'function'
  ? window.CKI18n.protect(value)
  : String(value ?? ''));

function alertI18n(message) {
  window.alert(tr(message));
}

function confirmI18n(message) {
  return window.confirm(tr(message));
}

function sendToast(message, duration, translate) {
  const data = { message: translate ? tr(message) : String(message ?? '') };
  if (duration) data.duration = duration;
  T.core.invoke('custom_show_toast', data).catch(() => {
    invoke('/qxe/utils/show-toast', data).catch(() => {});
  });
}

function toast(msg, duration) {
  // UI 文案唯一翻译入口；动态内容用 protect() 包住后再拼接。
  sendToast(msg, duration, true);
}

function toastRaw(msg, duration) {
  // 引擎已本地化的消息、用户原文：不再当源文案二次翻译。
  sendToast(msg, duration, false);
}

const ACTION_LABELS = {
  show_preferences: '打开偏好设置',
  show_cheat_sheet: '快捷键速查表',
  edit_keymap: '编辑键位',
  show_app_info: '关于 快键 QuickCaps',
  show_keyboard_map: '键盘图',
  show_command_pad: '命令面板',
  hidden: '无动作（吞键）',
  toggle_caps_lock: '切换 CapsLock',
  send_keys: '发送按键',
  hotstring: '输入文本',
  clipboard_copy: '复制到槽位',
  clipboard_cut: '剪切到槽位',
  clipboard_paste: '粘贴槽位',
  clipboard_paste_plain: '无格式粘贴槽位',
  bind_window: '绑定当前窗口',
  activate_window: '激活窗口',
  layer_push: '进入层',
  layer_toggle: '切换层',
  layer_swap: '替换层',
  layer_pop: '退出当前层',
  shell_action: '运行命令',
  wrap_selected_text_with_chars: '包裹选区',
  action_sequence: '动作序列',
  noop: '无动作',
  continue: '继续',
  block: '吞掉按键',
  pass_to_os: '透传给系统',
};

function describeAction(a) {
  if (a == null) return '（无）';
  if (typeof a === 'string') {
    if (ACTION_LABELS[a]) return ACTION_LABELS[a];
    if (/^(ctrl|alt|shift|win|cmd)-/i.test(a) || a.includes(' ')) return '发送按键 ' + protect(a);
    return protect(a);
  }
  if (a.type && (a.type === 'tap_hold' || a.type === 'long_press' || a.type === 'mod_tap' || a.type === 'complex')) {
    const parts = [];
    if (a.tap) parts.push('轻按 ' + describeAction(a.tap));
    if (a.short) parts.push('短按 ' + describeAction(a.short));
    if (a.hold) parts.push('按住 ' + describeAction(a.hold));
    if (a.long) parts.push('长按 ' + describeAction(a.long));
    if (a.double_tap) parts.push('双击 ' + describeAction(a.double_tap));
    return parts.join(' / ');
  }
  const kind = a.action || a.type;
  let label = ACTION_LABELS[kind] || protect(kind || '');
  if (a.slot) label += ' ' + protect(a.slot);
  if (a.target) label += ' ' + protect(a.target);
  if (a.keys) label += ' ' + protect(a.keys);
  if (a.command) label += ': ' + protect(a.command);
  if (a.text) label += ': ' + protect(a.text);
  if (a.chars) label += ' ' + protect(a.chars);
  if (kind === 'action_sequence' && Array.isArray(a.actions)) label += '（' + a.actions.length + ' 步）';
  return label;
}


/* ────────────── 主题（跟随系统 / 浅色 / 深色） ────────────── */

function resolveTheme(pref) {
  if (pref === 'light' || pref === 'dark') return pref;
  return window.matchMedia && window.matchMedia('(prefers-color-scheme: light)').matches
    ? 'light'
    : 'dark';
}

function applyTheme(pref) {
  const actual = resolveTheme(pref);
  document.documentElement.dataset.theme = actual;
  document.documentElement.dataset.themePref = pref || 'system';
  return actual;
}

function watchSystemTheme(getPref) {
  if (!window.matchMedia) return;
  const mq = window.matchMedia('(prefers-color-scheme: light)');
  const onChange = () => {
    if ((getPref() || 'system') === 'system') applyTheme('system');
  };
  if (mq.addEventListener) mq.addEventListener('change', onChange);
  else if (mq.addListener) mq.addListener(onChange);
}

/* ────────────── 偏好设置 ────────────── */

function sidebar(active) {
  const item = (id, icon, label) =>
    `<li><a class="${active === id ? 'is-active' : ''}" data-tab="${id}">
       <span class="icon"><i class="mdi ${icon}"></i></span><span>${label}</span></a></li>`;
  return `<aside class="layout__side">
    <div class="cx-brand">
      <div class="cx-brand__logo" aria-label="快键 QuickCaps"></div>
      <div>
        <div class="cx-brand__name">快键 QuickCaps</div>
        <div class="cx-brand__ver">${userText('v' + (store.env.app_version || '1.0.0'))}</div>
      </div>
    </div>
    <aside class="menu">
      <p class="menu-label">设置</p>
      <ul class="menu-list">
        ${item('general', 'mdi-tune', '通用')}
        ${item('keymap', 'mdi-keyboard-outline', '键位')}
        ${item('schemes', 'mdi-layers-triple-outline', '方案')}
        ${item('advanced', 'mdi-cog-outline', '高级')}
        ${item('apps', 'mdi-application-outline', '应用规则')}
        ${item('about', 'mdi-information-outline', '关于')}
      </ul>
      <p class="menu-label">状态</p>
      <ul class="menu-list">
        <li><a class="is-disabled" style="cursor:default">
          <span class="icon"><i class="mdi mdi-lan-connect"></i></span>
          <span class="tag ${store.connected ? 'is-success' : 'is-danger'} is-light">
            ${store.connected ? '引擎已连接' : '未连接'}</span></a></li>
        <li><a style="cursor:default">
          <span class="icon"><i class="mdi mdi-layers-outline"></i></span>
          <span class="tag is-light">${userText(store.layer)}</span></a></li>
      </ul>
    </aside>
  </aside>`;
}

async function renderPreferences() {
  app.innerHTML = `<div class="layout">${sidebar(store.tab)}
    <main class="layout__main"><div id="main"><div class="cx-empty">加载中…</div></div></main></div>`;
  document.querySelectorAll('.menu-list a[data-win]').forEach((el) =>
    el.addEventListener('click', () => winAction(el.dataset.win, 'show').catch(() => {}))
  );
  document.querySelectorAll('.menu-list a[data-tab]').forEach((el) =>
    el.addEventListener('click', () => {
      store.tab = el.dataset.tab;
      document.querySelectorAll('.menu-list a[data-tab]').forEach((n) => n.classList.toggle('is-active', n === el));
      renderTab();
    })
  );
  await loadAll();
  renderTab();
}

async function loadAll() {
  try {
    const [env, cfg, st, settings] = await Promise.all([
      invoke('/qxe/environment'),
      invoke('/qxe/config'),
      invoke('/qxe/config/status'),
      invoke('/qxe/user-settings'),
    ]);
    store.env = env || {};
    store.config = cfg?.config || null;
    store.raw = cfg?.raw || '';
    store.status = st || {};
    store.settings = settings || null;
    store.connected = true;
    const conn = document.querySelector('.menu-list .tag');
    if (conn) {
      conn.className = 'tag is-success is-light';
      conn.textContent = '引擎已连接';
    }
  } catch (e) {
    store.connected = false;
    console.error(e);
  }
}

function renderTab() {
  const main = document.getElementById('main');
  if (!main) return;
  if (store.tab === 'general') return renderGeneral(main);
  if (store.tab === 'keymap') return renderKeymap(main);
  if (store.tab === 'schemes') return renderSchemes(main);
  if (store.tab === 'advanced') return renderAdvanced(main);
  if (store.tab === 'apps') return renderAppsTab(main);
  return renderAbout(main);
}

function switchHtml(id, on, ns = 'general') {
  return `<label class="switch is-small">
    <input type="checkbox" data-toggle="${id}" data-ns="${ns}" ${on ? 'checked' : ''}>
    <span class="check"></span>
  </label>`;
}

function renderGeneral(main) {
  const s = store.settings || {};
  const g = s.general || {};
  const cb = s.clipboard || {};
  const cs = s.cheat_sheet || {};
  const wb = s.window_binding || {};
  main.innerHTML = `
    <h1 class="title is-5">通用</h1>
<div class="box">
      <h2 class="title is-6">外观</h2>
      <div class="cx-row">
        <div class="cx-row__label"><b>主题</b><span>跟随系统会随 Windows 的浅色/深色设置自动切换</span></div>
        <div class="buttons has-addons" style="margin:0"><button class="button is-small" data-theme-pick="system">跟随系统</button><button class="button is-small" data-theme-pick="light">浅色</button><button class="button is-small" data-theme-pick="dark">深色</button></div>
      </div>
      <div class="cx-row">
        <div class="cx-row__label"><b>语言</b><span>界面语言会同步到所有窗口</span></div>
        <div class="buttons has-addons" style="margin:0"><button class="button is-small" data-locale-pick="zh-CN">中文</button><button class="button is-small" data-locale-pick="en-US">English</button></div>
      </div>
    </div>

    <div class="box">
      <h2 class="title is-6">启动</h2>
      <div class="cx-row">
        <div class="cx-row__label"><b>开机自动启动</b><span>写入 HKCU\\...\\Run，随 Windows 启动</span></div>
        ${switchHtml('is_start_at_login', g.is_start_at_login)}
      </div>
      <div class="cx-row">
        <div class="cx-row__label"><b>窗口关闭时直接重开程序</b><span>开启后直接重开；关闭时需要连按两次</span></div>
        ${switchHtml('is_launch_app_without_confirmation', wb.is_launch_app_without_confirmation, 'window_binding')}
      </div>
    </div>

    <div class="box">
      <h2 class="title is-6">快捷键行为</h2>
      <div class="cx-row">
        <div class="cx-row__label"><b>速查表随 CapsLock 收起</b><span>松开别名修饰键时隐藏速查表</span></div>
        ${switchHtml('is_close_on_caps_up', cs.is_close_on_caps_up, 'cheat_sheet')}
      </div>
      <div class="cx-row">
        <div class="cx-row__label"><b>速查表常驻</b><span>开启后不会自动收起</span></div>
        ${switchHtml('is_window_pined', cs.is_window_pined, 'cheat_sheet')}
      </div>
    </div>

    <div class="box">
      <h2 class="title is-6">剪贴板</h2>
      <div class="cx-row">
        <div class="cx-row__label"><b>历史条数上限</b><span>超出后自动丢弃最旧的记录</span></div>
        <input class="input is-small" style="width:110px" type="number" id="max_history" value="${esc(cb.max_history_size ?? 200)}">
      </div>
      <div class="cx-row">
        <div class="cx-row__label"><b>缩略图尺寸</b><span>图片历史的缩略图最大宽高</span></div>
        <input class="input is-small" style="width:80px" type="number" id="thumb_w" value="${esc(cb.thumbnail_width ?? 160)}">
        <input class="input is-small" style="width:80px" type="number" id="thumb_h" value="${esc(cb.thumbnail_height ?? 120)}">
      </div>
      <div class="field" style="margin-top:.8rem">
        <button class="button is-primary is-small" id="save_clip">保存</button>
      </div>
    </div>

    <div class="box">
      <h2 class="title is-6">运行状态</h2>
      <div class="content is-small mono">
        <div>引擎端口 <span class="tag is-light">${userText(store.env.socket_port || '-')}</span></div>
        <div>数据目录 ${userText(store.env.data_dir || '-')}</div>
        <div>配置文件 ${userText(store.env.config_path || '-')}</div>
        <div>已运行 ${userText(store.env.uptime_secs || 0)} 秒 · 键位 ${userText(store.status?.item_count ?? '-')} 条 / ${userText(store.status?.layer_count ?? '-')} 层</div>
      </div>
      <div class="field is-grouped" style="margin-top:.8rem">
        <p class="control"><button class="button is-small" id="toggle_pause">${store.env.paused ? '恢复 快键 QuickCaps' : '暂停 快键 QuickCaps'}</button></p>
        <p class="control"><button class="button is-small is-danger is-light" id="quit_engine">退出 快键 QuickCaps</button></p>
      </div>
    </div>`;
  bindToggles(main);
  const curTheme = localStorage.getItem('cx-theme') || 'system';
  main.querySelectorAll('[data-theme-pick]').forEach((b) => {
    if (b.dataset.themePick === curTheme) {
      b.classList.add('is-primary');
    }
    b.addEventListener('click', () => {
      const v = b.dataset.themePick;
      localStorage.setItem('cx-theme', v);
      applyTheme(v);
      invoke('/qxe/user-settings/set', { general: { theme: v } }).catch(() => {});
      renderGeneral(main);
    });
  });
  const curLocale = window.CKI18n ? window.CKI18n.getLocale() : 'zh-CN';
  let localeClickSeq = 0;
  main.querySelectorAll('[data-locale-pick]').forEach((b) => {
    if (b.dataset.localePick === curLocale) b.classList.add('is-primary');
    b.addEventListener('click', async () => {
      const locale = b.dataset.localePick;
      const seq = ++localeClickSeq;
      const prevLocale = window.CKI18n.getLocale();
      let prevSaved = null;
      try { prevSaved = localStorage.getItem('cx-locale'); } catch (e) {}
      // 乐观切换只改界面；cx-locale 等引擎确认后再落盘。
      window.CKI18n.setLocale(locale, false);
      try {
        await invoke('/qxe/user-settings/set', { general: { locale } });
        if (seq !== localeClickSeq) return;
        window.CKI18n.setLocale(locale, true);
      } catch (e) {
        if (seq !== localeClickSeq) return;
        window.CKI18n.setLocale(prevLocale, false);
        try {
          if (prevSaved === null) localStorage.removeItem('cx-locale');
          else localStorage.setItem('cx-locale', prevSaved);
        } catch (ignored) {}
        toast('语言切换失败: ' + protect(e));
      }
    });
  });
  main.querySelector('#toggle_pause').onclick = async () => {
    try {
      const r = await invoke('/qxe/utils/toggle-pause');
      store.env.paused = !!r?.paused;
      renderGeneral(main);
      toast(store.env.paused ? '已暂停' : '已启用');
    } catch (e) {
      toast('暂停切换失败: ' + protect(e));
    }
  };
  main.querySelector('#quit_engine').onclick = () => {
    invoke('/qxe/app/quit').catch(() => {});
  };
  main.querySelector('#save_clip').onclick = async () => {
    try {
      store.settings = await invoke('/qxe/user-settings/set', {
        clipboard: {
          max_history_size: Number(main.querySelector('#max_history').value) || 200,
          thumbnail_width: Number(main.querySelector('#thumb_w').value) || 160,
          thumbnail_height: Number(main.querySelector('#thumb_h').value) || 120,
        },
      });
      toast('剪贴板设置已保存');
    } catch (e) {
      alertI18n('保存失败: ' + protect(e));
    }
  };
}

function bindToggles(root) {
  root.querySelectorAll('input[data-toggle]').forEach((el) =>
    el.addEventListener('change', async () => {
      const key = el.dataset.toggle;
      const ns = el.dataset.ns || 'general';
      const on = el.checked;
      try {
        store.settings = await invoke('/qxe/user-settings/set', { [ns]: { [key]: on } });
      } catch (e) {
        el.checked = !on;
        alertI18n('保存失败: ' + protect(e));
      }
    })
  );
}

function renderKeymap(main) {
  const cfg = store.config || { layers: [] };
  const layers = cfg.layers || [];
  const idx = Math.min(store.activeLayer, Math.max(layers.length - 1, 0));
  const layer = layers[idx] || { items: [] };
  const errors = store.status?.errors || [];
  main.innerHTML = `
    <h1 class="title is-5">键位</h1>
    <div class="field is-grouped" style="margin-bottom:.8rem">
      <p class="control"><button class="button is-primary is-small" id="save">保存并生效</button></p>
      <p class="control"><button class="button is-small" id="reload">重新读取</button></p>
      <p class="control"><button class="button is-small" id="default">恢复默认方案</button></p>
      <p class="control"><button class="button is-small" id="openfile">用系统编辑器打开</button></p>
      <p class="control"><button class="button is-small is-white is-outlined" id="opendir">配置文件夹</button></p>
      <p class="control" style="margin-left:auto">
        <span class="tag ${errors.length ? 'is-danger' : 'is-success'} is-light">
          ${errors.length ? errors.length + ' 个问题' : '配置有效'}</span>
      </p>
    </div>
    <div class="box" style="padding:.75rem">
      <div class="level" style="margin-bottom:.4rem">
        <div class="level-left"><span class="tag is-dark">keymap.jsonc</span></div>
        <div class="level-right"><span class="is-size-7 has-text-grey mono">${userText(store.env.config_path || '')}</span></div>
      </div>
      <textarea class="textarea cx-editor" id="raw" spellcheck="false" style="min-height:300px">${esc(store.raw || '')}</textarea>
      <div id="errors" style="margin-top:.6rem">
        ${errors.map((e) => `<div class="notification is-danger is-light is-small" style="padding:.5rem .75rem;margin-bottom:.35rem">
          ${userText(e.location)} ${userText(e.message)}</div>`).join('')}
      </div>
    </div>
    <div class="box">
      <div class="level" style="margin-bottom:.6rem">
        <div class="level-left"><h2 class="title is-6" style="margin:0">当前生效的键位</h2></div>
        <div class="level-right">
          <div class="buttons has-addons" style="margin:0">
            ${layers.map((l, i) => `<button class="button is-small ${i === idx ? 'is-primary' : ''}" data-layer="${i}">${userText(l.name)}</button>`).join('')}
          </div>
        </div>
      </div>
      <div class="columns is-multiline is-mobile is-variable is-1">
        ${(layer.items || [])
          .map(
            (it) => `<div class="column is-4-desktop is-6-tablet is-12-mobile" style="padding:.15rem">
              <div class="bind-card">
                <div class="bind-card__keys">${String(it.keys)
                  .split(' ')
                  .map((k) => `<kbd>${userText(k)}</kbd>`)
                  .join('')}</div>
                <div class="bind-card__act">${esc(describeAction(it.action))}</div>
              </div>
            </div>`
          )
          .join('')}
      </div>
    </div>`;

  main.querySelectorAll('[data-layer]').forEach((el) =>
    el.addEventListener('click', () => {
      store.activeLayer = Number(el.dataset.layer);
      renderKeymap(main);
    })
  );
  main.querySelector('#save').onclick = async () => {
    try {
      const r = await invoke('/qxe/config/save', { raw: main.querySelector('#raw').value });
      await loadAll();
      renderKeymap(main);
      if (r?.ok === false || (r?.errors || []).length) {
        const first = (r?.errors || [])[0];
        const detail = first?.message || first;
        alertI18n('配置已写盘但热重载失败，仍在使用上一份可用配置：\n' + (detail ? protect(detail) : tr('未知错误')));
      } else {
        toast('键位已保存并热重载');
      }
    } catch (e) {
      alertI18n('保存失败: ' + protect(e));
    }
  };
  main.querySelector('#reload').onclick = async () => {
    await invoke('/qxe/config/reload');
    await loadAll();
    renderKeymap(main);
  };
  main.querySelector('#default').onclick = async () => {
    if (!confirmI18n('恢复内置默认方案？当前配置会备份为 keymap.jsonc.bak')) return;
    await invoke('/qxe/config/reset');
    await loadAll();
    renderKeymap(main);
  };
  main.querySelector('#openfile').onclick = () => invoke('/qxe/config/open-in-editor');
  // 走 UI 侧 reveal_path_in_file_manager，先取配置路径再定位
  main.querySelector('#opendir').onclick = async () => {
    const r = await invoke('/qxe/config/path').catch(() => ({ path: '' }));
    if (r?.path) T.core.invoke('reveal_path_in_file_manager', { path: r.path }).catch(() => {});
    else invoke('/qxe/config/reveal').catch(() => {});
  };
}

function renderAdvanced(main) {
  const g = store.config?.general || {};
  main.innerHTML = `
    <h1 class="title is-5">高级</h1>
    <div class="box">
      <h2 class="title is-6">序列与时间参数</h2>
      <div class="cx-row">
        <div class="cx-row__label"><b>键序列超时 (ms)</b><span>which-key 等待下一段按键的上限</span></div>
        <input class="input is-small" style="width:120px" type="number" id="seq_ms" value="${esc(g.key_sequence_timeout_ms ?? 1200)}">
      </div>
      <div class="cx-row">
        <div class="cx-row__label"><b>别名轻按阈值 (ms)</b><span>小于该时长算“轻按 caps”</span></div>
        <input class="input is-small" style="width:120px" type="number" id="tap_ms" value="${esc(g.tap_timeout_ms ?? 250)}">
      </div>
      <div class="cx-row">
        <div class="cx-row__label"><b>启用实验性动作</b><span>对应设置项 experimental_actions</span></div>
        ${switchHtml('experimental_actions', g.experimental_actions)}
      </div>
      <div class="field" style="margin-top:.8rem">
        <button class="button is-primary is-small" id="saveadv">保存到配置文件</button>
      </div>
    </div>
    <div class="box">
      <h2 class="title is-6">调试</h2>
      <div class="field is-grouped">
        <p class="control"><button class="button is-small is-primary is-light" id="ipc-open">打开 IPC 调试</button></p>
        <p class="control"><button class="button is-small" id="log">查看引擎日志</button></p>
        <p class="control"><button class="button is-small" id="clipclear">清空剪贴板历史</button></p>
        <p class="control"><button class="button is-small is-danger is-light" id="quit">退出 快键 QuickCaps</button></p>
      </div>
      <pre id="logbox" class="mono" style="display:none;max-height:240px;overflow:auto;font-size:.72rem;background:var(--code-background);color:var(--code);padding:.7rem;border-radius:8px;user-select:text"></pre>
      <p class="is-size-7 has-text-grey" style="margin-top:.6rem">
        IPC：<span class="mono">ws://127.0.0.1:PORT/ws?token=***</span> · 路由 <span class="mono">/qxe</span> 命令、
        <span class="mono">/qxb</span> 窗口、<span class="mono">/qxf</span> 事件。托盘右键菜单里也有「IPC 调试」。</p>
    </div>`;
  bindToggles(main);
  main.querySelector('#saveadv').onclick = async () => {
    const patch = {
      general: {
        key_sequence_timeout_ms: Number(main.querySelector('#seq_ms').value) || 1200,
        tap_timeout_ms: Number(main.querySelector('#tap_ms').value) || 250,
        experimental_actions: main.querySelector('input[data-toggle="experimental_actions"]').checked,
      },
    };
    try {
      const cfg = JSON.parse(stripJsonc(store.raw || '{}'));
      cfg.general = { ...(cfg.general || {}), ...patch.general };
      await invoke('/qxe/config/save', { raw: JSON.stringify(cfg, null, 2) });
      await loadAll();
      toast('高级参数已保存');
    } catch (e) {
      alertI18n('保存失败: ' + protect(e));
    }
  };
  main.querySelector('#ipc-open').onclick = () => winAction('ipc-debug', 'show').catch(() => {});
  main.querySelector('#log').onclick = async () => {
    const box = main.querySelector('#logbox');
    box.style.display = 'block';
    const r = await invoke('/qxe/debug/log');
    box.textContent = r?.log || (window.CKI18n ? window.CKI18n.t('（空）') : '（空）');
    box.scrollTop = box.scrollHeight;
  };
  main.querySelector('#clipclear').onclick = async () => {
    await invoke('/qxe/clipboard/clear');
    toast('剪贴板历史已清空');
  };
  main.querySelector('#quit').onclick = async () => {
    if (confirmI18n('退出 快键 QuickCaps 引擎？')) await invoke('/qxe/app/quit');
  };
}

/* ────────────── IPC 调试窗口 ──────────────
 * 请求流水与 socket 请求两个调试页在这里合体：
 * 左边是请求流水（界面进程 invoke + 引擎 /qxe/debug/ipc-log 合并），
 * 右边可以手填路径和 JSON 直接发一条 /qxe 请求，并看 WebSocket 会话。
 */

const IPC_KNOWN_ROUTES = [
  '/qxe/environment',
  '/qxe/config',
  '/qxe/config/raw',
  '/qxe/config/status',
  '/qxe/config/save',
  '/qxe/config/reset',
  '/qxe/config/reload',
  '/qxe/config/path',
  '/qxe/config/reveal',
  '/qxe/config/open-in-editor',
  '/qxe/user-settings',
  '/qxe/user-settings/set',
  '/qxe/keyset/recording-start',
  '/qxe/keyset/recording-stop',
  '/qxe/layer-stack',
  '/qxe/layer/push',
  '/qxe/layer/pop',
  '/qxe/key-sequence/status',
  '/qxe/utils/toggle-pause',
  '/qxe/utils/show-toast',
  '/qxe/utils/show-window',
  '/qxe/clipboard/list',
  '/qxe/clipboard/paste',
  '/qxe/clipboard/clear',
  '/qxe/cx/window-bindings',
  '/qxe/app-rules',
  '/qxe/app-rules/add',
  '/qxe/app-rules/remove',
  '/qxe/schemes',
  '/qxe/schemes/active',
  '/qxe/schemes/create',
  '/qxe/schemes/delete',
  '/qxe/schemes/open-dir',
  '/qxe/commands',
  '/qxe/action/run',
  '/qxe/app-info',
  '/qxe/app/quit',
  '/qxe/debug/log',
  '/qxe/debug/socket-sessions',
  '/qxe/debug/ipc-log',
  '/qxe/debug/ipc-log/clear',
  '/qxb/window/activate',
  '/qxb/window/close',
  '/qxb/health-check',
  '/qxb/environment',
];

let IPC_POLL = null;
let IPC_PAINT_TIMER = null;

function ipcTime(ms) {
  const d = new Date(ms);
  const p = (n, w = 2) => String(n).padStart(w, '0');
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
}

function ipcBrief(v, max = 160) {
  let s;
  if (v === null || v === undefined) s = 'null';
  else if (typeof v === 'string') s = v;
  else {
    try {
      s = JSON.stringify(v);
    } catch (e) {
      s = String(v);
    }
  }
  return s.length > max ? s.slice(0, max) + '…' : s;
}

/** 界面进程流水 + 引擎流水，按时间合并 */
function ipcMergedRows() {
  const rows = [];
  const engineBase = Date.now() - (store.ipc.uptime || 0) * 1000;
  (store.ipc.engine || []).forEach((it) => {
    rows.push({
      at: engineBase + (it.at_ms || 0),
      src: it.transport || 'engine',
      path: it.path,
      status: it.status,
      ms: it.ms,
      detail: it.detail,
      ok: it.status === 'Ok',
      kind: 'engine',
    });
  });
  IPC_LOG.forEach((e) => {
    rows.push({
      at: e.at,
      src: 'ui',
      path: e.path,
      status: e.ok ? 'Ok' : 'Error',
      ms: e.ms,
      detail: e.ok ? ipcBrief(e.res, 400) : e.err,
      ok: e.ok,
      kind: 'ui',
      entry: e,
    });
  });
  rows.sort((a, b) => a.at - b.at);
  const f = store.ipc.filter || 'all';
  const filtered = rows.filter((r) => f === 'all' || (f === 'ui' ? r.kind === 'ui' : r.kind === 'engine'));
  return filtered.slice(-260);
}

function paintIpc() {
  if (VIEW !== 'ipc-debug') return;
  const rows = ipcMergedRows();
  const box = document.getElementById('ipc_rows');
  if (!box) return;
  const follow = store.ipc.follow !== false;
  const nearBottom = box.scrollHeight - box.scrollTop - box.clientHeight < 40;
  box.innerHTML = rows.length
    ? rows
        .map(
          (r, i) => `<div class="ipc-row ${r.ok ? '' : 'is-error'}" data-ipc="${i}">
            <span class="ipc-row__t mono">${ipcTime(r.at)}</span>
            <span class="ipc-row__src ipc-src-${esc(r.src)}">${userText(r.src)}</span>
            <span class="ipc-row__path mono">${userText(r.path)}</span>
            <span class="ipc-row__st ${r.ok ? 'is-ok' : 'is-bad'}">${userText(r.status)}</span>
            <span class="ipc-row__ms mono">${userText(r.ms)}ms</span>
            <span class="ipc-row__d mono" data-i18n-ignore title="${esc(r.detail)}">${esc(r.detail)}</span>
          </div>`
        )
        .join('')
    : `<div class="cx-empty">还没有请求。左侧窗口发出任意操作就会出现在这里。</div>`;
  const count = document.getElementById('ipc_count');
  if (count) count.textContent = `界面 ${IPC_LOG.length} 条 · 引擎 ${(store.ipc.engine || []).length} 条`;
  if (follow && nearBottom) box.scrollTop = box.scrollHeight;

  box.querySelectorAll('[data-ipc]').forEach((el) => {
    el.onclick = () => {
      const r = rows[Number(el.dataset.ipc)];
      if (!r) return;
      showIpcDetail(r);
      box.querySelectorAll('.ipc-row.is-selected').forEach((n) => n.classList.remove('is-selected'));
      el.classList.add('is-selected');
    };
  });

  const sess = document.getElementById('ipc_sessions');
  if (sess) {
    const list = store.ipc.sessions || [];
    sess.innerHTML = list.length
      ? list
          .map(
            (s) => `<div class="ipc-session">
              <span class="tag is-light is-small">#${userText(s.id)}</span>
              <span class="mono is-size-7">${userText(s.transport)}</span>
              <span class="is-size-7 has-text-grey">${userText(s.origin)}</span>
              <span class="is-size-7 has-text-grey">存活 ${userText(s.since_secs)}s · ${userText(s.requests)} 次请求</span>
            </div>`
          )
          .join('')
      : `<div class="is-size-7 has-text-grey">没有活动会话（引擎没连上？）</div>`;
  }

  // 事件流（/qxf 推送面板）
  const evBox = document.getElementById('ipc_events');
  if (evBox) {
    const list = IPC_EVENTS.slice(-120).reverse();
    evBox.innerHTML = list.length
      ? list
          .map(
            (e) => `<div class="ipc-row ipc-row--event">
              <span class="ipc-row__t mono">${ipcTime(e.at)}</span>
              <span class="ipc-row__src ipc-src-evt">evt</span>
              <span class="ipc-row__path mono">${userText(e.path)}</span>
              <span class="ipc-row__st is-ok">→</span>
              <span class="ipc-row__ms mono"></span>
              <span class="ipc-row__d mono" data-i18n-ignore title="${esc(ipcBrief(e.data, 600))}">${esc(ipcBrief(e.data, 600))}</span>
            </div>`
          )
          .join('')
      : `<div class="cx-empty">还没有事件推送。改配置、按键、切层都会触发 /qxf/*。</div>`;
  }
  const evCount = document.getElementById('ipc_evt_count');
  if (evCount) evCount.textContent = `${IPC_EVENTS.length} 条`;
}

function showIpcDetail(row) {
  const el = document.getElementById('ipc_detail');
  if (!el) return;
  const sel = document.getElementById('ipc_detail_box');
  if (sel) sel.style.display = 'block';
  // 详情正文是原始 JSON / 引擎数据，整体冻结；静态标签先单独翻译。
  el.setAttribute('data-i18n-ignore', '');
  if (row.kind === 'ui') {
    const e = row.entry;
    el.textContent = `${tr('路径: ')}${e.path}\n${tr('耗时: ')}${e.ms}ms\n\n${tr('请求:\n')}${JSON.stringify(e.req, null, 2)}\n\n${
      tr(e.ok ? '响应' : '错误')
    }:\n${e.ok ? JSON.stringify(e.res, null, 2) : e.err}`;
  } else {
    el.textContent = `${tr('路径: ')}${row.path}\n${tr('来源: ')}${row.src}\n${tr('状态: ')}${row.status}\n${tr('耗时: ')}${row.ms}ms\n\n${row.detail}`;
  }
}

function scheduleIpcPaint() {
  if (IPC_PAINT_TIMER) return;
  IPC_PAINT_TIMER = setTimeout(() => {
    IPC_PAINT_TIMER = null;
    paintIpc();
  }, 120);
}

async function refreshIpcFromEngine() {
  try {
    const [log, sess] = await Promise.all([
      invoke('/qxe/debug/ipc-log', { limit: 150 }),
      invoke('/qxe/debug/socket-sessions'),
    ]);
    store.ipc.engine = log?.items || [];
    store.ipc.uptime = log?.uptime_secs || 0;
    store.ipc.sessions = sess?.sessions || [];
  } catch (e) {
    store.ipc.engine = store.ipc.engine || [];
    store.ipc.sessions = [];
  }
  paintIpc();
}

function renderIpcDebug() {
  const env = store.env || {};
  if (IPC_POLL) clearInterval(IPC_POLL);
  app.innerHTML = `
  <div class="ipc">
    <div class="ipc__bar">
      <div class="ipc__brand">
        <span class="ipc__title">IPC 调试</span>
        <span class="ipc__sub mono">ws://127.0.0.1:${esc(env.socket_port || '?')}/ws?token=***</span>
      </div>
      <div class="ipc__acts">
        <select class="select is-small" id="ipc_filter">
          <option value="all">全部流水</option>
          <option value="ui">只看界面进程</option>
          <option value="engine">只看引擎</option>
        </select>
        <button class="button is-small" id="ipc_refresh">刷新</button>
        <button class="button is-small is-primary" id="ipc_follow">跟随</button>
        <button class="button is-small" id="ipc_clear">清空</button>
        <button class="button is-small" id="ipc_copy">复制 JSON</button>
      </div>
    </div>
    <div class="ipc__body">
      <section class="ipc__pane ipc__pane--log">
        <div class="ipc__pane-head">
          <button class="ipc__tab is-active" data-ipc-tab="log">请求流水</button>
          <button class="ipc__tab" data-ipc-tab="events">事件推送</button>
          <span class="is-size-7 has-text-grey" id="ipc_count"></span>
          <span class="is-size-7 has-text-grey" id="ipc_evt_count"></span>
        </div>
        <div class="ipc__rows" id="ipc_rows"><div class="cx-empty">加载中…</div></div>
        <div class="ipc__rows" id="ipc_events" style="display:none"></div>
        <div class="ipc__sessions" id="ipc_sessions"></div>
      </section>
      <section class="ipc__pane ipc__pane--send">
        <div class="ipc__pane-head"><b>手动发送</b><span class="is-size-7 has-text-grey">直接调引擎 /qxe 路由</span></div>
        <div class="ipc__form">
          <input class="input is-small mono" id="ipc_path" list="ipc_paths" placeholder="/qxe/environment" value="/qxe/environment">
          <datalist id="ipc_paths">${IPC_KNOWN_ROUTES.map((p) => `<option value="${esc(p)}"></option>`).join('')}</datalist>
          <textarea class="textarea mono" id="ipc_body" rows="5" placeholder="JSON 请求体，可留空"></textarea>
          <div class="ipc__form-actions">
            <button class="button is-small is-primary" id="ipc_send">发送</button>
            <button class="button is-small" id="ipc_pretty">格式化</button>
            <button class="button is-small" id="ipc_last">回显最后一条</button>
          </div>
        </div>
        <div class="ipc__detail" id="ipc_detail_box" style="display:none">
          <div class="ipc__pane-head"><b>详情</b><span class="is-size-7 has-text-grey">点上面任意一行也可以看</span></div>
          <pre class="mono" id="ipc_detail"></pre>
        </div>
        <div class="ipc__result">
          <div class="ipc__pane-head"><b>发送结果</b><span class="is-size-7 has-text-grey" id="ipc_send_ms"></span></div>
          <pre class="mono" id="ipc_result">（还没发过请求）</pre>
        </div>
      </section>
    </div>
  </div>`;

  const main = document.querySelector('.ipc');
  main.querySelectorAll('[data-ipc-tab]').forEach((btn) => {
    btn.onclick = () => {
      main.querySelectorAll('[data-ipc-tab]').forEach((b) => b.classList.toggle('is-active', b === btn));
      const onLog = btn.dataset.ipcTab === 'log';
      main.querySelector('#ipc_rows').style.display = onLog ? '' : 'none';
      main.querySelector('#ipc_events').style.display = onLog ? 'none' : '';
      paintIpc();
    };
  });
  main.querySelector('#ipc_filter').value = store.ipc.filter || 'all';
  main.querySelector('#ipc_filter').onchange = (e) => {
    store.ipc.filter = e.target.value;
    paintIpc();
  };
  const followBtn = main.querySelector('#ipc_follow');
  const paintFollow = () => {
    const on = store.ipc.follow !== false;
    followBtn.classList.toggle('is-primary', on);
    followBtn.textContent = on ? '跟随：开' : '跟随：关';
  };
  paintFollow();
  followBtn.onclick = () => {
    store.ipc.follow = store.ipc.follow === false;
    paintFollow();
    paintIpc();
  };
  main.querySelector('#ipc_refresh').onclick = () => refreshIpcFromEngine();
  main.querySelector('#ipc_clear').onclick = async () => {
    IPC_LOG.length = 0;
    try {
      await invoke('/qxe/debug/ipc-log/clear');
    } catch (e) {
      /* 引擎没起来也无所谓，界面侧已经清了 */
    }
    await refreshIpcFromEngine();
  };
  main.querySelector('#ipc_copy').onclick = async () => {
    const rows = ipcMergedRows();
    const text = JSON.stringify(rows.map((r) => ({ at: ipcTime(r.at), src: r.src, path: r.path, status: r.status, ms: r.ms, detail: r.detail })), null, 2);
    try {
      await navigator.clipboard.writeText(text);
      toast('流水已复制');
    } catch (e) {
      toast('复制失败: ' + protect(e));
    }
  };
  const body = main.querySelector('#ipc_body');
  main.querySelector('#ipc_pretty').onclick = () => {
    try {
      body.value = JSON.stringify(JSON.parse(body.value || 'null'), null, 2);
    } catch (e) {
      toast('JSON 不合法: ' + protect(e.message));
    }
  };
  main.querySelector('#ipc_last').onclick = () => {
    const last = IPC_LOG[IPC_LOG.length - 1];
    if (!last) return toast('还没有请求');
    main.querySelector('#ipc_path').value = last.path;
    body.value = JSON.stringify(last.req ?? null, null, 2);
  };
  main.querySelector('#ipc_send').onclick = async () => {
    const path = main.querySelector('#ipc_path').value.trim();
    const raw = body.value.trim();
    const result = main.querySelector('#ipc_result');
    const ms = main.querySelector('#ipc_send_ms');
    if (!path) return toast('先填一个路由');
    // 静态占位仍由 i18n 翻译；一旦写入用户/引擎原始载荷就冻结这段文本。
    result.setAttribute('data-i18n-ignore', '');
    let payload = null;
    if (raw) {
      try {
        payload = JSON.parse(raw);
      } catch (e) {
        result.textContent = tr('请求体不是合法 JSON:\n') + String(e.message);
        return;
      }
    }
    const t0 = performance.now();
    try {
      const res = await invoke(path, payload);
      ms.textContent = `${Math.round(performance.now() - t0)}ms · Ok`;
      result.textContent = JSON.stringify(res, null, 2);
    } catch (e) {
      ms.textContent = `${Math.round(performance.now() - t0)}ms · Error`;
      result.textContent = String((e && e.message) || e);
    }
  };

  IPC_SUBS.add(scheduleIpcPaint);
  IPC_POLL = setInterval(() => refreshIpcFromEngine(), 2000);
  // 调试窗口常常是第一个打开的窗口，环境信息要自己拉一次
  invoke('/qxe/environment')
    .then((env) => {
      store.env = env || {};
      const sub = main.querySelector('.ipc__sub');
      if (sub) sub.textContent = `ws://127.0.0.1:${env?.socket_port || '?'}/ws?token=***`;
    })
    .catch(() => {});
  refreshIpcFromEngine();
}

function stripJsonc(t) {
  return t
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/(^|[^:])\/\/.*$/gm, '$1')
    .replace(/,(\s*[}\]])/g, '$1');
}

function renderApps(main) {
  main.innerHTML = `<h1 class="title is-5">应用规则</h1><div id="apps-body"><div class="cx-empty">加载中…</div></div>`;
  const body = main.querySelector('#apps-body');
  invoke('/qxe/app-rules')
    .then((r) => {
      const layers = r?.layers || [];
      if (!layers.length) {
        body.innerHTML = `<div class="box"><div class="cx-empty">还没有应用规则<br/><br/>
          在 keymap.jsonc 里给层加 <span class="mono">activation: { "type": "auto_app", "apps": ["code.exe"] }</span>，
          或给条目加 <span class="mono">"when": { "apps": ["windowsterminal.exe"], "action": "..." }</span></div></div>`;
        return;
      }
      body.innerHTML = layers
        .map(
          (l) => `<div class="box">
            <h2 class="title is-6">${userText(l.name)}</h2>
            ${(l.auto_apps || []).length
              ? `<p class="is-size-7 has-text-grey">层自动激活：${l.auto_apps.map((a) => `<span class="tag is-light">${userText(a)}</span>`).join(' ')}</p>`
              : ''}
            ${(l.when_items || [])
              .map(
                (it) => `<div class="cx-row">
                  <div style="display:flex;gap:3px"><kbd>${userText(it.keys)}</kbd></div>
                  <div class="cx-row__label"><span style="color:var(--text)">${userText(it.label)}</span></div>
                  <div>${it.apps.map((a) => `<span class="tag is-light is-small">${userText(a)}</span>`).join(' ')}</div>
                </div>`
              )
              .join('')}
          </div>`
        )
        .join('');
    })
    .catch((e) => (body.innerHTML = `<div class="notification is-danger is-light">${userText(String(e))}</div>`));
}

function renderAbout(main) {
  const e = store.env;
  main.innerHTML = `
    <h1 class="title is-5">关于</h1>
    <div class="box">
      <div style="display:flex;gap:.9rem;align-items:center;margin-bottom:.9rem">
        <div class="cx-brand__logo cx-brand__logo--lg" aria-label="快键 QuickCaps"></div>
        <div style="min-width:0">
          <div style="font-weight:600;color:var(--text-strong);font-size:1rem">快键 QuickCaps ${userText('v' + (e.app_version || ''))}</div>
          <div style="font-size:.78rem;color:var(--text-mute);line-height:1.5;margin-top:.15rem">
            CapsLock 增强工具：别名修饰键、层、窗口槽位、剪贴板槽位、which-key 键序列、速查表、命令面板、多方案切换。
          </div>
        </div>
      </div>
      <div class="content is-small">
        <table class="table is-narrow is-fullwidth" style="background:transparent">
          <tbody>
            <tr><td class="has-text-grey">引擎</td><td class="mono">Rust + Win32 (WH_KEYBOARD_LL / SendInput)</td></tr>
            <tr><td class="has-text-grey">界面</td><td class="mono">Tauri 2 + WebView2 + Bulma / Buefy 设计系统</td></tr>
            <tr><td class="has-text-grey">IPC</td><td class="mono">axum WebSocket（origin + token）</td></tr>
            <tr><td class="has-text-grey">数据目录</td><td class="mono">${userText(e.data_dir || '-')}</td></tr>
          </tbody>
        </table>
      </div>
      <div class="field is-grouped">
        <p class="control"><button class="button is-small" id="sheet">打开速查表</button></p>
        <p class="control"><button class="button is-small" id="theme">切换明/暗主题</button></p>
      </div>
    </div>`;
  main.querySelector('#sheet').onclick = () => winAction('cheat-sheet', 'show');
  main.querySelector('#theme').onclick = () => {
    const order = ['system', 'light', 'dark'];
    const cur = localStorage.getItem('cx-theme') || 'system';
    const next = order[(order.indexOf(cur) + 1) % order.length];
    localStorage.setItem('cx-theme', next);
    applyTheme(next);
    invoke('/qxe/user-settings/set', { general: { theme: next } }).catch(() => {});
    toast('主题：' + (next === 'system' ? '跟随系统' : next === 'light' ? '浅色' : '深色'));
  };
}


/* ────────────── 键位方案（多方案合并） ────────────── */

async function renderSchemes(main) {
  const r = await invoke('/qxe/schemes').catch(() => null);
  if (!r) {
    main.innerHTML = '<div class="notification is-danger is-light">读取方案列表失败</div>';
    return;
  }
  const active = new Set(r.active || []);
  const schemes = r.schemes || [];
  main.innerHTML = `
    <h1 class="title is-5">键位方案</h1>
    <div class="box">
      <div class="level" style="margin-bottom:.5rem">
        <div class="level-left"><h2 class="title is-6" style="margin:0">当前生效</h2></div>
        <div class="level-right"><span class="is-size-7 has-text-grey">勾选即切换，多个方案会合并</span></div>
      </div>
      <div id="scheme-list">
        ${schemes
          .map(
            (sc) => `<div class="cx-row" style="align-items:center">
              <label class="checkbox" style="display:flex;align-items:center;gap:.55rem;flex:1;min-width:0">
                <input type="checkbox" data-scheme="${esc(sc.name)}" ${active.has(sc.name) ? 'checked' : ''}>
                <span style="min-width:0">
                  <b style="color:var(--text-strong);font-weight:500">${userText(sc.name)}${sc.builtin ? ' <span class="tag is-light is-small">内置</span>' : ''}</b>
                  <span style="display:block;color:var(--text-mute);font-size:.74rem" class="mono">${userText(sc.path)}</span>
                </span>
              </label>
              <span class="tag ${sc.valid ? 'is-success' : 'is-danger'} is-light is-small">${sc.valid ? '有效' : sc.errors + ' 个问题'}</span>
              <span class="is-size-7 has-text-grey" style="width:96px;text-align:right">${sc.layers} 层 / ${sc.bindings} 条绑定</span>
              ${sc.builtin ? '' : `<button class="button is-small is-danger is-light" data-delscheme="${esc(sc.name)}">删除</button>`}
            </div>`
          )
          .join('')}
      </div>
      <p class="is-size-7 has-text-grey" style="margin-top:.6rem">
        合并规则：层按 <span class="mono">id</span> 覆盖或追加；<span class="mono">custom_modifiers</span> 与
        <span class="mono">vars</span> 逐键覆盖（后面的方案优先）。</p>
    </div>

    <div class="box">
      <h2 class="title is-6">新建方案</h2>
      <div class="field is-horizontal">
        <div class="field-label is-small"><label class="label">名称</label></div>
        <div class="field-body"><div class="control">
          <input class="input is-small mono" id="new-name" placeholder="例如 vim、idea、游戏宏">
          <p class="help">只能是字母/数字/-/_，会生成 <span class="mono">schemes/&lt;名称&gt;.jsonc</span></p>
        </div></div>
      </div>
      <div class="field is-horizontal">
        <div class="field-label is-small"><label class="label">模板</label></div>
        <div class="field-body"><div class="control"><div class="select is-small">
          <select id="new-from">
            <option value="default">复制当前默认方案</option>
            <option value="blank">空白方案（一个示例层）</option>
          </select>
        </div></div></div>
      </div>
      <div class="field is-grouped">
        <p class="control"><button class="button is-primary is-small" id="new-create">创建</button></p>
        <p class="control"><button class="button is-small" id="open-dir">打开方案目录</button></p>
      </div>
    </div>`;

  const applyActive = async (names) => {
    try {
      const res = await invoke('/qxe/schemes/active', { names });
      toast('生效方案：' + protect((res.active || []).join(' + ')));
      await loadAll();
      renderSchemes(main);
    } catch (e) {
      alertI18n('切换失败: ' + protect(e));
      renderSchemes(main);
    }
  };

  main.querySelectorAll('input[data-scheme]').forEach((el) =>
    el.addEventListener('change', () => {
      const names = [...main.querySelectorAll('input[data-scheme]')]
        .filter((x) => x.checked)
        .map((x) => x.dataset.scheme);
      if (!names.length) {
        el.checked = true;
        alertI18n('至少要有一个生效方案');
        return;
      }
      applyActive(names);
    })
  );

  main.querySelectorAll('[data-delscheme]').forEach((b) =>
    b.addEventListener('click', async () => {
      const name = b.dataset.delscheme;
      if (!confirmI18n('删除方案 ' + protect(name) + '？（文件会一起删掉）')) return;
      try {
        await invoke('/qxe/schemes/delete', { name });
        await loadAll();
        renderSchemes(main);
      } catch (e) {
        alertI18n('删除失败: ' + protect(e));
      }
    })
  );

  main.querySelector('#open-dir').onclick = () => invoke('/qxe/schemes/open-dir');
  main.querySelector('#new-create').onclick = async () => {
    const name = main.querySelector('#new-name').value.trim();
    if (!name) return alertI18n('请填名称');
    try {
      await invoke('/qxe/schemes/create', { name, from: main.querySelector('#new-from').value });
      await loadAll();
      renderSchemes(main);
      toast('方案已创建，勾选即可生效');
    } catch (e) {
      alertI18n('创建失败: ' + protect(e));
    }
  };
}

/* ────────────── 速查表 ────────────── */

/** 键位 → 键帽：配置里的 chord 用 '-' 分隔（cx-shift-f1 / ctrl-shift-b） */
function kbdChips(keys) {
  return String(keys ?? '')
    .split(' ')
    .filter(Boolean)
    .map((chord) =>
      chord
        .split('-')
        .filter(Boolean)
        .map((k) => `<kbd>${userText(k)}</kbd>`)
        .join('')
    )
    .join('<span class="cs-sep">+</span>');
}

async function renderCheatSheet() {
  // 速查表用真表：数据直接来自引擎 /qxe/commands（层名 + keys + 动作标签），
  // 打开时拉一次，按层分组 + 搜索；拿不到数据时回落到占位文案。
  app.innerHTML = `<div class="mini">
    <div class="mini-head"><span class="title">快捷键速查表</span><span class="grow"></span>
      <span class="tag is-light" id="cs-count">…</span>
      <button class="mini-close" data-act="hide">×</button></div>
    <div class="mini-body">
      <input class="input is-small" id="cs-q" placeholder="搜索键位 / 动作 / 层…" autofocus>
      <div id="cs-body" style="margin-top:.6rem"><div class="cx-empty">加载中…</div></div>
    </div>
  </div>`;
  document.querySelector('[data-act="hide"]').onclick = () => winAction('cheat-sheet', 'hide');

  let items = [];
  try {
    const r = await invoke('/qxe/commands');
    items = Array.isArray(r?.items) ? r.items : [];
  } catch (e) {
    items = [];
  }
  const countEl = document.getElementById('cs-count');
  const bodyEl = document.getElementById('cs-body');
  if (!items.length) {
    countEl.textContent = '0 条';
    bodyEl.innerHTML = `<div class="placeholder">
      <p class="has-text-mute">当前版本未提供速查表。请通过 keymap 编辑器查看你当前的快捷键配置。</p>
    </div>`;
    return;
  }

  const groups = new Map();
  for (const it of items) {
    const name = it.layer || '默认层';
    if (!groups.has(name)) groups.set(name, []);
    groups.get(name).push(it);
  }
  const total = items.length;

  const draw = (kw = '') => {
    const q = String(kw).trim().toLowerCase();
    let shown = 0;
    const html = [...groups.entries()]
      .map(([name, list]) => {
        const rows = list.filter(
          (it) =>
            !q ||
            String(it.keys ?? '').toLowerCase().includes(q) ||
            String(it.label ?? '').toLowerCase().includes(q) ||
            name.toLowerCase().includes(q)
        );
        if (!rows.length) return '';
        shown += rows.length;
        return `<div class="cs-group">
          <div class="cs-group__head"><span>${userText(name)}</span>
            <span class="cs-group__count">${rows.length}</span></div>
          ${rows
            .map(
              (it) => `<div class="cx-list-item cs-row">
                <div class="cs-keys">${kbdChips(it.keys)}</div>
                <div class="cx-clip-text">${it.label ? userText(it.label) : esc(describeAction(it.action))}</div>
              </div>`
            )
            .join('')}
        </div>`;
      })
      .join('');
    countEl.textContent = q ? `${shown} / ${total} 条` : `${total} 条`;
    bodyEl.innerHTML = html || '<div class="cx-empty">没有匹配的快捷键</div>';
  };

  draw();
  const q = document.getElementById('cs-q');
  q.focus();
  q.oninput = () => draw(q.value);
}

/* ────────────── 剪贴板历史 ────────────── */

async function renderClipboard() {
  app.innerHTML = `<div class="mini">
    <div class="mini-head"><span class="title">剪贴板历史</span><span class="grow"></span>
      <button class="button is-small is-white is-outlined" id="clear">清空</button>
      <button class="mini-close" data-act="hide">×</button></div>
    <div class="mini-body" id="body"><div class="cx-empty">加载中…</div></div>
  </div>`;
  document.querySelector('[data-act="hide"]').onclick = () => winAction('clipboard', 'hide');
  document.getElementById('clear').onclick = async () => {
    await invoke('/qxe/clipboard/clear');
    drawClip();
  };
  await drawClip();
}

async function drawClip() {
  const body = document.getElementById('body');
  const r = await invoke('/qxe/clipboard/list', { limit: 80 }).catch(() => ({ items: [] }));
  const items = r?.items || [];
  if (!items.length) {
    body.innerHTML = '<div class="cx-empty">还没有历史记录<br/>复制一段文字或一张图片试试</div>';
    return;
  }
  body.innerHTML = items
    .map((it, i) => {
      const badge = i === 0 ? '最近' : userText('#' + it.id);
      if (it.kind === 'image') {
        const img = it.thumb_b64
          ? `<img src="data:image/png;base64,${it.thumb_b64}" style="max-width:100%;max-height:110px;border-radius:6px;display:block">`
          : '<span class="is-size-7">（图片）</span>';
        return `<div class="cx-list-item" data-id="${it.id}">
          <div style="flex:1;min-width:0">${img}</div>
          <div class="cx-meta">${userText(it.meta || '')}<br/>${badge}</div></div>`;
      }
      return `<div class="cx-list-item" data-id="${it.id}">
        <div class="cx-clip-text">${userText(it.content)}</div>
        <div class="cx-meta">${userText(it.meta || '')}<br/>${badge}</div></div>`;
    })
    .join('');
  body.querySelectorAll('.cx-list-item').forEach((el) =>
    el.addEventListener('click', async () => {
      // 先把历史窗口藏起来并让焦点回到原应用，再让引擎做“临时粘贴 → 还原剪贴板”事务。
      // 不用 setTimeout：隐藏后的 WebView2 会节流计时器。hide 命令先发，引擎侧负责等焦点稳定。
      await winAction('clipboard', 'hide').catch(() => {});
      await invoke('/qxe/clipboard/paste', { id: Number(el.dataset.id) }).catch(() => {});
    })
  );
}

/* ────────────── 命令面板 ────────────── */

async function renderCommandPad() {
  // 命令面板生命周期：pad_init + pad_capture_prev_app
  T.core.invoke('pad_init', {}).catch(() => {});
  T.core.invoke('pad_capture_prev_app', {}).catch(() => {});
  app.innerHTML = `<div class="mini">
    <div class="mini-head"><span class="title">命令面板</span><span class="grow"></span>
      <button class="mini-close" data-act="hide">×</button></div>
    <div class="mini-body">
      <input class="input is-small" id="q" placeholder="搜索键位 / 动作…" style="margin-bottom:.6rem" autofocus>
      <div id="list"></div>
    </div></div>`;
  document.querySelector('[data-act="hide"]').onclick = () => winAction('command-pad', 'hide');
  const r = await invoke('/qxe/commands').catch(() => ({ items: [] }));
  const all = r?.items || [];
  let sel = 0;
  const filtered = (kw) =>
    all.filter(
      (i) =>
        !kw ||
        i.keys.toLowerCase().includes(kw.toLowerCase()) ||
        tr(describeAction(i.action)).includes(kw) ||
        i.layer.toLowerCase().includes(kw.toLowerCase())
    );
  const draw = (kw = '') => {
    const items = filtered(kw);
    sel = Math.min(sel, Math.max(items.length - 1, 0));
    document.getElementById('list').innerHTML =
      items
        .map(
          (i, n) => `<div class="cx-list-item ${n === sel ? 'is-selected' : ''}" data-n="${n}">
            <div style="display:flex;gap:3px;flex:0 0 auto">${String(i.keys)
              .split(' ')
              .map((k) => `<kbd>${userText(k)}</kbd>`)
              .join('')}</div>
            <div class="cx-clip-text">${esc(describeAction(i.action))}</div>
            <div class="cx-meta">${userText(i.layer)}</div></div>`
        )
        .join('') || '<div class="cx-empty">没有匹配的命令</div>';
    document.querySelectorAll('#list .cx-list-item').forEach((el) =>
      el.addEventListener('click', () => run(items[Number(el.dataset.n)]))
    );
  };
  const run = async (item) => {
    if (!item) return;
    // pad_fire：经 Tauri 命令执行选中命令
    await T.core.invoke('pad_fire', { item }).catch(async () => {
      await invoke('/qxe/action/run', { layer: item.layer, keys: item.keys }).catch(() => {});
    });
    T.core.invoke('pad_surface_clear', {}).catch(() => {});
    T.core.invoke('pad_restore_prev_app', {}).catch(() => {});
    winAction('command-pad', 'hide');
  };
  const q = document.getElementById('q');
  q.focus();
  q.oninput = () => {
    T.core.invoke('pad_edit', { text: q.value }).catch(() => {});
    draw(q.value);
  };
  q.onkeydown = (e) => {
    const items = filtered(q.value);
    if (e.key === 'ArrowDown') {
      sel = Math.min(sel + 1, items.length - 1);
      draw(q.value);
      e.preventDefault();
    }
    if (e.key === 'ArrowUp') {
      sel = Math.max(sel - 1, 0);
      draw(q.value);
      e.preventDefault();
    }
    if (e.key === 'Enter') {
      run(items[sel]);
      e.preventDefault();
    }
    if (e.key === 'Escape') {
      T.core.invoke('pad_surface_clear', {}).catch(() => {});
      T.core.invoke('pad_restore_prev_app', {}).catch(() => {});
      winAction('command-pad', 'hide');
    }
  };
  draw();
  // 把当前候选喂给 pad_list_candidates 对应的 UI 状态
  T.core.invoke('pad_edit', { text: '' }).catch(() => {});
}

/* ────────────── which-key ────────────── */

async function renderWhichKey() {
  app.innerHTML = `<div class="mini">
    <div class="mini-head"><span class="title">which-key</span><span class="grow"></span>
      <span class="tag is-light mono" id="seq">cx</span></div>
    <div class="mini-body" id="wk-body"><div class="cx-empty">等待按键…</div></div>
  </div>`;
  invoke('/qxe/key-sequence/status')
    .then((r) => r && r.candidates && r.candidates.length && drawWk(r))
    .catch(() => {});
  T.event.listen('qx-event', (e) => {
    const p = e.payload;
    if (p?.path !== '/qxf/key-sequence/progress') return;
    drawWk(p.data || {});
  });
}

function drawWk(d) {
  const matched = d.matched || [];
  const cands = d.candidates || [];
  const seqEl = document.getElementById('seq');
  if (seqEl) seqEl.textContent = ['cx', ...matched].join(' ');
  const body = document.getElementById('wk-body');
  if (!body) return;
  if (!cands.length) {
    body.innerHTML = '<div class="cx-empty">没有后续按键</div>';
    return;
  }
  const groups = new Map();
  for (const c of cands) {
    const k = c.next || '·';
    if (!groups.has(k)) groups.set(k, { next: k, labels: [], prefix: false });
    const g = groups.get(k);
    if (c.label && !g.labels.includes(c.label)) g.labels.push(c.label);
    if (c.is_prefix) g.prefix = true;
  }
  body.innerHTML = [...groups.values()]
    .map(
      (g) => `<div class="wk-item">
        <kbd>${userText(g.next)}</kbd>
        <span class="wk-label">${userText(g.labels.join(' / '))}</span>
        ${g.prefix ? '<span class="wk-more">›</span>' : ''}
      </div>`
    )
    .join('');
}

/* ────────────── 编辑键位（录制） ────────────── */

async function renderEditKeymap() {
  const cfg = (await invoke('/qxe/config').catch(() => null))?.config;
  const layers = (cfg?.layers || []).filter((l) => l.enabled !== false);
  const actions = [
    'send_keys','clipboard_copy','clipboard_cut','clipboard_paste','clipboard_paste_plain',
    'bind_window','activate_window','layer_push','layer_pop','layer_toggle','layer_swap',
    'show_preferences','show_cheat_sheet','show_command_pad','edit_keymap','toggle_caps_lock','noop',
  ];
  app.innerHTML = `<div class="mini">
    <div class="mini-head"><span class="title">编辑键位</span><span class="grow"></span>
      <button class="mini-close" data-act="hide">×</button></div>
    <div class="mini-body">
      <div class="box" style="padding:.9rem">
        <h2 class="title is-6">1. 录制按键</h2>
        <p class="is-size-7 has-text-grey">点开始后按下组合键，下面会显示可以写进 keymap.jsonc 的键名。</p>
        <div id="rec" class="notification is-light" style="text-align:center">点击开始录制
          <div class="mono" id="keys" style="font-size:1.1rem;margin-top:.3rem"></div></div>
        <div class="field is-grouped">
          <p class="control"><button class="button is-primary is-small" id="start">开始录制</button></p>
          <p class="control"><button class="button is-small" id="stop">停止</button></p>
        </div>
      </div>
      <div class="box" style="padding:.9rem">
        <h2 class="title is-6">2. 写入层</h2>
        <div class="field is-horizontal"><div class="field-label is-small"><label class="label">目标层</label></div>
          <div class="field-body"><div class="control"><div class="select is-small">
            <select id="layer">${layers.map((l) => `<option data-i18n-ignore>${esc(l.name)}</option>`).join('')}</select>
          </div></div></div></div>
        <div class="field is-horizontal"><div class="field-label is-small"><label class="label">动作</label></div>
          <div class="field-body"><div class="control"><div class="select is-small">
            <select id="action">${actions.map((a) => `<option value="${a}">${esc(describeAction({ action: a }))}</option>`).join('')}</select>
          </div></div></div></div>
        <div class="field is-horizontal"><div class="field-label is-small"><label class="label">或键序列</label></div>
          <div class="field-body"><div class="control">
            <input class="input is-small mono" id="seq" placeholder="例如 ctrl-a / down*5">
          </div></div></div>
        <div class="field"><div class="control">
          <button class="button is-primary is-small" id="apply">写入 keymap.jsonc</button></div></div>
      </div>
    </div></div>`;
  document.querySelector('[data-act="hide"]').onclick = () => winAction('edit-keymap', 'hide');
  const keysEl = document.getElementById('keys');
  const recEl = document.getElementById('rec');
  let recording = false;
  T.event.listen('qx-event', (e) => {
    const p = e.payload;
    if (p?.path === '/qxf/keyset/recording' && recording) {
      keysEl.textContent = p.data.keys || '';
      recEl.className = 'notification is-primary is-light';
    }
  });
  document.getElementById('start').onclick = async () => {
    recording = true;
    recEl.className = 'notification is-primary is-light';
    keysEl.textContent = '';
    await invoke('/qxe/keyset/recording-start');
  };
  document.getElementById('stop').onclick = async () => {
    recording = false;
    recEl.className = 'notification is-light';
    const r = await invoke('/qxe/keyset/recording-stop');
    keysEl.textContent = r?.keys || keysEl.textContent;
  };
  document.getElementById('apply').onclick = async () => {
    const layer = document.getElementById('layer').value;
    const seq = document.getElementById('seq').value.trim();
    const action = seq || document.getElementById('action').value;
    const keys = (keysEl.textContent || '').replace(/\s+/g, ' ').trim();
    if (!keys) return alertI18n('请先录制按键');
    try {
      await invoke('/qxe/config/append-item', { layer, keys, action });
      toast('已写入 ' + protect(layer) + ': ' + protect(keys) + ' → ' + protect(action));
    } catch (e) {
      alertI18n('写入失败: ' + protect(e));
    }
  };
}

/* ────────────── 关于窗 / HUD / Toast / 键盘图 ────────────── */

async function renderAppInfo() {
  const e = await invoke('/qxe/environment').catch(() => ({}));
  const info = await invoke('/qxe/app-info').catch(() => ({}));
  app.innerHTML = `<div class="mini">
    <div class="mini-head"><span class="title">关于</span><span class="grow"></span>
      <button class="mini-close" data-act="hide">×</button></div>
    <div class="mini-body">
      <div class="cx-brand" style="padding:.2rem 0 .8rem">
        <div class="cx-brand__logo" aria-label="快键 QuickCaps"></div>
        <div><div class="cx-brand__name">${userText(info.name || '快键 QuickCaps')}</div>
        <div class="cx-brand__ver">${userText('v' + (e.app_version || ''))}</div></div>
      </div>
      <p class="is-size-7 has-text-grey">${userText(info.note || '')}</p>
      <div class="content is-size-7 mono" style="margin-top:.6rem">
        <div>引擎 ${userText(info.engine || '')}</div>
        <div>界面 ${userText(info.ui || '')}</div>
        <div>IPC ${userText(info.ipc || '')}</div>
      </div>
    </div></div>`;
  document.querySelector('[data-act="hide"]').onclick = () => winAction('app-info', 'hide');
}

async function renderHud() {
  // HUD 是透明浮层：按键轨迹 + 后续候选列，没有“就绪”占位
  app.innerHTML = `<div class="hud-card"><div class="hud__trail" id="hud-trail" data-i18n-ignore></div>
    <div class="hud__menu" id="hud-menu" data-i18n-ignore></div></div>`;
  let state = { matched: [], candidates: [], layer: 'base' };
  const draw = () => {
    const trail = document.getElementById('hud-trail');
    const menu = document.getElementById('hud-menu');
    if (!trail || !menu) return;
    const prefix = state.layer && state.layer !== 'base' ? state.layer : 'cx';
    trail.textContent = [prefix, ...(state.matched || [])].join(' ');
    const groups = new Map();
    for (const c of state.candidates || []) {
      const k = c.next || c.keys || '·';
      if (!groups.has(k)) groups.set(k, []);
      groups.get(k).push(c.label || c.keys || '');
    }
    menu.innerHTML = [...groups.entries()].map(([k, labels]) =>
      `<div class="hud__col"><span class="hud__seg">${esc(k)}</span>` +
      labels.slice(0, 3).map((l) => `<span class="hud__action">${userText(l)}</span>`).join('') +
      `</div>`).join('');
  };
  T.event.listen('qx-event', (e) => {
    const p = e.payload;
    if (p?.path === '/qxf/key-sequence/progress') {
      state = { ...state, ...(p.data || {}) };
      draw();
    }
    if (p?.path === '/qxf/layer/changed') {
      state.layer = p.data?.layer || 'base';
      draw();
    }
  });
  invoke('/qxe/key-sequence/status').then((r) => {
    if (r) { state = { ...state, ...r }; draw(); }
  }).catch(() => {});
}

async function renderToast() {
  // toast 是原生窗口，只有收到实际消息才显示；这里不预置占位文字。
  app.innerHTML = `<div class="toast-card"><div id="msg"></div></div>`;
  const show = (msg, duration) => {
    // 引擎推来的 toast 已经是最终文案；在这里翻译会把英文当源串二次处理。
    document.getElementById('msg').textContent = String(msg ?? '');
    clearTimeout(window.__toastTimer);
    const ms = Number(duration) > 0 ? Number(duration) : 2400;
    window.__toastTimer = setTimeout(() => winAction('toast', 'hide'), ms);
  };
  T.event.listen('qx-event', (e) => {
    const p = e.payload;
    if (p?.path === '/qxf/toast') show(p.data.message || '', p.data.duration);
  });
}

async function renderKeyboardMap() {
  const cfg = (await invoke('/qxe/config').catch(() => null))?.config;
  const layers = (cfg?.layers || []).filter((l) => l.enabled !== false);
  const base = layers.find((l) => l.type === 'base') || layers[0];
  const bound = new Map((base?.items || []).map((i) => [String(i.keys).toLowerCase(), describeAction(i.action)]));
  const rows = [
    ['`', '1', '2', '3', '4', '5', '6', '7', '8', '9', '0', '-', '=', 'backspace'],
    ['tab', 'q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p', '[', ']', '\\'],
    ['capslock', 'a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l', ';', "'", 'enter'],
    ['shift', 'z', 'x', 'c', 'v', 'b', 'n', 'm', ',', '.', '/', 'shift'],
    ['ctrl', 'win', 'alt', 'space', 'alt', 'win', 'ctrl'],
  ];
  app.innerHTML = `<div class="mini">
    <div class="mini-head"><span class="title">键盘图（基础层）</span><span class="grow"></span>
      <button class="mini-close" data-act="hide">×</button></div>
    <div class="mini-body">
      <div style="display:grid;grid-template-columns:repeat(14,1fr);gap:5px">
        ${rows
          .flat()
          .map((k) => {
            const hit = bound.get('cx-' + k) || bound.get(k);
            const hitTitle = hit ? tr(hit) : '';
            return `<div data-i18n-ignore title="${esc(hitTitle)}" style="border:1px solid ${hit ? 'var(--primary)' : 'var(--border-light)'};
              background:${hit ? 'rgba(14,114,180,.18)' : 'var(--scheme-main-bis)'};border-radius:6px;padding:7px 4px;
              text-align:center;font-size:.7rem;color:${hit ? 'var(--text-strong)' : 'var(--text-secondary)'}">${esc(k)}</div>`;
          })
          .join('')}
      </div>
      <p class="is-size-7 has-text-grey" style="margin-top:.7rem">高亮 = 基础层已绑定（悬停看动作）</p>
    </div></div>`;
  document.querySelector('[data-act="hide"]').onclick = () => winAction('keyboard-map', 'hide');
}

/* ────────────── 应用规则（/apps；既可独立窗口，也作为偏好设置里的一个标签页） ────────────── */

function appsHtml(withBack) {
  const cfg = store.config || { layers: [] };
  const layers = (cfg.layers || []).map((l) => l.name);
  const back = withBack
    ? `<div class="field" style="margin-bottom:.2rem">
         <button class="button is-small" id="back-prefs">
           <span class="icon is-small"><i class="mdi mdi-arrow-left"></i></span><span>返回偏好设置</span></button>
       </div>`
    : '';
  return `${back}
    <div class="level" style="margin-bottom:.6rem">
      <div class="level-left"><h1 class="title is-5" style="margin:0">应用规则</h1></div>
      <div class="level-right"><span class="is-size-7 has-text-grey">
        写进 keymap.jsonc：层用 <span class="mono">activation.type = auto_app</span>，条目用 <span class="mono">when.apps</span></span></div>
    </div>
    <div class="box">
      <h2 class="title is-6">新增规则</h2>
      <div class="field is-horizontal">
        <div class="field-label is-small"><label class="label">作用对象</label></div>
        <div class="field-body"><div class="control"><div class="select is-small is-fullwidth">
          <select id="mode">
            <option value="layer">整层：匹配应用时自动激活该层</option>
            <option value="binding">单个键位：只在匹配应用里换动作</option>
          </select>
        </div></div></div>
      </div>
      <div class="field is-horizontal">
        <div class="field-label is-small"><label class="label">层级</label></div>
        <div class="field-body"><div class="control"><div class="select is-small is-fullwidth">
          <select id="layer">${layers.map((l) => `<option data-i18n-ignore>${esc(l)}</option>`).join('')}</select>
        </div></div></div>
      </div>
      <div class="field is-horizontal">
        <div class="field-label is-small"><label class="label">应用</label></div>
        <div class="field-body"><div class="control">
          <input class="input is-small mono" id="apps" placeholder="code.exe, windowsterminal.exe">
          <p class="help">可执行文件名或窗口标题片段，逗号分隔</p>
        </div></div>
      </div>
      <div id="bind-fields">
        <div class="field is-horizontal">
          <div class="field-label is-small"><label class="label">键位</label></div>
          <div class="field-body"><div class="control">
            <input class="input is-small mono" id="keys" placeholder="例如 cx-a">
          </div></div>
        </div>
        <div class="field is-horizontal">
          <div class="field-label is-small"><label class="label">动作</label></div>
          <div class="field-body"><div class="control">
            <input class="input is-small mono" id="action" placeholder="例如 ctrl-left 或 clipboard_paste">
          </div></div>
        </div>
      </div>
      <div class="field"><div class="control">
        <button class="button is-primary is-small" id="add">添加规则</button>
      </div></div>
    </div>
    <div id="apps-list"><div class="cx-empty">加载中…</div></div>`;
}

async function appsWire(host, withBack) {
  const modeSel = host.querySelector('#mode');
  const bindFields = host.querySelector('#bind-fields');
  const toggleFields = () => {
    bindFields.style.display = modeSel.value === 'binding' ? '' : 'none';
  };
  toggleFields();
  modeSel.onchange = toggleFields;

  if (withBack) {
    const back = host.querySelector('#back-prefs');
    if (back) back.onclick = () => { winAction('preferences', 'show').catch(() => {}); winAction(VIEW, 'hide').catch(() => {}); };
  }

  const draw = async () => {
    const r = await invoke('/qxe/app-rules').catch(() => ({ layers: [] }));
    const rows = [];
    for (const l of r.layers || []) {
      if ((l.auto_apps || []).length) {
        rows.push({ mode: 'layer', layer: l.name, apps: l.auto_apps, keys: '', label: '整层自动激活' });
      }
      for (const it of l.when_items || []) {
        rows.push({ mode: 'binding', layer: l.name, apps: it.apps, keys: it.keys, label: it.label });
      }
    }
    const el = host.querySelector('#apps-list');
    if (!rows.length) {
      el.innerHTML = `<div class="box"><div class="cx-empty">还没有规则<br/><br/>
        比如：让 <span class="mono">windowsterminal.exe</span> 自动进入某个层，
        或让 <span class="mono">cx-a</span> 在终端里改成 <span class="mono">ctrl-left</span></div></div>`;
      return;
    }
    el.innerHTML = `<div class="box" style="padding:.4rem">
      <table class="table is-fullwidth is-narrow" style="background:transparent;margin:0">
        <thead><tr>
          <th style="width:80px">类型</th><th style="width:170px">层级</th>
          <th>应用</th><th style="width:110px">键位</th><th>动作</th><th style="width:64px"></th>
        </tr></thead>
        <tbody>
        ${rows
          .map(
            (r, i) => `<tr>
              <td><span class="tag ${r.mode === 'layer' ? 'is-info' : 'is-link'} is-light is-small">
                ${r.mode === 'layer' ? '整层' : '键位'}</span></td>
              <td class="is-size-7">${userText(r.layer)}</td>
              <td>${r.apps.map((a) => `<span class="tag is-light is-small" style="margin:1px">${userText(a)}</span>`).join('')}</td>
              <td>${r.keys ? `<kbd>${userText(r.keys)}</kbd>` : '<span class="has-text-grey">—</span>'}</td>
              <td class="is-size-7">${r.mode === 'binding' ? userText(r.label) : '匹配时自动激活该层'}</td>
              <td><button class="button is-small is-danger is-light" data-del="${i}">删除</button></td>
            </tr>`
          )
          .join('')}
        </tbody>
      </table></div>`;
    el.querySelectorAll('[data-del]').forEach((b) =>
      b.addEventListener('click', async () => {
        const row = rows[Number(b.dataset.del)];
        try {
          await invoke('/qxe/app-rules/remove', { mode: row.mode, layer: row.layer, keys: row.keys });
          toast('规则已删除');
          await loadAll();
          draw();
        } catch (e) {
          alertI18n('删除失败: ' + protect(e));
        }
      })
    );
  };

  host.querySelector('#add').onclick = async () => {
    const mode = modeSel.value;
    const layer = host.querySelector('#layer').value;
    const apps = host.querySelector('#apps').value.trim();
    const keys = host.querySelector('#keys').value.trim();
    const action = host.querySelector('#action').value.trim();
    if (!apps) return alertI18n('请填写应用');
    if (mode === 'binding' && !keys) return alertI18n('键位模式下需要填键位');
    try {
      await invoke('/qxe/app-rules/add', { mode, layer, apps, keys, action: action || null });
      toast('规则已写入 keymap.jsonc');
      await loadAll();
      draw();
    } catch (e) {
      alertI18n('添加失败: ' + protect(e));
    }
  };
  draw();
}

/** 独立窗口（/apps 路由）：带返回按钮 */
async function renderApps() {
  app.innerHTML = `<div class="layout"><main class="layout__main" style="left:0"><div id="apps-root"></div></main></div>`;
  const root = document.getElementById('apps-root');
  // 独立窗口时 store.config 还是空的：必须先拉配置再生成下拉框，
  // 否则「层」下拉是空的（以前就是这个顺序反了）
  root.innerHTML = '<div class="cx-empty">加载中…</div>';
  await loadAll();
  root.innerHTML = appsHtml(true);
  appsWire(root, true);
}

/** 偏好设置里的标签页 */
async function renderAppsTab(main) {
  main.innerHTML = appsHtml(false);
  appsWire(main, false);
}

/* ────────────── 启动 ────────────── */

function normalizeEventLocale(value) {
  const s = String(value || '').toLowerCase();
  if (s.indexOf('zh') === 0) return 'zh-CN';
  if (s.indexOf('en') === 0) return 'en-US';
  return null;
}

function eventLocale(data) {
  if (!data || typeof data !== 'object') return null;
  const candidates = [
    data.general && data.general.locale,
    data.locale,
    data.settings && data.settings.general && data.settings.general.locale,
    data.patch && data.patch.general && data.patch.general.locale,
    data.data && data.data.general && data.data.general.locale,
    (data.key === 'general.locale' || data.path === 'general.locale') ? data.value : null,
  ];
  for (const value of candidates) {
    const locale = normalizeEventLocale(value);
    if (locale) return locale;
  }
  return null;
}

function applyEventLocale(data) {
  if (!window.CKI18n) return false;
  const next = eventLocale(data);
  if (!next || next === window.CKI18n.getLocale()) return false;
  window.CKI18n.setLocale(next, true);
  return true;
}

function isLocaleOnlyPayload(data) {
  if (!data || typeof data !== 'object') return false;
  const keys = Object.keys(data);
  if (keys.length === 1 && keys[0] === 'locale') return true;
  if (keys.length === 1 && keys[0] === 'general') {
    const general = data.general || {};
    return Object.keys(general).length === 1 && Boolean(normalizeEventLocale(general.locale));
  }
  if (keys.length === 1 && keys[0] === 'data') {
    const nested = data.data || {};
    const nestedKeys = Object.keys(nested);
    if (nestedKeys.length === 1 && nestedKeys[0] === 'locale') {
      return Boolean(normalizeEventLocale(nested.locale));
    }
    if (nestedKeys.length === 1 && nestedKeys[0] === 'general') {
      const general = nested.general || {};
      return Object.keys(general).length === 1 && Boolean(normalizeEventLocale(general.locale));
    }
  }
  if (keys.length === 1 && (keys[0] === 'settings' || keys[0] === 'patch')) {
    const nested = (data.settings || data.patch || {}).general || {};
    return Object.keys(nested).length === 1 && Boolean(normalizeEventLocale(nested.locale));
  }
  if (keys.length === 2 && keys.indexOf('key') >= 0 && keys.indexOf('value') >= 0) {
    return String(data.key) === 'general.locale';
  }
  return false;
}

async function boot() {
  // 先用本地缓存避免白屏闪烁，随后以引擎设置为准
  applyTheme(localStorage.getItem('cx-theme') || 'system');
  watchSystemTheme(() => localStorage.getItem('cx-theme') || 'system');
  invoke('/qxe/user-settings')
    .then((st) => {
      const pref = st?.general?.theme || 'system';
      if (window.CKI18n && st?.general?.locale) {
        window.CKI18n.setLocale(st.general.locale, true);
      }
      store.settings = st;
      localStorage.setItem('cx-theme', pref);
      applyTheme(pref);
    })
    .catch(() => {});
  switch (VIEW) {
    case 'preferences': return renderPreferences();
    case 'cheat-sheet': return renderCheatSheet();
    case 'clipboard': return renderClipboard();
    case 'edit-keymap': return renderEditKeymap();
    case 'command-pad': return renderCommandPad();
    case 'which-key': return renderWhichKey();
    case 'app-info': return renderAppInfo();
    case 'hud': return renderHud();
    case 'toast': return renderToast();
    case 'keyboard-map': return renderKeyboardMap();
    case 'ipc-debug': return renderIpcDebug();
    case 'apps': return renderApps();
    default: return renderPreferences();
  }
}

T.event.listen('qx-event', (e) => {
  const p = e.payload;
  if (!p) return;
  ipcEventPush(p);
  scheduleIpcPaint();
  if (p.path === '/qxf/window/action') {
    const w = p.data && p.data.window;
    const act = (p.data && p.data.action) || 'show';
    if (w && w !== VIEW) winAction(w, act === 'hide' ? 'hide' : 'show').catch(() => {});
    return;
  }
  if (p.path === '/qxf/show-window') {
    const w = p.data?.window;
    if (w && w !== VIEW) winAction(w, 'show').catch(() => {});
  }
  if (p.path === '/qxf/locale') {
    applyEventLocale(p.data);
    return;
  }
  if (p.path === '/qxf/config/reloaded' && VIEW === 'preferences') loadAll().then(() => renderTab());
  // 托盘菜单改了开关（开机自启等）→ 已打开的偏好设置页要跟着变
  if (p.path === '/qxf/user-settings/changed') {
    applyEventLocale(p.data);
    if (isLocaleOnlyPayload(p.data)) return;
    if (VIEW === 'preferences') loadAll().then(() => renderTab());
  }
  if (p.path === '/qxf/paused') {
    store.env = { ...(store.env || {}), paused: !!p.data?.paused };
    if (VIEW === 'preferences' && store.tab === 'general') renderTab();
  }
  // 剪贴板窗口开着时，新内容要立刻出现（托盘暂停/复制都会推这个事件）
  if (p.path === '/qxf/clipboard/updated' && VIEW === 'clipboard') drawClip();
  if (p.path === '/qxf/toast' && VIEW !== 'toast') {
    const msg = p.data && typeof p.data.message === 'string' ? p.data.message : '';
    if (msg) winAction('toast', 'show').catch(() => {});
  }
});

boot();
