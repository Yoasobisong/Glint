//! Literal interface labels only; providers, paths, commands and arbitrary user text stay intact.
use std::{borrow::Cow, collections::BTreeMap, sync::OnceLock};

/// Only the suffix appended by monitor discovery is interface text; the device name is literal.
pub fn display_name<'a>(text: &'a str, locale: &str) -> Cow<'a, str> {
    if locale == "en-US" && let Some(name) = text.strip_suffix(" · 主显示器") {
        return Cow::Owned(format!("{name} · primary"));
    }
    Cow::Borrowed(text)
}

pub fn label<'a>(text: &'a str, locale: &str) -> Cow<'a, str> {
    if locale != "en-US" { return Cow::Borrowed(text); }
    static LABELS: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    let labels = LABELS.get_or_init(|| serde_json::from_str(include_str!("../assets/labels.en.json")).unwrap_or_default());
    if let Some(value) = labels.get(text) { return Cow::Borrowed(value); }
    for (zh, en) in [
        ("未删除主题：", "Theme not deleted: "), ("重命名失败：", "Rename failed: "),
        ("保存主题失败：", "Theme save failed: "), ("未覆盖主题：", "Theme not overwritten: "),
        ("未导入：", "Import failed: "), ("导出失败：", "Export failed: "),
        ("无法打开输入框：", "Cannot open input field: "), ("无法恢复自启动设置：", "Cannot reset startup setting: "),
        ("无法设置自启动：", "Cannot change startup setting: "), ("设置未保存：", "Settings not saved: "),
        ("请先修正主题文件：", "Fix the theme file first: "),
    ] {
        if let Some(detail) = text.strip_prefix(zh) { return Cow::Owned(format!("{en}{}", label(detail, locale))); }
    }
    if let Some(n) = text.strip_prefix("配置 ").and_then(|n| n.parse::<u64>().ok()) { return Cow::Owned(format!("Profile {n}")); }
    if let Some(n) = text.strip_prefix("颜色 ").and_then(|n| n.parse::<u64>().ok()) { return Cow::Owned(format!("Color {n}")); }
    if let Some(n) = text.strip_prefix("展开/收起第 ").and_then(|s|s.strip_suffix(" 个页面")) {
        return Cow::Owned(format!("Open/close page {n}"));
    }
    if let Some(title) = text.strip_suffix(" · 主显示器") { return Cow::Owned(format!("{title} · primary")); }
    if let Some(title) = text.strip_suffix("（未连接）") { return Cow::Owned(format!("{title} (disconnected)")); }
    if let Some(keys) = text.strip_suffix(" + 方向键") { return Cow::Owned(format!("{keys} + arrows")); }
    Cow::Borrowed(text)
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn basics_switch_language_without_touching_paths_or_commands() {
        assert_eq!(label("控制台","en-US"),"Control Center");
        assert_eq!(label("收起外观","en-US"),"Collapsed view");
        assert_eq!(label("配置 3","en-US"),"Profile 3");
        assert_eq!(label("Ctrl + Alt + G","en-US"),"Ctrl + Alt + G");
        assert_eq!(label("D:\\work\\control.txt","en-US"),"D:\\work\\control.txt");
        assert_eq!(label("控制台","zh-CN"),"控制台");
    }
    #[test] fn dialog_and_error_labels_keep_user_paths_intact() {
        assert_eq!(label("Glint 设置","en-US"),"Glint Settings");
        assert_eq!(label("确认删除","en-US"),"Confirm deletion");
        assert_eq!(label("未导入：D:\\控制台\\theme.json","en-US"),"Import failed: D:\\控制台\\theme.json");
        assert_eq!(label("控制台（未连接）","en-US"),"控制台 (disconnected)");
        assert_eq!(label("Ctrl + Alt + 方向键","en-US"),"Ctrl + Alt + arrows");
        assert_eq!(display_name("控制台","en-US"),"控制台");
        assert_eq!(display_name("控制台 · 主显示器","en-US"),"控制台 · primary");
    }
}
