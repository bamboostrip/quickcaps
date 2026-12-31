//! 偏好设置的补充文案表：`ck_core::i18n` 只收了托盘 / 菜单那一部分，设置页各标签的文案
//! （通用 / 关于 / 方案……）原本在旧版 web 界面 i18n.js 的 `window.CKI18n` 里。ck-core 不在本阶段
//! 的改动范围内，所以这里把旧版 DICT 中设置页用到的条目原样搬过来，算法同 ck-core：
//! 英文时按**最长源串优先**做子串替换，中文原样返回。
//!
//! 翻译顺序（三步，避免两张表互相拆坏）：
//! 1. [`ck_core::i18n::translate_exact`]：整句命中托盘 / 菜单的长句（「打开偏好设置」「退出 快键 QuickCaps」），不做子串替换；
//! 2. 本表最长优先子串替换（设置页的词，含「设置」「关于」这类短词）；
//! 3. [`ck_core::i18n::translate`] 处理残留（它有「（」→「 (」这种标点级条目，放最后才不会拆坏本表的长句）。
//! 带动态值的文案走 [`tr_format`]：只翻译模板的静态段，动态值（方案名、路径、错误串）原样注入。

/// 中文源串 → 英文。顺序不敏感：`table()` 会按源串长度降序排。
const RAW: &[(&str, &str)] = &[
    ("快键 QuickCaps", "QuickCaps"),
    // 侧栏 / 壳
    ("加载中…", "Loading…"),
    ("设置", "Settings"),
    ("状态", "Status"),
    ("通用", "General"),
    ("键位", "Keys"),
    ("方案", "Schemes"),
    ("高级", "Advanced"),
    ("应用规则", "App Rules"),
    ("关于", "About"),
    ("引擎已连接", "Engine Connected"),
    ("未连接", "Not Connected"),
    ("读取失败", "Load failed"),
    ("重试", "Retry"),
    ("（下一阶段实现）", "(coming in a later phase)"),
    // 通用
    ("外观", "Appearance"),
    ("主题", "Theme"),
    ("跟随系统会随 Windows 的浅色/深色设置自动切换", "Follows the Windows light/dark setting automatically"),
    ("跟随系统", "System"),
    ("浅色", "Light"),
    ("深色", "Dark"),
    ("语言", "Language"),
    ("中文", "Chinese"),
    ("界面语言会同步到所有窗口", "The interface language is synced to all windows"),
    ("启动", "Startup"),
    ("开机自动启动", "Start at Login"),
    ("写入 HKCU\\...\\Run，随 Windows 启动", "Writes HKCU\\...\\Run to start with Windows"),
    ("窗口关闭时直接重开程序", "Reopen App When Window Closes"),
    ("开启后直接重开；关闭时需要连按两次", "When enabled, reopen directly; when disabled, press twice to close"),
    ("快捷键行为", "Shortcut Behavior"),
    ("速查表随 CapsLock 收起", "Hide Cheat Sheet with CapsLock"),
    ("按住类绑定打开速查表时，松开别名修饰键隐藏（直接快捷键不自动收起）", "Hide a cheat sheet opened by a hold binding when the alias modifier key is released (direct shortcuts stay open)"),
    ("速查表常驻", "Keep Cheat Sheet Open"),
    ("开启后不会自动收起", "When enabled, it will not auto-hide"),
    ("未绑定", "Unbound"),
    ("剪贴板", "Clipboard"),
    ("历史条数上限", "History Limit"),
    ("超出后自动丢弃最旧的记录", "Oldest entries are discarded automatically when the limit is reached"),
    ("缩略图尺寸", "Thumbnail Size"),
    ("图片历史的缩略图最大宽高", "Maximum thumbnail width and height for image history"),
    ("宽", "W"),
    ("高", "H"),
    ("保存", "Save"),
    ("运行状态", "Runtime Status"),
    ("引擎端口", "Engine Port"),
    ("数据目录", "Data Directory"),
    ("配置文件", "Config File"),
    ("已运行 ", "Uptime "),
    (" 秒 · 键位 ", "s · Keymap "),
    (" 层 / ", " layers / "),
    (" 条绑定", " bindings"),
    (" 个问题", " issues"),
    (" 层", " layers"),
    (" 条", " entries"),
    (" 条 / ", " bindings / "),
    ("已暂停", "Paused"),
    ("已启用", "Enabled"),
    ("暂停切换失败: ", "Toggle pause failed: "),
    ("剪贴板设置已保存", "Clipboard settings saved"),
    ("保存失败: ", "Save failed: "),
    ("请输入有效的非负整数", "Enter a valid non-negative integer"),
    ("语言切换失败: ", "Language switch failed: "),
    // 关于
    ("CapsLock 增强工具：别名修饰键、层、窗口槽位、剪贴板槽位、which-key 键序列、速查表、命令面板、多方案切换。", "CapsLock enhancement tool: alias modifier keys, layers, window slots, clipboard slots, which-key sequences, cheat sheet, command pad, and multi-scheme switching."),
    ("引擎", "Engine"),
    ("界面", "UI"),
    ("NSH（Native Shell）纯 Rust", "NSH (Native Shell) pure Rust"),
    ("axum WebSocket（origin + token）", "axum WebSocket (origin + token)"),
    ("打开速查表", "Open Cheat Sheet"),
    ("切换明/暗主题", "Toggle Light/Dark Theme"),
    ("主题：", "Theme: "),
    // 方案
    ("读取方案列表失败", "Failed to read scheme list"),
    ("键位方案", "Keymap Schemes"),
    ("当前生效", "Currently Active"),
    ("勾选即切换，多个方案会合并", "Check to switch; multiple schemes are merged"),
    ("内置", "Built-in"),
    ("有效", "Valid"),
    ("合并规则：层按 ", "Merge rules: layers are "),
    (" 覆盖或追加；", " overridden or appended; "),
    (" 与", " and"),
    (" 逐键覆盖（后面的方案优先）。", " overridden key by key (later schemes take precedence)."),
    ("新建方案", "New Scheme"),
    ("名称", "Name"),
    ("例如 vim、idea、游戏宏", "e.g. vim, idea, game macro"),
    ("只能是字母/数字/-/_，会生成 ", "Only letters, digits, - and _ are allowed; generates "),
    ("模板", "Template"),
    ("复制当前默认方案", "Copy Current Default Scheme"),
    ("空白方案（一个示例层）", "Blank Scheme (One Example Layer)"),
    ("创建", "Create"),
    ("打开方案目录", "Open Scheme Directory"),
    ("生效方案：", "Active Schemes: "),
    ("切换失败: ", "Switch failed: "),
    ("至少要有一个生效方案", "At least one scheme must be active"),
    ("删除方案 ", "Delete scheme "),
    ("？（文件会一起删掉）", "? (The file will be deleted too)"),
    ("删除失败: ", "Delete failed: "),
    ("请填名称", "Enter a name"),
    ("方案已创建，勾选即可生效", "Scheme created; check it to activate"),
    ("创建失败: ", "Create failed: "),
    ("删除", "Delete"),
    // 对话框按钮
    ("确定", "OK"),
    ("取消", "Cancel"),
// 键位（英文对照同旧版 i18n.js）
    ("保存并生效", "Save & Apply"),
    ("重新读取", "Reload"),
    ("恢复默认方案", "Restore Default Scheme"),
    ("用系统编辑器打开", "Open in System Editor"),
    ("配置文件夹", "Config Folder"),
    ("配置有效", "Config Valid"),
    ("当前生效的键位", "Current Effective Keymap"),
    (
        "配置已写盘但热重载失败，仍在使用上一份可用配置：\n",
        "Config saved to disk but hot reload failed; still using the last valid config:\n",
    ),
    ("未知错误", "Unknown Error"),
    ("键位已保存并热重载", "Keymap saved and hot-reloaded"),
    (
        "恢复内置默认方案？当前配置会备份为 keymap.jsonc.bak",
        "Restore the built-in default scheme? Current config will be backed up as keymap.jsonc.bak",
    ),
    ("动作", "Action"),
    ("未保存", "Unsaved"),
    (
        "引擎重新加载了配置；编辑框里有未保存的修改，已为你保留。",
        "The engine reloaded the config; your unsaved edits in the editor were kept.",
    ),
    ("恢复失败: ", "Restore failed: "),
    // 动作说明（旧版 ACTION_LABELS / describeAction 的连接词）
    ("快捷键速查表", "Cheat Sheet"),
    ("关于 快键 QuickCaps", "About QuickCaps"),
    ("无动作（吞键）", "No Action (Swallow Key)"),
    ("切换 CapsLock", "Toggle CapsLock"),
    ("发送按键 ", "Send Keys "),
    ("发送按键", "Send Keys"),
    ("输入文本", "Type Text"),
    ("复制到槽位", "Copy to Slot"),
    ("剪切到槽位", "Cut to Slot"),
    ("粘贴槽位", "Paste Slot"),
    ("无格式粘贴槽位", "Paste Unformatted Slot"),
    ("绑定当前窗口", "Bind Current Window"),
    ("激活窗口", "Activate Window"),
    ("进入层", "Enter Layer"),
    ("切换层", "Toggle Layer"),
    ("替换层", "Swap Layer"),
    ("退出当前层", "Exit Current Layer"),
    ("运行命令", "Run Command"),
    ("包裹选区", "Wrap Selection"),
    ("动作序列", "Action Sequence"),
    ("无动作", "No Action"),
    ("继续", "Continue"),
    ("吞掉按键", "Swallow Key"),
    ("透传给系统", "Pass Through to OS"),
    ("（无）", "(None)"),
    ("轻按 ", "Tap "),
    ("短按 ", "Short Press "),
    ("按住 ", "Hold "),
    ("长按 ", "Long Press "),
    ("双击 ", "Double Tap "),
    (" 步）", " steps)"),
    // 高级
    ("序列与时间参数", "Sequence & Timing"),
    ("键序列超时 (ms)", "Key Sequence Timeout (ms)"),
    ("which-key 等待下一段按键的上限", "Upper limit for which-key waiting for the next key"),
    ("别名轻按阈值 (ms)", "Alias Tap Threshold (ms)"),
    ("小于该时长算“轻按 caps”", "Durations below this are treated as a \"caps tap\""),
    ("启用实验性动作", "Enable Experimental Actions"),
    ("对应设置项 experimental_actions", "Corresponds to the experimental_actions setting"),
    ("保存到配置文件", "Save to Config File"),
    ("调试", "Debug"),
    ("打开 IPC 调试", "Open IPC Debug"),
    ("查看引擎日志", "View Engine Log"),
    ("清空剪贴板历史", "Clear Clipboard History"),
    ("高级参数已保存", "Advanced settings saved"),
    ("剪贴板历史已清空", "Clipboard history cleared"),
    ("（空）", "(Empty)"),
    ("退出 快键 QuickCaps 引擎？", "Exit the QuickCaps engine?"),
    ("清空失败: ", "Clear failed: "),
    ("读取日志失败: ", "Failed to read the log: "),
    ("IPC：", "IPC: "),
    (" · 路由 ", " · Routes "),
    (" 命令、", " commands, "),
    (" 窗口、", " windows, "),
    (
        " 事件。托盘右键菜单里也有「IPC 调试」。",
        " events. The tray right-click menu also has \"IPC Debug\".",
    ),
    // 应用规则
    ("写进 keymap.jsonc：层用 ", "Write in keymap.jsonc: layers use "),
    ("，条目用 ", "; bindings use "),
    ("新增规则", "Add Rule"),
    ("作用对象", "Applies To"),
    ("整层：匹配应用时自动激活该层", "Entire layer: auto-activate the layer when the app matches"),
    ("单个键位：只在匹配应用里换动作", "Single binding: change the action only in matching apps"),
    ("应用", "Apps"),
    ("可执行文件名或窗口标题片段，逗号分隔", "Executable name or window title fragment, comma-separated"),
    ("例如 cx-a", "e.g. cx-a"),
    ("例如 ctrl-left 或 clipboard_paste", "e.g. ctrl-left or clipboard_paste"),
    ("添加规则", "Add Rule"),
    ("还没有规则", "No rules yet"),
    ("比如：让 ", "For example: make "),
    (" 自动进入某个层，", " automatically enter a layer, "),
    (" 或让 ", " or make "),
    (" 在终端里改成 ", " in the terminal change to "),
    ("类型", "Type"),
    ("整层自动激活", "Auto-activate Entire Layer"),
    ("整层", "Entire Layer"),
    ("匹配时自动激活该层", "Auto-activate this layer when matched"),
    ("规则已删除", "Rule deleted"),
    ("请填写应用", "Enter an app"),
    ("键位模式下需要填键位", "Keys are required in binding mode"),
    ("规则已写入 keymap.jsonc", "Rule written to keymap.jsonc"),
    ("添加失败: ", "Add failed: "),
    ("层级", "Layer"),
    ("读取应用规则失败", "Failed to read app rules"),
    // 速查表窗口
    ("搜索键位 / 动作 / 层…", "Search keys / actions / layers…"),
    ("{} / {} 条", "{} / {} entries"),
    ("{} 条", "{} entries"),
    ("当前版本未提供速查表。请通过 keymap 编辑器查看你当前的快捷键配置。", "The cheat sheet is unavailable in this version. Check your current shortcut configuration in the keymap editor."),
    ("默认层", "Default Layer"),
    ("没有匹配的快捷键", "No matching shortcuts"),
    // 剪贴板历史窗口
    ("剪贴板历史", "Clipboard History"),
    ("还没有历史记录", "No history yet"),
    ("复制一段文字或一张图片试试", "Copy some text or an image to try it"),
    ("最近", "Newest"),
    ("（图片）", "(Image)"),
    ("清空", "Clear"),
    // 键盘图窗口
    ("键盘图（基础层）", "Keyboard Map (Base Layer)"),
    ("高亮 = 基础层已绑定（悬停看动作）", "Highlighted = bound on the base layer (hover to see the action)"),
    // 应用规则独立窗口
    ("返回偏好设置", "Back to Preferences"),
    // 命令面板窗口
    ("命令面板", "Command Pad"),
    ("搜索键位 / 动作…", "Search keys / actions…"),
    ("没有匹配的命令", "No matching commands"),
    // 编辑键位窗口
    ("1. 录制按键", "1. Record Keys"),
    (
        "点开始后按下组合键，下面会显示可以写进 keymap.jsonc 的键名。",
        "After you start recording, press a chord; key names you can write into keymap.jsonc appear below.",
    ),
    ("点击开始录制", "Click Start Recording"),
    ("开始录制", "Start Recording"),
    ("停止", "Stop"),
    ("2. 写入层", "2. Write to Layer"),
    ("目标层", "Target Layer"),
    ("或键序列", "Or Key Sequence"),
    ("例如 ctrl-a / down*5", "e.g. ctrl-a / down*5"),
    ("写入 keymap.jsonc", "Write to keymap.jsonc"),
    ("请先录制按键", "Record keys first"),
    ("已写入 ", "Wrote to "),
    ("写入失败: ", "Write failed: "),
    // IPC 调试窗口
    ("IPC 调试", "IPC Debug"),
    ("全部流水", "All Traffic"),
    ("只看界面进程", "UI Process Only"),
    ("只看引擎", "Engine Only"),
    ("刷新", "Refresh"),
    ("跟随：开", "Follow: On"),
    ("跟随：关", "Follow: Off"),
    ("跟随", "Follow"),
    ("复制 JSON", "Copy JSON"),
    ("请求流水", "Request Log"),
    ("事件推送", "Event Push"),
    ("手动发送", "Send Manually"),
    ("直接调引擎 /qxe 路由", "Call engine /qxe routes directly"),
    ("JSON 请求体，可留空", "JSON request body, may be empty"),
    ("发送结果", "Send Result"),
    ("发送", "Send"),
    ("格式化", "Format"),
    ("回显最后一条", "Load Last Request"),
    ("详情", "Details"),
    ("点上面任意一行也可以看", "Click any row above to inspect it"),
    ("（还没发过请求）", "(No request sent yet)"),
    (
        "还没有请求。左侧窗口发出任意操作就会出现在这里。",
        "No requests yet. Any action from another window will appear here.",
    ),
    ("界面 ", "UI "),
    (" 条 · 引擎 ", " entries · Engine "),
    ("存活 ", "Alive "),
    (" 次请求", " requests"),
    ("没有活动会话（引擎没连上？）", "No active sessions (engine not connected?)"),
    (
        "还没有事件推送。改配置、按键、切层都会触发 /qxf/*。",
        "No event pushes yet. Config changes, key presses, and layer switches trigger /qxf/*.",
    ),
    ("路径: ", "Path: "),
    ("耗时: ", "Duration: "),
    ("请求:\n", "Request:\n"),
    ("响应", "Response"),
    ("错误", "Error"),
    ("来源: ", "Source: "),
    ("状态: ", "Status: "),
    ("流水已复制", "Log copied"),
    ("复制失败: ", "Copy failed: "),
    ("JSON 不合法: ", "Invalid JSON: "),
    ("还没有请求", "No requests yet"),
    ("先填一个路由", "Enter a route first"),
    ("请求体不是合法 JSON:\n", "Invalid JSON request body:\n"),
    // 离线横幅：从界面拉起引擎
    ("启动引擎", "Start Engine"),
    ("正在连接引擎…", "Connecting to the engine…"),
    (
        "引擎已在运行，但界面连不上（检查数据目录或端口是否一致）",
        "The engine is running but the UI cannot connect (check that the data directory and port match)",
    ),
    (
        "找不到 QuickCaps.exe（可用环境变量 CK_ENGINE_PATH 指定）",
        "QuickCaps.exe not found (set the CK_ENGINE_PATH environment variable)",
    ),
    ("启动引擎失败: ", "Failed to start the engine: "),
    ("；为避免启动第二个引擎，已取消", "; cancelled to avoid starting a second engine"),
    ("tasklist 调用失败: ", "tasklist failed: "),
];

fn table() -> &'static Vec<(&'static str, &'static str)> {
    static TABLE: once_cell::sync::OnceCell<Vec<(&'static str, &'static str)>> = once_cell::sync::OnceCell::new();
    TABLE.get_or_init(|| {
        let mut entries = RAW.to_vec();
        entries.sort_by_key(|a| std::cmp::Reverse(a.0.chars().count()));
        entries
    })
}

/// 翻译静态文案（当前语言）：ck-core 整句 → 本表最长优先 → ck-core 子串残留。
pub fn translate(source: &str) -> String {
    translate_in(crate::locale::current(), source)
}

/// [`translate`] 的显式语言版本（测试用）。
pub fn translate_in(locale: &str, source: &str) -> String {
    if !ck_core::i18n::is_english(locale) {
        return source.to_owned();
    }
    let exact = ck_core::i18n::translate_exact(locale, source);
    if exact != source {
        return exact;
    }
    let mut out = source.to_owned();
    for (from, to) in table() {
        if out.contains(from) {
            out = out.replace(from, to);
        }
    }
    ck_core::i18n::translate(locale, &out)
}

/// 模板里的 `{}` 按顺序换成 `values`；占位符不够时多余的值忽略，值不够时多余的 `{}` 原样留着。
pub fn fill(template: &str, values: &[&str]) -> String {
    let mut out = template;
    let mut result = String::new();
    for value in values {
        match out.split_once("{}") {
            Some((head, tail)) => {
                result.push_str(head);
                result.push_str(value);
                out = tail;
            }
            None => break,
        }
    }
    result.push_str(out);
    result
}

/// 带动态值的文案：只翻译模板的静态段，动态值（方案名、路径、错误串）原样注入。
pub fn tr_format(template: &str, values: &[&str]) -> String {
    fill(&translate(template), values)
}

/// 同 [`translate`]，但随语言信号重绘（给组件用：读取会订阅）。
pub fn tr(source: &'static str) -> impl Fn() -> String {
    move || {
        crate::locale::signal().get();
        translate(source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zh_is_untouched_and_en_uses_longest_first() {
        assert_eq!(translate_in("zh-CN", "通用"), "通用");
        assert_eq!(translate_in("en-US", "通用"), "General");
        assert_eq!(translate_in("en-US", "应用规则"), "App Rules");
        // 长条目先替换，短条目（快键 QuickCaps / 主题）不会把长句拆坏
        assert_eq!(translate_in("en-US", "跟随系统会随 Windows 的浅色/深色设置自动切换"), "Follows the Windows light/dark setting automatically");
        assert_eq!(translate_in("en-US", "速查表随 CapsLock 收起"), "Hide Cheat Sheet with CapsLock");
        assert_eq!(translate_in("en-US", "切换明/暗主题"), "Toggle Light/Dark Theme");
        assert_eq!(translate_in("en-US", "快键 QuickCaps"), "QuickCaps");
        assert_eq!(translate_in("en-US", "2 层"), "2 layers");
        assert_eq!(translate_in("en-US", "2 层 / 3 条绑定"), "2 layers / 3 bindings");
        assert_eq!(translate_in("en-US", "3 个问题"), "3 issues");
    }

    #[test]
    fn core_table_covers_what_this_table_lacks() {
        // 本表没有、ck-core 有的（托盘 / 菜单）也能走通
        assert_eq!(translate_in("en-US", "打开偏好设置"), "Open Preferences");
        assert_eq!(translate_in("en-US", "退出 快键 QuickCaps"), "Exit QuickCaps", "ck-core 整句先于本表的「快键 QuickCaps」");
        // 本表的长句含 ck-core 会拆的标点：本表先于 ck-core 子串
        assert_eq!(
            translate_in("en-US", "删除方案 vim？（文件会一起删掉）"),
            "Delete scheme vim? (The file will be deleted too)"
        );
    }

    #[test]
    fn placeholders_fill_in_order_and_tolerate_mismatch() {
        assert_eq!(fill("生效方案：{} + {}", &["a", "b"]), "生效方案：a + b");
        assert_eq!(fill("没有占位 {}", &["x"]), "没有占位 x");
        assert_eq!(fill("多给了 {}", &["x", "y"]), "多给了 x", "多余的值忽略");
        assert_eq!(fill("不够 {} {}", &["x"]), "不够 x {}");
        assert_eq!(
            tr_format("删除方案 {}？（文件会一起删掉）", &["vim"]),
            fill(&translate("删除方案 {}？（文件会一起删掉）"), &["vim"]),
        );
        assert_eq!(
            fill(&translate_in("en-US", "删除方案 {}？（文件会一起删掉）"), &["vim"]),
            "Delete scheme vim? (The file will be deleted too)"
        );
    }

    #[test]
    fn reference_window_texts_translate() {
        assert_eq!(translate_in("en-US", "搜索键位 / 动作 / 层…"), "Search keys / actions / layers…");
        assert_eq!(translate_in("en-US", "键盘图（基础层）"), "Keyboard Map (Base Layer)");
        assert_eq!(translate_in("en-US", "高亮 = 基础层已绑定（悬停看动作）"), "Highlighted = bound on the base layer (hover to see the action)");
        assert_eq!(translate_in("en-US", "返回偏好设置"), "Back to Preferences");
        assert_eq!(translate_in("en-US", "（图片）"), "(Image)");
        // 带占位符的计数：长模板先于短的，更长的既有条目（清空剪贴板历史）不被「清空」拆坏
        assert_eq!(fill(&translate_in("en-US", "{} / {} 条"), &["1", "3"]), "1 / 3 entries");
        assert_eq!(fill(&translate_in("en-US", "{} 条"), &["0"]), "0 entries");
        assert_eq!(translate_in("en-US", "清空"), "Clear");
        assert_eq!(translate_in("en-US", "清空失败: "), "Clear failed: ");
        assert_eq!(translate_in("zh-CN", "{} 条"), "{} 条");
    }
}
