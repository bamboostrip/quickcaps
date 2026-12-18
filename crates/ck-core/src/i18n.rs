//! 共享双语文本表：`zh-CN` 原样保留，`en-US` 按最长前缀优先替换。
//!
//! 这里只收录用户可见文案。开发者日志、注释、协议字段名不进表，避免改变日志语义。
//!
//! 翻译入口分三类：
//! - [`translate`]：静态文案，沿用最长-first 子串替换；
//! - [`translate_format`]：带 `{}` 占位符的模板，只翻译静态段，动态值原样注入；
//! - [`translate_known`]：已经拼好的错误串，只在能整体匹配已知句子/模板时翻译，
//!   避免把用户键名、层名、方案名里的中文当成待翻译文本。
//!   英文界面把中文模板换成英文；中文界面把已知英文配置错误回译成中文。
//!   `code: 中文建议` 只翻译冒号后的已知说明，保留原样的 `code:` 前缀。
use std::sync::OnceLock;

/// 原始映射表。顺序不敏感：`translations()` 会按源文本长度降序排序。
const RAW_TRANSLATIONS: &[(&str, &str)] = &[
    // 应用信息
    (
        "CapsLock 增强工具：别名修饰键、层、窗口槽位、剪贴板槽位、which-key 键序列、速查表、命令面板。",
        "CapsLock enhancement: alias modifiers, layers, window slots, clipboard slots, which-key sequences, cheat sheet, and command palette.",
    ),
    ("Tauri 2 + WebView2（Bulma/Buefy 样式）", "Tauri 2 + WebView2 (Bulma/Buefy styles)"),
    (
        "axum WebSocket · /qxe 命令 /qxb 窗口 /qxf 事件",
        "axum WebSocket · /qxe commands /qxb windows /qxf events",
    ),

    // 托盘提示与菜单
    (
        "快键 QuickCaps · CapsLock 增强（单击打开设置，右键菜单）",
        "QuickCaps · CapsLock enhancement (click to open settings, right-click for menu)",
    ),
    ("快键 QuickCaps（已暂停）· 右键菜单", "QuickCaps (Paused) · Right-click menu"),
    ("打开偏好设置", "Open Preferences"),
    ("编辑键位", "Edit Keymap"),
    ("快捷键速查表", "Shortcut Cheat Sheet"),
    ("剪贴板历史", "Clipboard History"),
    ("键盘图", "Keyboard Map"),
    ("命令面板", "Command Palette"),
    ("恢复 快键 QuickCaps", "Resume QuickCaps"),
    ("暂停 快键 QuickCaps", "Pause QuickCaps"),
    ("开机自动启动", "Start at Login"),
    ("打开配置目录", "Open Config Folder"),
    ("查看日志", "View Logs"),
    ("IPC 调试", "IPC Debug"),
    ("关于 快键 QuickCaps", "About QuickCaps"),
    ("退出 快键 QuickCaps", "Exit QuickCaps"),
    ("快键 QuickCaps 已暂停", "QuickCaps paused"),
    ("快键 QuickCaps 已恢复", "QuickCaps resumed"),
    (
        "开机自启动设置失败：注册表写入被拒绝",
        "Failed to change the start-at-login setting: registry write was denied",
    ),
    (
        "开机自启动：已开启（下次开机生效）",
        "Start at login: enabled (takes effect at next sign-in)",
    ),
    ("开机自启动：已关闭", "Start at login: disabled"),

    // 原生窗口标题
    ("快键 QuickCaps 偏好设置", "QuickCaps Preferences"),
    ("应用规则", "App Rules"),
    ("快键 QuickCaps", "QuickCaps"),

    // UI 进程错误
    (
        "尚未连接到引擎（QuickCaps.exe 是否在运行？）",
        "Not connected to the engine (is QuickCaps.exe running?)",
    ),
    ("发送失败：连接已关闭", "Send failed: connection closed"),
    ("引擎没有响应", "Engine did not respond"),
    ("请求超时", "Request timed out"),
    ("未知窗口操作 {}", "Unknown window action: {}"),
    ("未拿到引擎端口，请从托盘启动", "No engine port available; start QuickCaps from the tray"),

    // 动作反馈（dispatch.rs）：整句模板 + 原始动态值，避免翻译用户数据
    ("已复制到槽位 {}（{} 字）", "Copied to slot {} ({} characters)"),
    ("已复制到槽位 {}（{} 种格式）", "Copied to slot {} ({} formats)"),
    ("{}槽位 {} 失败：{}", "{} slot {} failed: {}"),
    ("剪切到", "Cut to"),
    ("复制到", "Copy to"),
    ("目标程序没有提供可复制的剪贴板内容", "The target app did not provide copyable clipboard content"),
    (
        "复制的选区不含可包裹的文本，已取消操作",
        "The copied selection does not contain text that can be wrapped; operation cancelled",
    ),
    ("{}；此时剪贴板已被改写，已保留当前内容", "{}; the clipboard was changed, so the current content was kept"),
    ("键序列错误: {}", "Invalid key sequence: {}"),
    ("槽位 {} 还没有内容", "Slot {} has no content"),
    ("粘贴槽位 {} 失败：{}", "Failed to paste to slot {}: {}"),
    ("绑定失败：没有前台窗口", "Binding failed: no foreground window"),
    ("未命名窗口", "Untitled window"),
    ("已把 `{}` 绑定到槽位 {}", "Bound `{}` to slot {}"),
    ("槽位 {} 还没有绑定窗口", "Slot {} has no bound window"),
    ("槽位 {} 绑定的窗口已关闭", "The window bound to slot {} was closed"),
    ("再按一次 {} 启动 {}", "Press {} again to launch {}"),
    ("已重新绑定 `{}` 到槽位 {}", "Rebound `{}` to slot {}"),
    ("进入层 {}", "Entered layer {}"),

    // IPC / 配置 / 方案错误（server.rs、features.rs、schemes.rs）
    ("请求格式错误: {}", "Invalid request format: {}"),
    ("内容为空", "Content is empty"),
    ("写入失败: {}", "Write failed: {}"),
    ("删除失败: {}", "Delete failed: {}"),
    ("keys 不能为空", "keys cannot be empty"),
    ("现有配置解析失败: {}", "Failed to parse current configuration: {}"),
    ("配置里没有 layers", "No layers in configuration"),
    ("layer.bindings 结构不支持", "Unsupported layer.bindings structure"),
    ("找不到层 {}", "Layer not found: {}"),
    ("设置格式不正确", "Invalid settings format"),
    ("剪贴板记录不存在", "Clipboard entry not found"),
    ("粘贴历史记录失败：{}", "Failed to paste history entry: {}"),
    ("layer 和 apps 不能为空", "layer and apps cannot be empty"),
    ("binding 模式需要 keys", "binding mode requires keys"),
    ("配置解析失败: {}", "Failed to parse configuration: {}"),
    ("需要 names 数组", "names must be an array"),
    ("方案 `{}` 不存在，已跳过", "Scheme `{}` does not exist; skipped"),
    ("方案 `{}` 不存在", "Scheme `{}` does not exist"),
    ("方案 `{}` 已存在", "Scheme `{}` already exists"),
    ("层 {} 不是对象", "Layer {} is not an object"),
    ("层 {} 里没有键位 {}", "Layer {} has no binding for {}"),
    (
        "方案名只能用字母/数字/-/_/.",
        "Scheme name may contain only letters, digits, '-', '_' or '.'",
    ),
    ("`default` 是内置方案，换一个名字", "`default` is built in; choose another name"),
    ("内置方案不能删除", "Built-in scheme cannot be deleted"),
    ("我的层", "My Layer"),

    // 剪贴板事务与历史错误：只用整句模板，动态值交给 `{}` 原样注入。
    ("读取期间剪贴板持续变化", "Clipboard kept changing while reading"),
    ("还原后无法复核系统剪贴板：{}", "Could not verify the system clipboard after restore: {}"),
    (
        "操作已完成，但还原系统剪贴板失败：{}",
        "Operation completed, but restoring the system clipboard failed: {}",
    ),
    (
        "{}；另外还原系统剪贴板失败：{}",
        "{}; additionally, restoring the system clipboard failed: {}",
    ),
    (
        "复制取消：剪贴板被另一个程序（pid {}）改写，已保留它的内容",
        "Copy cancelled: clipboard was changed by another app (pid {}) and its content was kept",
    ),
    ("等待复制结果超时（{}ms）", "Timed out waiting for copy result ({}ms)"),
    ("读取图片历史失败：{}", "Failed to read image history: {}"),
    ("图片历史转换为剪贴板 DIB 失败", "Failed to convert image history to clipboard DIB"),
    ("文件历史里没有有效路径", "No valid path in file history"),
    ("历史文本为空", "History text is empty"),
    ("这个槽位/历史不含可用的 Unicode 文本", "This slot/history entry has no usable Unicode text"),
    ("没有可粘贴的剪贴板内容", "No clipboard content available to paste"),
    (
        "把槽位内容临时写入系统剪贴板失败：{}",
        "Failed to temporarily write slot content to the system clipboard: {}",
    ),
    (
        "当前系统剪贴板含无法完整还原的格式（{}），为避免丢失原内容已取消本次操作",
        "The current clipboard contains formats that cannot be fully restored ({}); cancelled to avoid losing the original content",
    ),
    (
        "系统剪贴板连续 {} 次在还原后被改写（当前 {} 种格式，期望 {} 种）",
        "System clipboard was changed {} times after restore (current {} formats, expected {} formats)",
    ),
    (
        "还原后系统剪贴板又被改写（{} 种格式，目标 {} 种），第 {} 次重新还原",
        "Clipboard was changed again after restore ({} formats, target {} formats); restore attempt {}",
    ),
    (
        "系统剪贴板被其他程序持续改写，重写 {} 次后仍与操作前不一致（当前 {} 种格式，期望 {} 种）",
        "Clipboard was repeatedly changed by another app; after {} rewrites it still differs from before (current {} formats, expected {} formats)",
    ),
    ("还原后剪贴板被其他程序整体替换", "Clipboard was entirely replaced by another app after restore"),
    ("系统剪贴板被其他程序整体替换", "Clipboard was entirely replaced by another app"),
    ("保留新内容不再重写", "keeping the new content without rewriting"),
    ("保留新内容", "keeping the new content"),
    ("读取复制结果失败，重试: {}", "Failed to read copy result, retrying: {}"),
    (
        "事务结束时无法读取剪贴板，按第三方改写处理: {}",
        "Could not read clipboard at transaction end; treating as third-party change: {}",
    ),

    // Win32 层错误：同样以整句模板识别，pid / 格式号 / 字节数保持原样。
    ("OpenClipboard 失败（Win32 {}）", "OpenClipboard failed (Win32 {})"),
    ("EmptyClipboard 失败（Win32 {}）", "EmptyClipboard failed (Win32 {})"),
    (
        "GetClipboardData 失败（格式 {}，Win32 {}），标记为不可还原",
        "GetClipboardData failed (format {}, Win32 {}); marked as unrestorable",
    ),
    ("标记剪贴板格式 {} 为不可还原", "marked clipboard format {} as unrestorable"),
    (
        "剪贴板格式 {} 大小 {} 为 0 或超过快照上限，标记为不可还原",
        "Clipboard format {} size {} is zero or exceeds the snapshot limit; marked as unrestorable",
    ),
    ("注册剪贴板格式 {} 失败", "Registering clipboard format {} failed"),
    ("格式 {} 大小非法（{} 字节）", "Format {} has invalid size ({} bytes)"),
    ("格式 {} 解析后的 ID 为 0", "Format {} resolved to ID 0"),
    ("格式 {} 是句柄类型，不能直接写回", "Format {} is a handle type and cannot be written back"),
    ("GlobalAlloc 失败（格式 {}，{} 字节）", "GlobalAlloc failed (format {}, {} bytes)"),
    ("GlobalLock 失败（格式 {}）", "GlobalLock failed (format {})"),
    ("SetClipboardData 失败（格式 {}，Win32 {}）", "SetClipboardData failed (format {}, Win32 {})"),

    // ck-core 配置解析 / keys DSL：整体句子和模板，动态值不参与子串替换
    ("JSON 解析失败: {}", "JSON parse failed: {}"),
    ("未知的 activation 类型 `{}`，按 manual 处理", "Unknown activation type `{}`; treating as manual"),
    ("未知的 on_miss `{}`，按 pass_to_os 处理", "Unknown on_miss value `{}`; treating as pass_to_os"),
    ("`bindings` 必须是对象", "`bindings` must be an object"),
    ("没有可用的层，已载入内置默认方案", "No usable layers; loaded the built-in default scheme"),
    ("多余的字符: `{}`", "Extra characters: `{}`"),
    ("空键序列", "empty key sequence"),
    ("括号未闭合", "Unclosed parentheses"),
    ("无法解析的位置: {}", "Unparseable position: {}"),
    ("重复次数非法: `{}`", "Invalid repeat count: `{}`"),
    ("重复次数需在 1..=100 之间: `{}`", "Repeat count must be between 1 and 100: `{}`"),
    ("重复次数需在 1..=100 之间", "Repeat count must be between 1 and 100"),
    ("`*` 后应为数字", "A number is expected after `*`"),
    ("重复次数非法", "Invalid repeat count"),
    ("键名为空: `{}`", "Empty key name: `{}`"),
    ("键名为空", "empty key name"),
    ("一个组合里只能有一个主键: `{}`", "Only one main key is allowed in a combo: `{}`"),
    ("只能有一个主键", "only one main key is allowed"),
    ("未知键名 `{}`（在 `{}` 中）", "Unknown key name `{}` (in `{}`)"),
    ("未知键名", "unknown key name"),
    ("缺少主键: `{}`", "Missing main key: `{}`"),
    ("`>` 前缀块必须是对象", "A `>` prefix block must be an object"),
    ("文件为空，使用内置方案", "File is empty; using the built-in scheme"),
    ("配置错误，继续使用上一份可用配置", "Configuration error; continuing with the last valid configuration."),
    ("配置文件为空，使用内置方案", "Configuration file is empty; using the built-in scheme."),
    (
        "Windows 用 `win`，macOS 用 `cmd`/`super`",
        "Use `win` on Windows and `cmd`/`super` on macOS",
    ),
    ("组合键用 `shift-<key>` 写法", "Write key combos as `shift-<key>`"),
    ("用 `ctrl` 表示 Control", "Use `ctrl` for Control"),
    ("用 `alt` 或 `opt`", "Use `alt` or `opt`"),
    ("检查 `delete` / `backspace` 拼写", "Check the spelling of `delete` / `backspace`"),
    ("用 `grave` 或 `backtick` 表示反引号", "Use `grave` or `backtick` for a backtick"),
    ("用 `backslash` 表示反斜杠", "Use `backslash` for a backslash"),
    ("键名必须小写", "Key names must be lowercase"),
    (
        "这是普通键，不能当修饰键；先到 custom_modifiers 定义",
        "This is a normal key and cannot be a modifier; define it in custom_modifiers first",
    ),
    ("用建议的写法代替当前键名", "Use the suggested spelling instead of the current key name"),
    (
        "检查拼写，或在 custom_modifiers 定义新键",
        "Check the spelling or define a new key in custom_modifiers",
    ),
    ("用 ctrl/shift/alt/win，或自定义修饰键", "Use ctrl/shift/alt/win or a custom modifier"),
    (
        "组合末尾缺少键名；字面 `-` 请写 `minus`",
        "Missing key name at the end of the combo; write a literal `-` as `minus`",
    ),
    ("键位不能为空", "A key binding cannot be empty"),

    // 通用标点：仅作用于显式传入的静态文案，不影响开发者日志
    ("：", ": "),
    ("，", ", "),
    ("；", "; "),
    ("（", " ("),
    ("）", ")"),
    ("、", ", "),
    ("。", "."),
];

/// ck-core 的 config.rs / keys.rs 直接在共享层拼好英文错误串；
/// 中文界面在 IPC 边界用这张反向表把已知错误回译成中文，动态值仍走 `{}`。
const RAW_REVERSE_TRANSLATIONS: &[(&str, &str)] = &[
    ("Config must be an object", "配置根节点必须是对象"),
    (
        "Duplicate key `{}` at {}:{}; later value overrides earlier one.",
        "重复键 `{}`（位于 {}:{}），后一个值覆盖前一个值。",
    ),
    (
        "Unsupported config version `{}`. Expected major version `{}`.",
        "不支持配置版本 `{}`：主版本应为 `{}`。",
    ),
    (
        "Config version `{}` minor differs from `{}`.",
        "配置版本 `{}` 的次版本与 `{}` 不一致。",
    ),
    (
        "`{}` is both a binding and a prefix of sequence `{}` (a key may be a leaf OR a sequence prefix, not both)",
        "`{}` 同时是绑定和序列 `{}` 的前缀（同一个键只能是终点或序列前缀，不能两者都是）",
    ),
    (
        "a directive ({}) cannot terminate a multi-key sequence",
        "指令 ({}) 不能作为多键序列的终点",
    ),
    (
        "custom_modifiers key `{}` shadows a built-in OS modifier; OS modifiers are handled by hardware flags, so this declaration will have no effect.",
        "custom_modifiers 的键 `{}` 遮蔽了内置系统修饰键；系统修饰键由硬件标志处理，因此该声明不会生效。",
    ),
    (
        "custom_modifier `{}` tap cannot use temporal bindings (mod_tap / tap_hold / long_press); only single actions are allowed.",
        "custom_modifier `{}` 的 tap 不能使用时序绑定（mod_tap / tap_hold / long_press）；只允许单个动作。",
    ),
    (
        "base layer cannot use `block` as on_miss; it would swallow all keys",
        "基础层不能把 `block` 用作 on_miss；它会吞掉所有按键。",
    ),
    (
        "Action `{}` at `{}` has been replaced with `noop`. To opt into experimental actions, set `\"experimental_actions\": true` at the top of your config.",
        "动作 `{}` 位于 `{}`，已被替换为 `noop`。要启用实验性动作，请在配置顶层设置 `\"experimental_actions\": true`。",
    ),
    ("invalid key sequence in `{}`: {}", "键序列 `{}` 无效：{}"),
    (
        "Action `{}` at `{}` has been replaced with `noop`.",
        "动作 `{}` 位于 `{}`，已被替换为 `noop`。",
    ),
    ("nested parentheses are not supported", "不支持嵌套括号"),
];

static TRANSLATIONS: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
static REVERSE_TRANSLATIONS: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();

/// 排序后的表：源文本越长越先替换，保证格式化文案里的动态值不被拆坏。
fn translations() -> &'static Vec<(&'static str, &'static str)> {
    TRANSLATIONS.get_or_init(|| {
        let mut entries = RAW_TRANSLATIONS.to_vec();
        entries.sort_by_key(|a| std::cmp::Reverse(a.0.chars().count()));
        entries
    })
}

/// 反向表也按源文本长度排序，保证 `invalid key sequence ...` 先于更短的模板命中。
fn reverse_translations() -> &'static Vec<(&'static str, &'static str)> {
    REVERSE_TRANSLATIONS.get_or_init(|| {
        let mut entries = RAW_REVERSE_TRANSLATIONS.to_vec();
        entries.sort_by_key(|a| std::cmp::Reverse(a.0.chars().count()));
        entries
    })
}

/// 除 `zh` 开头外一律视为英文；UI 只持久化 `zh-CN` / `en-US`，这里保持宽松。
pub fn is_english(locale: &str) -> bool {
    !locale.trim().to_ascii_lowercase().starts_with("zh")
}

/// 把任意 locale 规范成 UI 使用的两种取值。
pub fn normalize(locale: &str) -> &'static str {
    if is_english(locale) { "en-US" } else { "zh-CN" }
}

/// 翻译静态用户可见文案；中文原样返回，英文按最长-first 子串表替换。
///
/// 只在没有动态值时使用；带用户数据的文案请用 [`translate_format`] 或 [`translate_known`]。
pub fn translate(locale: &str, source: &str) -> String {
    if !is_english(locale) {
        return source.to_string();
    }
    let mut out = source.to_string();
    for (from, to) in translations() {
        if out.contains(from) {
            out = out.replace(from, to);
        }
    }
    out
}

/// 整句精确翻译；找不到完全匹配时原样返回，绝不做子串替换。
pub fn translate_exact(locale: &str, source: &str) -> String {
    let translated = if is_english(locale) {
        exact_translation(source)
    } else {
        reverse_exact_translation(source)
    };
    translated.unwrap_or(source).to_string()
}

/// 翻译带 `{}` 占位符的模板，动态值在翻译之后原样注入。
///
/// 模板本身若有整句条目，先整句翻译；否则逐段翻译静态文本。
pub fn translate_format(locale: &str, template: &str, values: &[&str]) -> String {
    let translated = if is_english(locale) {
        exact_translation(template)
            .map(str::to_string)
            .unwrap_or_else(|| translate(locale, template))
    } else {
        template.to_string()
    };
    fill_placeholders(&translated, values)
}

/// 翻译已经拼好的错误串：只有整体命中已知句子或已知 `{}` 模板时才翻译。
///
/// 用于 keys.rs / config.rs 这类无法在报错点拿到 locale 的共享层错误，
/// 防止把用户键名、层名、方案名中的中文当成待翻译文本。
pub fn translate_known(locale: &str, source: &str) -> String {
    if !is_english(locale) {
        if let Some(translated) = translate_known_in(source, reverse_translations(), locale) {
            return translated;
        }
        return source.to_string();
    }
    if let Some(translated) = code_suggestion_translation(source) {
        return translated;
    }
    if let Some(translated) = translate_known_in(source, translations(), locale) {
        return translated;
    }
    source.to_string()
}

/// `code: 中文说明` 形式：只翻译已知的说明部分，`code:` 前缀逐字保留。
fn code_suggestion_translation(source: &str) -> Option<String> {
    let (code, description) = source.split_once(": ")?;
    if code.is_empty()
        || !code.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/' | ' ')
        })
    {
        return None;
    }
    let translated = exact_translation(description)?;
    Some(format!("{code}: {translated}"))
}

/// 在给定方向的表里做整句 / 整模板匹配；捕获值递归走同一 locale，确保嵌套错误也完整翻译。
fn translate_known_in(
    source: &str,
    table: &[(&'static str, &'static str)],
    locale: &str,
) -> Option<String> {
    if let Some((_, to)) = table.iter().find(|(from, _)| *from == source) {
        return Some((*to).to_string());
    }
    for (from, to) in table {
        if from.contains("{}") {
            if let Some(values) = capture_placeholders(from, source) {
                let translated: Vec<String> =
                    values.iter().map(|value| translate_known(locale, value)).collect();
                let refs: Vec<&str> = translated.iter().map(String::as_str).collect();
                return Some(fill_placeholders(to, &refs));
            }
        }
    }
    None
}

fn exact_translation(source: &str) -> Option<&'static str> {
    translations()
        .iter()
        .find(|(from, _)| *from == source)
        .map(|(_, to)| *to)
}

fn reverse_exact_translation(source: &str) -> Option<&'static str> {
    reverse_translations()
        .iter()
        .find(|(from, _)| *from == source)
        .map(|(_, to)| *to)
}

/// 按模板中的 `{}` 顺序填入值；值里的 `{}` 不会再被解析。
fn fill_placeholders(template: &str, values: &[&str]) -> String {
    let mut parts = template.split("{}");
    let mut out = parts.next().unwrap_or_default().to_string();
    let mut values = values.iter();
    for part in parts {
        match values.next() {
            Some(value) => out.push_str(value),
            None => out.push_str("{}"),
        }
        out.push_str(part);
    }
    out
}

/// 把 `source` 与含 `{}` 的已知模板整体匹配，返回各占位符捕获到的原始片段。
fn capture_placeholders<'a>(template: &str, source: &'a str) -> Option<Vec<&'a str>> {
    let parts: Vec<&str> = template.split("{}").collect();
    if parts.len() < 2 {
        return None;
    }
    // 动态值若吞掉当前或后续静态段，说明切分点有歧义；宁可不翻译，也不能截断用户数据。
    let dynamic_separators: Vec<&str> =
        parts[1..].iter().copied().filter(|part| !part.is_empty()).collect();
    let prefix = parts[0];
    let rest = source.strip_prefix(prefix)?;
    let mut values = Vec::with_capacity(parts.len() - 1);
    let mut cursor = rest;
    for (i, part) in parts[1..].iter().enumerate() {
        if i + 1 == parts.len() - 1 {
            let value = cursor.strip_suffix(part)?;
            // 末尾模板段为空时，任何静态段出现在最后一个值里都会让切分点二义。
            // 末尾模板段非空时，只需排除值里再次出现该段，避免 strip_suffix 吞掉它。
            let boundaries: &[&str] = if part.is_empty() {
                &dynamic_separators
            } else {
                std::slice::from_ref(part)
            };
            if boundaries.iter().any(|separator| value.contains(separator)) {
                return None;
            }
            values.push(value);
            return Some(values);
        }
        let pos = cursor.find(part)?;
        let value = &cursor[..pos];
        if parts[i + 1..]
            .iter()
            .any(|separator| !separator.is_empty() && value.contains(separator))
        {
            return None;
        }
        values.push(value);
        cursor = &cursor[pos + part.len()..];
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_locale() {
        assert_eq!(normalize("zh-CN"), "zh-CN");
        assert_eq!(normalize("zh_TW"), "zh-CN");
        assert_eq!(normalize("en-US"), "en-US");
        assert_eq!(normalize("fr-FR"), "en-US");
    }

    #[test]
    fn translated_formatted_strings_keep_dynamic_values() {
        assert_eq!(
            translate_known("en-US", "已复制到槽位 1（5 字）"),
            "Copied to slot 1 (5 characters)"
        );
        assert_eq!(
            translate_known("en-US", "找不到层 nav"),
            "Layer not found: nav"
        );
        assert_eq!(
            translate("en-US", "剪贴板历史"),
            "Clipboard History"
        );
        assert_eq!(translate("zh-CN", "剪贴板历史"), "剪贴板历史");
    }

    #[test]
    fn translation_tables_have_matching_placeholder_counts() {
        for (source, target) in
            RAW_TRANSLATIONS.iter().chain(RAW_REVERSE_TRANSLATIONS.iter())
        {
            assert_eq!(
                source.matches("{}").count(),
                target.matches("{}").count(),
                "placeholder count differs: {source:?} -> {target:?}"
            );
        }
    }

    #[test]
    fn translated_clipboard_suffix_keeps_placeholder() {
        let detail = translate_known("en-US", "等待复制结果超时（100ms）");
        assert_eq!(
            translate_format(
                "en-US",
                "{}；此时剪贴板已被改写，已保留当前内容",
                &[&detail],
            ),
            "Timed out waiting for copy result (100ms); the clipboard was changed, so the current content was kept"
        );
    }

    #[test]
    fn translate_format_preserves_chinese_dynamic_values() {
        assert_eq!(
            translate_format("en-US", "未知窗口操作 {}", &["中文操作"]),
            "Unknown window action: 中文操作"
        );
        assert_eq!(
            translate_format("en-US", "已复制到槽位 {}（{} 字）", &["中文槽", "5"]),
            "Copied to slot 中文槽 (5 characters)"
        );
        assert_eq!(
            translate_format("en-US", "找不到层 {}", &["中文层"]),
            "Layer not found: 中文层"
        );
        assert_eq!(
            translate_format("zh-CN", "未知窗口操作 {}", &["close"]),
            "未知窗口操作 close"
        );
    }

    #[test]
    fn scheme_name_hint_matches_actual_validation_characters() {
        let zh = "方案名只能用字母/数字/-/_/.";
        let en = translate("en-US", zh);
        assert_eq!(en, "Scheme name may contain only letters, digits, '-', '_' or '.'");
        for allowed in ['-', '_', '.'] {
            assert!(zh.contains(allowed), "missing {allowed:?} in {zh:?}");
            assert!(en.contains(&format!("'{allowed}'")), "missing {allowed:?} in {en:?}");
        }
        assert!(zh.contains("字母"));
        assert!(zh.contains("数字"));
        assert!(en.contains("letters"));
        assert!(en.contains("digits"));
    }

    #[test]
    fn translate_exact_uses_the_table_without_substring_matching() {
        assert_eq!(translate_exact("en-US", "括号未闭合"), "Unclosed parentheses");
        assert_eq!(translate_exact("en-US", "括号未闭合 额外"), "括号未闭合 额外");
        assert_eq!(
            translate_exact("zh-CN", "Config must be an object"),
            "配置根节点必须是对象"
        );
        assert_eq!(translate_exact("zh-CN", "括号未闭合"), "括号未闭合");
    }

    #[test]
    fn clipboard_and_win32_messages_translate_as_whole_templates() {
        assert_eq!(
            translate_known("en-US", "OpenClipboard 失败（Win32 5）"),
            "OpenClipboard failed (Win32 5)"
        );
        assert_eq!(
            translate_known("en-US", "EmptyClipboard 失败（Win32 5）"),
            "EmptyClipboard failed (Win32 5)"
        );
        assert_eq!(
            translate_known("en-US", "GlobalAlloc 失败（格式 2，128 字节）"),
            "GlobalAlloc failed (format 2, 128 bytes)"
        );
        assert_eq!(
            translate_known("en-US", "SetClipboardData 失败（格式 2，Win32 5）"),
            "SetClipboardData failed (format 2, Win32 5)"
        );
        assert_eq!(
            translate_known(
                "en-US",
                "系统剪贴板连续 5 次在还原后被改写（当前 3 种格式，期望 2 种）"
            ),
            "System clipboard was changed 5 times after restore (current 3 formats, expected 2 formats)"
        );
        assert_eq!(
            translate_known(
                "en-US",
                "系统剪贴板被其他程序持续改写，重写 2 次后仍与操作前不一致（当前 4 种格式，期望 3 种）"
            ),
            "Clipboard was repeatedly changed by another app; after 2 rewrites it still differs from before (current 4 formats, expected 3 formats)"
        );
        assert_eq!(
            translate_known("en-US", "等待复制结果超时（100ms）"),
            "Timed out waiting for copy result (100ms)"
        );
        assert_eq!(
            translate_known(
                "en-US",
                "复制取消：剪贴板被另一个程序（pid 42）改写，已保留它的内容"
            ),
            "Copy cancelled: clipboard was changed by another app (pid 42) and its content was kept"
        );
        assert_eq!(
            translate_known(
                "en-US",
                "操作已完成，但还原系统剪贴板失败：OpenClipboard 失败（Win32 5）"
            ),
            "Operation completed, but restoring the system clipboard failed: OpenClipboard failed (Win32 5)"
        );
        assert_eq!(
            translate_known(
                "en-US",
                "格式 1 大小非法（0 字节）；另外还原系统剪贴板失败：OpenClipboard 失败（Win32 5）"
            ),
            "Format 1 has invalid size (0 bytes); additionally, restoring the system clipboard failed: OpenClipboard failed (Win32 5)"
        );
    }

    #[test]
    fn copy_failure_templates_read_naturally_in_english() {
        assert_eq!(
            translate_known("en-US", "剪切到槽位 1 失败：boom"),
            "Cut to slot 1 failed: boom"
        );
        assert_eq!(
            translate_known("en-US", "复制到槽位 2 失败：boom"),
            "Copy to slot 2 failed: boom"
        );
        let verb = translate("en-US", "剪切到");
        assert_eq!(
            translate_format("en-US", "{}槽位 {} 失败：{}", &[&verb, "1", "boom"]),
            "Cut to slot 1 failed: boom"
        );
    }

    #[test]
    fn code_prefixed_suggestions_translate_only_the_description() {
        assert_eq!(
            translate_known(
                "en-US",
                "use_super_or_cmd / use_super_or_win: Windows 用 `win`，macOS 用 `cmd`/`super`"
            ),
            "use_super_or_cmd / use_super_or_win: Use `win` on Windows and `cmd`/`super` on macOS"
        );
        assert_eq!(
            translate_known(
                "en-US",
                "key_not_modifier: 这是普通键，不能当修饰键；先到 custom_modifiers 定义"
            ),
            "key_not_modifier: This is a normal key and cannot be a modifier; define it in custom_modifiers first"
        );
        assert_eq!(
            translate_known("en-US", "custom_code: 用户自定义说明"),
            "custom_code: 用户自定义说明"
        );
        assert_eq!(
            translate_known(
                "zh-CN",
                "key_not_modifier: 这是普通键，不能当修饰键；先到 custom_modifiers 定义"
            ),
            "key_not_modifier: 这是普通键，不能当修饰键；先到 custom_modifiers 定义"
        );
    }

    #[test]
    fn english_config_and_key_errors_translate_back_to_chinese() {
        assert_eq!(
            translate_known("zh-CN", "Config must be an object"),
            "配置根节点必须是对象"
        );
        assert_eq!(
            translate_known(
                "zh-CN",
                "Duplicate key `foo` at layers[0]:3; later value overrides earlier one."
            ),
            "重复键 `foo`（位于 layers[0]:3），后一个值覆盖前一个值。"
        );
        assert_eq!(
            translate_known(
                "zh-CN",
                "invalid key sequence in `cmd-x`: nested parentheses are not supported"
            ),
            "键序列 `cmd-x` 无效：不支持嵌套括号"
        );
        assert_eq!(
            translate_known(
                "zh-CN",
                "Action `down` at `layers.base.bindings` has been replaced with `noop`."
            ),
            "动作 `down` 位于 `layers.base.bindings`，已被替换为 `noop`。"
        );
        assert_eq!(
            translate_known(
                "zh-CN",
                "Unsupported config version `2.0`. Expected major version `1`."
            ),
            "不支持配置版本 `2.0`：主版本应为 `1`。"
        );
        assert_eq!(
            translate_known(
                "zh-CN",
                "Config version `1.1` minor differs from `1.0`."
            ),
            "配置版本 `1.1` 的次版本与 `1.0` 不一致。"
        );
        assert_eq!(
            translate_known(
                "zh-CN",
                "`cx-j` is both a binding and a prefix of sequence `cx-j-k` (a key may be a leaf OR a sequence prefix, not both)"
            ),
            "`cx-j` 同时是绑定和序列 `cx-j-k` 的前缀（同一个键只能是终点或序列前缀，不能两者都是）"
        );
        assert_eq!(
            translate_known("zh-CN", "a directive (down) cannot terminate a multi-key sequence"),
            "指令 (down) 不能作为多键序列的终点"
        );
        assert_eq!(
            translate_known(
                "zh-CN",
                "custom_modifiers key `shift` shadows a built-in OS modifier; OS modifiers are handled by hardware flags, so this declaration will have no effect."
            ),
            "custom_modifiers 的键 `shift` 遮蔽了内置系统修饰键；系统修饰键由硬件标志处理，因此该声明不会生效。"
        );
        assert_eq!(
            translate_known(
                "zh-CN",
                "custom_modifier `cx` tap cannot use temporal bindings (mod_tap / tap_hold / long_press); only single actions are allowed."
            ),
            "custom_modifier `cx` 的 tap 不能使用时序绑定（mod_tap / tap_hold / long_press）；只允许单个动作。"
        );
        assert_eq!(
            translate_known(
                "zh-CN",
                "base layer cannot use `block` as on_miss; it would swallow all keys"
            ),
            "基础层不能把 `block` 用作 on_miss；它会吞掉所有按键。"
        );
        assert_eq!(
            translate_known(
                "zh-CN",
                "Action `down` at `layers[0]` has been replaced with `noop`. To opt into experimental actions, set `\"experimental_actions\": true` at the top of your config."
            ),
            "动作 `down` 位于 `layers[0]`，已被替换为 `noop`。要启用实验性动作，请在配置顶层设置 `\"experimental_actions\": true`。"
        );
        // source-locale behavior: an English source stays English in en-US.
        assert_eq!(
            translate_known("en-US", "Config must be an object"),
            "Config must be an object"
        );
    }

    #[test]
    fn ambiguous_placeholders_fall_back_to_the_original_source() {
        let repeated_suffix = "未知的 activation 类型 `foo`，按 manual 处理`，按 manual 处理";
        assert_eq!(translate_known("en-US", repeated_suffix), repeated_suffix);
        let repeated_separator =
            "格式 1 大小非法（0 字节）；另外还原系统剪贴板失败：boom；另外还原系统剪贴板失败：tail";
        assert_eq!(translate_known("en-US", repeated_separator), repeated_separator);
    }

    #[test]
    fn dsl_errors_translate_as_whole_sentences() {
        assert_eq!(
            translate_known("en-US", "括号未闭合"),
            "Unclosed parentheses"
        );
        assert_eq!(
            translate_known("en-US", "多余的字符: `中文`"),
            "Extra characters: `中文`"
        );
        assert_eq!(
            translate_known("en-US", "无法解析的位置: 3"),
            "Unparseable position: 3"
        );
        assert_eq!(
            translate_known("en-US", "重复次数需在 1..=100 之间: `中文*2`"),
            "Repeat count must be between 1 and 100: `中文*2`"
        );
        assert_eq!(
            translate_known("en-US", "键名为空: `中文-`"),
            "Empty key name: `中文-`"
        );
        assert_eq!(
            translate_known("en-US", "一个组合里只能有一个主键: `中文-a`"),
            "Only one main key is allowed in a combo: `中文-a`"
        );
        assert_eq!(
            translate_known("en-US", "未知键名 `括号`（在 `中文` 中）"),
            "Unknown key name `括号` (in `中文`)"
        );
        assert_eq!(
            translate_known("en-US", "缺少主键: `中文`"),
            "Missing main key: `中文`"
        );
        assert_eq!(
            translate_known("en-US", "用户键名 失败"),
            "用户键名 失败"
        );
    }

    #[test]
    fn config_errors_only_translate_known_whole_messages() {
        assert_eq!(
            translate_known("en-US", "JSON 解析失败: 中文路径"),
            "JSON parse failed: 中文路径"
        );
        assert_eq!(
            translate_known("en-US", "未知的 activation 类型 `中文`，按 manual 处理"),
            "Unknown activation type `中文`; treating as manual"
        );
        assert_eq!(
            translate_known("en-US", "用户键名 不存在"),
            "用户键名 不存在"
        );
    }
}
