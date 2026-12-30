//! 偏好设置的补充文案表：`ck_core::i18n` 只收了托盘 / 菜单那一部分，设置页各标签的文案
//! （通用 / 关于 / 方案……）原本在旧版 `web/i18n.js` 的 `window.CKI18n` 里。ck-core 不在本阶段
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
    ("松开别名修饰键时隐藏速查表", "Hide the cheat sheet when the alias modifier key is released"),
    ("速查表常驻", "Keep Cheat Sheet Open"),
    ("开启后不会自动收起", "When enabled, it will not auto-hide"),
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
}
