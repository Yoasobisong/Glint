//! Complete Basics navigation and controls; the optical renderer is deliberately unchanged.
use super::*;
use glint_core::{AppRule, ClockColorMode, ClockStyle, CollapsedPref, CompactPart,
    HotkeyBinding, HotkeyKind, PanelThemeDocument, ScreenEdge};
use glint_core::basic_settings::{ANIMATION_DURATION, CLOSE_DELAY, OPEN_DELAY, PANEL_SCALE, TRANSPARENCY};
use glint_core::theme_settings::{THEME_APP_KEYS, THEME_COLOR_KEYS, THEME_EFFECTS};
use std::collections::HashSet;

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(super) enum Flag { FontSettings, AlwaysTop, ForceTop, BehindWindows, Avoid, Capture,
    PassThrough, PassThroughPanel, PassThroughKeyboard, Clock24, ThemeSystem,
    QuickSearchEnabled, QuickSearchHidden }
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(super) enum Choice { Language, Font, Maximized, Borderless, Exclusive, Occupied, Grip,
    Edge, Anchor, ClockStyle, ClockColor, ExpandPosition, DisplayMode, DisplayProfile(usize),
    RuleBehavior(usize,u8), ProfileRuleProfile(usize), ProfileRuleTrigger(usize), RuleDisplay(usize,usize), DayBegin, NightBegin,
    ProfileActions(usize), AppPicker(AppTarget) }
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(super) enum AppTarget { Avoid, WindowRule, ProfileRule }
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(super) enum Number { Transparency, LineThickness, PageWidth(PageKind), PageHeight(PageKind), ThemeEffect(usize) }
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(super) enum ColorTarget { Theme(usize), App(usize), Seed(u8), Clock, Gradient(usize), Wave, MusicLyric, Device(usize,DeviceColor),
    Monitor(glint_core::MonitorRole), MonitorWarning, MonitorCritical, UsageAppTheme(u64), UsageAppOffPeak(u64), Agent(glint_core::AgentProvider), Assistant }
impl ColorTarget {
    pub fn is_theme(self)->bool {matches!(self,Self::Theme(_)|Self::App(_)|Self::Seed(_))}
    pub fn supports_alpha(self)->bool {self.is_theme()}
    fn valid(self,cfg:&GlintConfig)->bool {match self {
        Self::Theme(i)=>i<THEME_COLOR_KEYS.len()||i==37,Self::App(i)=>i<THEME_APP_KEYS.len(),Self::Seed(i)=>i<3,
        Self::Gradient(i)=>i<cfg.basic.clock_gradient.len(),Self::Device(i,_)=>i<cfg.device_prefs.len(),
        Self::UsageAppTheme(id)|Self::UsageAppOffPeak(id)=>cfg.usage_settings.entry(id).is_some(),_=>true}}
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(super) enum Action {
    Toggle(Flag), Choose(Choice,usize), SetNumber(Number,i32), TogglePart(CompactPart),
    ExpandPage(PageKind), ExpandPart(CompactPart), ResetCollapsedSize, QuickSize(PageKind,usize),
    Raise, Exit, AgentDemo(u8), RebuildQuickSearch, SetQuickSearchLimit(u8), EditHotkey(HotkeyKind), ClearHotkey(HotkeyKind), EditColor(ColorTarget),
    ColorHex(ColorTarget), PickColor(ColorTarget,u32), CommitPicker(ColorTarget), UndoColor(ColorTarget), UndoEffect(usize),
    GradientPreset(usize), ToggleAdvanced, ToggleReadability, UndoTheme, SaveTheme,
    ImportTheme, ExportTheme, ChooseOwnTheme(usize), RemoveTheme(usize), OverwriteTheme, RenameTheme(usize),
    OpenThemeFile, OpenThemeSource, OpenThemeFolder, ReloadThemes,
    AddApp(bool), RemoveApp(bool,usize), ToggleAvoidApp(usize), ToggleRules,
    ChooseRunningApp(AppTarget,usize), BrowseApp(AppTarget), ManualApp(AppTarget),
    NewProfile(bool), ActivateProfile(usize), RenameProfile(usize), CopyProfile(usize), RemoveProfile(usize),
    DisplayShown(usize), RemoveDisplay(usize), AddProfileRule, RemoveProfileRule(usize), ToggleProfileRule(usize), ExpandRule(u64),
}

#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum EditTarget { Number(SliderId), Hotkey(HotkeyKind), Color(ColorTarget),
    ProfileName(usize), ThemeName(Option<usize>), AddApp(bool), AddProfileRule, Usage(super::usage::UsageEditTarget) }
pub(super) struct Edit { pub target:EditTarget,pub text:String,pub rect:RectF,pub select_all:bool,
    pub limits:Option<SliderHit>,pub held_modifiers:u32 }
pub(super) struct UiState {
    pub music_sources:Vec<glint_core::music::MediaSource>,
    pub monitor_gpus:Vec<(String,String)>,
    pub monitor_drives:Vec<String>,pub monitor_open:HashSet<glint_core::CompactMonitorItem>,
    // An override is used only by offscreen previews; the live window checks Windows.
    pub monitor_frame_access:Option<String>,
    pub open_pages:HashSet<PageKind>,pub open_parts:HashSet<CompactPart>,pub advanced:bool,pub readability_open:bool,
    pub show_rules:bool,pub font_names:Vec<String>,pub displays:Vec<crate::dpi::DisplayInfo>,
    pub edit:Option<Edit>,pub status:String,pub popup_scroll:usize,pub theme_draft:Option<PanelThemeDocument>,
    pub hotkey_problems:std::collections::BTreeMap<usize,String>,
    pub open_rules:HashSet<u64>,
    pub theme_errors:Vec<String>,
    pub theme_drafts:std::collections::BTreeMap<String,PanelThemeDocument>,
    pub bring_edit_into_view:bool,
    pub apps:Vec<crate::screen_policy::AppIdentity>,
    pub reference_display:Option<String>,
    pub usage:super::usage::UsageSettingsUi,
    pub color_picker:Option<super::hsv_picker::HsvPickerState>,
    pub agent_demo:u8,
}
impl Default for UiState {
    fn default()->Self { Self {music_sources:Vec::new(),monitor_gpus:Vec::new(),monitor_drives:Vec::new(),monitor_open:HashSet::new(),monitor_frame_access:None,open_pages:HashSet::new(),open_parts:HashSet::new(),advanced:false,readability_open:false,
        show_rules:false,font_names:vec![String::new()],displays:Vec::new(),edit:None,status:String::new(),
        popup_scroll:0,theme_draft:None,hotkey_problems:Default::default(),open_rules:Default::default(),theme_errors:Vec::new(),
        theme_drafts:Default::default(),bring_edit_into_view:false,apps:Vec::new(),reference_display:None,
        usage:super::usage::UsageSettingsUi::default(),color_picker:None,agent_demo:0} }
}
impl UiState {
    pub fn live(owner:HWND)->Self {
        let displays=crate::dpi::enumerate_displays();let m=crate::dpi::primary_monitor_geometry(Some(owner));
        let reference_display=displays.iter().find(|d|d.geometry.monitor_left==m.monitor_left&&d.geometry.monitor_top==m.monitor_top).map(|d|d.id.clone());
        // Player discovery belongs to AudioBackend's MTA worker. Waiting for SMTC
        // async operations here blocks the STA window thread (including both settings
        // entry points). The owner supplies its current snapshot immediately after
        // opening and continues to refresh it through update_music_sources.
        Self {monitor_gpus:crate::monitor::gpu_choices(),monitor_drives:crate::monitor::drive_choices(),displays,reference_display,..Default::default()}
    }
    pub fn display_geometry(&self)->crate::dpi::MonitorGeometry {
        self.displays.iter().find(|d|Some(&d.id)==self.reference_display.as_ref()).or_else(||self.displays.iter().find(|d|d.primary)).or(self.displays.first()).map(|d|d.geometry)
            .unwrap_or(crate::dpi::MonitorGeometry {work_left:0,work_top:0,work_right:1920,work_bottom:1080,
                monitor_left:0,monitor_top:0,monitor_right:1920,monitor_bottom:1080,dpi:96,scale:1.0})
    }
    pub fn theme(&self,cfg:&GlintConfig)->PanelThemeDocument {
        self.theme_draft.clone().unwrap_or_else(||cfg.current_theme_document())
    }
    pub fn switch_theme(&mut self,cfg:&mut GlintConfig,id:&str)->bool {
        let old=cfg.current_theme_document().id;
        if let Some(draft)=self.theme_draft.take(){self.theme_drafts.insert(old.clone(),draft);}
        if !cfg.choose_theme_id(id){self.theme_draft=self.theme_drafts.remove(&old);return false;}
        self.theme_draft=self.theme_drafts.remove(id);true
    }
}

fn toggle(title:&str,on:bool,flag:Flag)->GroupRow<'_> {
    GroupRow::toggle(title,"",on,SettingAction::Basic(Action::Toggle(flag)))
}
fn choice<'a>(title:&'a str,label:&'a str,id:Choice)->GroupRow<'a> {
    GroupRow::choice(title,label,ChoiceId::Basic(id),180.0)
}
pub(super) fn numeric<'a>(title:&'a str,val:f32,min:f32,max:f32,step:f32,unit:&'a str,id:Number)->GroupRow<'a> {
    GroupRow::slider(title,"",val,min,max,step,unit,SliderId::Basic(id))
}
fn button<'a>(title:&'a str,label:&'a str,action:Action)->GroupRow<'a> {
    GroupRow::button(title,"",label,SettingAction::Basic(action),false)
}

pub(super) fn choice_options(id:Choice,cfg:&GlintConfig,ui:&UiState)->Vec<(String,SettingAction)> {
    if let Choice::ProfileActions(index)=id {
        let mut options=vec![("重命名".into(),SettingAction::Basic(Action::RenameProfile(index)))];
        if cfg.basic.profiles.len()<20{options.push(("复制".into(),SettingAction::Basic(Action::CopyProfile(index))));}
        if cfg.basic.profiles.get(index).is_some_and(|p|Some(p.id)!=cfg.basic.current_profile){options.push(("删除".into(),SettingAction::Basic(Action::RemoveProfile(index))));}return options;
    }
    if let Choice::AppPicker(target)=id {
        let mut options:Vec<_>=ui.apps.iter().enumerate().map(|(i,app)|(app.name.clone(),SettingAction::Basic(Action::ChooseRunningApp(target,i)))).collect();
        options.push(("浏览应用程序…".into(),SettingAction::Basic(Action::BrowseApp(target))));
        options.push(("手动输入名称或路径…".into(),SettingAction::Basic(Action::ManualApp(target))));return options;
    }
    let labels:Vec<String>=match id {
        Choice::Language=>vec!["简体中文".into(),"English".into()],
        Choice::Font=>ui.font_names.iter().map(|n|if n.is_empty(){"默认".into()}else{n.clone()}).collect(),
        Choice::Maximized|Choice::Borderless|Choice::Exclusive|Choice::Occupied=>["保持原有样式","显示为指示条","隐藏"].into_iter().map(String::from).collect(),
        Choice::Grip=>["切换自适应宽度","移动位置","不显示把手"].into_iter().map(String::from).collect(),
        Choice::Edge=>["顶部","底部","左侧","右侧"].into_iter().map(String::from).collect(),
        Choice::Anchor=>["屏幕边缘","任务栏边缘"].into_iter().map(String::from).collect(),
        Choice::ClockStyle=>ClockStyle::ALL.into_iter().map(|s|s.label().into()).collect(),
        Choice::ClockColor=>["纯白","琥珀","青蓝","粉红","青柠","自定义","渐变","跟随封面"].into_iter().map(String::from).collect(),
        Choice::ExpandPosition=>["正中间","跟随鼠标"].into_iter().map(String::from).collect(),
        Choice::DisplayMode=>["主显示器","选择显示器"].into_iter().map(String::from).collect(),
        Choice::DisplayProfile(_)=>std::iter::once("跟随使用中的配置".into())
            .chain(cfg.basic.profiles.iter().map(|p|p.name.clone())).chain(std::iter::once("不显示面板".into())).collect(),
        Choice::RuleBehavior(_,_)=>["跟随通用规则","保持原有样式","显示为指示条","隐藏"].into_iter().map(String::from).collect(),
        Choice::ProfileRuleProfile(_)=>std::iter::once("不切换配置".into()).chain(cfg.basic.profiles.iter().map(|p|p.name.clone())).collect(),
        Choice::ProfileRuleTrigger(_)=>["在前台时","正在运行时"].into_iter().map(String::from).collect(),
        Choice::RuleDisplay(_,_)=>std::iter::once("跟随显示器设置".into()).chain(std::iter::once("跟随使用中的配置".into()))
            .chain(cfg.basic.profiles.iter().map(|p|p.name.clone())).chain(std::iter::once("不显示面板".into())).collect(),
        Choice::DayBegin|Choice::NightBegin=>daylight_times(id,cfg,ui).into_iter().map(glint_core::theme_resolver::time_label).collect(),
        Choice::ProfileActions(_)|Choice::AppPicker(_)=>unreachable!(),
    };
    labels.into_iter().enumerate().map(|(i,label)|(label,SettingAction::Basic(Action::Choose(id,i)))).collect()
}
fn choice_label(id:Choice,cfg:&GlintConfig,ui:&UiState)->String {
    let index=match id {
        Choice::Language=>usize::from(cfg.language=="en-US"),Choice::Font=>return if cfg.ui_font.is_empty(){"默认".into()}else{cfg.ui_font.clone()},
        Choice::Maximized=>cfg.on_maximized as usize,Choice::Borderless=>cfg.on_borderless_fs as usize,
        Choice::Exclusive=>cfg.on_exclusive_fs as usize,Choice::Occupied=>cfg.on_overlap as usize,
        Choice::Grip=>cfg.double_click_grip as usize,Choice::Edge=>cfg.collapsed_pref().edge as usize,
        Choice::Anchor=>usize::from(cfg.dock_taskbar_edge),Choice::ClockStyle=>cfg.basic.clock_style as usize,
        Choice::ClockColor=>cfg.basic.clock_color_mode as usize,Choice::ExpandPosition=>cfg.expand_pos_mode as usize,
        Choice::DisplayMode=>usize::from(!cfg.basic.display_primary),
        Choice::DisplayProfile(index)=>{
            let Some(display)=ui.displays.get(index) else{return "跟随使用中的配置".into();};
            let pref=cfg.basic.displays.iter().find(|p|p.id==display.id);
            if pref.is_none_or(|p|!p.shown){cfg.basic.profiles.len()+1}else{pref.and_then(|p|p.profile_id)
                .and_then(|id|cfg.basic.profiles.iter().position(|p|p.id==id)).map_or(0,|i|i+1)}
        },
        Choice::RuleBehavior(i,kind)=>cfg.basic.fullscreen_rules.get(i).and_then(|r|match kind{0=>r.maximized,1=>r.borderless,_=>r.exclusive}).map_or(0,|v|v as usize+1),
        Choice::ProfileRuleProfile(i)=>cfg.basic.profile_rules.get(i).and_then(|r|cfg.basic.profiles.iter().position(|p|p.id==r.profile_id)).map_or(0,|i|i+1),
        Choice::ProfileRuleTrigger(i)=>cfg.basic.profile_rules.get(i).map_or(0,|r|usize::from(r.while_running)),
        Choice::RuleDisplay(i,j)=>{
            let pref=ui.displays.get(j).and_then(|d|cfg.basic.profile_rules.get(i)?.displays.iter().find(|p|p.id==d.id));
            pref.map_or(0,|d|if d.hidden{cfg.basic.profiles.len()+2}else{d.profile_id.and_then(|id|cfg.basic.profiles.iter().position(|p|p.id==id)).map_or(1,|i|i+2)})
        },
        Choice::DayBegin|Choice::NightBegin=>{
            let doc=ui.theme(cfg);let (day,night)=doc.daylight_hours(&cfg.theme_daylight_setting());
            let value=if id==Choice::DayBegin{day}else{night};daylight_times(id,cfg,ui).iter().position(|m|*m==value).unwrap_or(0)
        },
        Choice::ProfileActions(_)|Choice::AppPicker(_)=>return String::new(),
    };
    choice_options(id,cfg,ui).get(index).map(|v|v.0.clone()).unwrap_or_else(||"跟随通用规则".into())
}
fn daylight_times(id:Choice,cfg:&GlintConfig,ui:&UiState)->Vec<u16> {
    let doc=ui.theme(cfg);let (day,night)=doc.daylight_hours(&cfg.theme_daylight_setting());
    let value=if id==Choice::DayBegin{day}else{night};let mut times:Vec<_>=(0..48).map(|i|i*30).collect();
    if !times.contains(&value){times.push(value);times.sort_unstable();}times
}
pub(super) fn chosen_choice_index(id:Choice,cfg:&GlintConfig,ui:&UiState)->usize {
    let label=choice_label(id,cfg,ui);
    choice_options(id,cfg,ui).iter().position(|(text,_)|*text==label).unwrap_or(0)
}
pub(super) fn choice_is_literal(id:Choice,cfg:&GlintConfig,ui:&UiState,index:usize)->bool {
    match id {Choice::Language=>true,Choice::Font=>index>0,Choice::AppPicker(_)=>index<ui.apps.len(),
        Choice::DisplayProfile(_)|Choice::ProfileRuleProfile(_)=>(1..=cfg.basic.profiles.len()).contains(&index),
        Choice::RuleDisplay(..)=>(2..cfg.basic.profiles.len()+2).contains(&index),_=>false}
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_page<F,G>(cv:&Canvas<'_>,fonts:&SettingsFonts,cfg:&GlintConfig,
    _controls:&ControlSnapshot,ui:&UiState,autostart:bool,page:usize,x:f32,w:f32,y:&mut f32,
    hits:&mut Vec<HitZone>,sliders:&mut Vec<SliderHit>,section:&G,group:&F)->bool
where F:Fn(&mut f32,&mut Vec<HitZone>,&mut Vec<SliderHit>,&[GroupRow<'_>]),G:Fn(&mut f32,&str) {
    if !matches!(page,0..=4|9|14){return false;}
    let act=|a|SettingAction::Basic(a);
    let literal_section=|y:&mut f32,title:&str|{
        cv.text_raw(&fonts.section,title,x,*y,w,18.0,c(COL_INK2,1.0));*y+=24.0;
    };
    macro_rules! rows {($title:expr,$rows:expr)=>{{section(y,$title);group(y,hits,sliders,$rows);}};}
    macro_rules! choice_rows {($title:expr,$items:expr)=>{{let values:Vec<_>=$items.iter().map(|(title,id)|(*title,*id,choice_label(*id,cfg,ui))).collect();
        let rs:Vec<_>=values.iter().map(|(title,id,label)|choice(title,label,*id)).collect();rows!($title,&rs);}};}
    match page {
        9=>{
            section(y,"本地 Agent 与水滴色彩");
            group(y,hits,sliders,&[
                GroupRow::agent_source("Codex",glint_core::AgentProvider::Codex),
                GroupRow::agent_source("Claude Code",glint_core::AgentProvider::Claude),
                GroupRow::agent_source("DeepSeek Harness",glint_core::AgentProvider::Dsh),
                GroupRow::agent_source("Antigravity",glint_core::AgentProvider::Antigravity),
                GroupRow::colors("小助手水滴颜色","",colors::ColorSource::Target(ColorTarget::Assistant)),
            ]);
            group(y,hits,sliders,&[GroupRow::value("只读本机会话","不联网，不安装 hook，不改 AI 工具配置")
                .help("识别当前步骤、等待回答、完成或中断。展开时每 1.5 秒刷新，收起时每 5 秒刷新。")]);
            section(y,"灵动岛旁 Agent 水滴");
            group(y,hits,sliders,&[
                GroupRow::toggle("显示独立标记","最多 3 个，点击进入 Agent 工作台",cfg.agent_show_orbs,SettingAction::ToggleAgentOrbs),
                GroupRow::toggle("完成／出错后 3.5 秒收回","关闭后保留到已读；启动不重播旧结束记录",cfg.agent_dock_auto_hide,SettingAction::ToggleAgentAutoHide),
                GroupRow::toggle("展开态切换为右侧竖排球","展开后平滑放大，收起后水平排列",cfg.agent_expanded_vertical_orbs,SettingAction::ToggleAgentVerticalOrbs),
                GroupRow::segments("水滴动画演示","在灵动岛旁实时演示全部 8 种液态球状态，关闭设置自动结束",&[
                    ("关闭",act(Action::AgentDemo(0))),
                    ("轮播",act(Action::AgentDemo(1))),
                    ("运行",act(Action::AgentDemo(2))),
                    ("等待",act(Action::AgentDemo(3))),
                    ("结束",act(Action::AgentDemo(4))),
                ],ui.agent_demo as usize),
                GroupRow::button("小助手设置","","打开",SettingAction::SelectTab(10),false),
            ]);
        },
        0=>{
            rows!("启动与资源占用",&[
                GroupRow::toggle("开机自启动","",autostart,SettingAction::ToggleAutostart),
                GroupRow::toggle("显示托盘图标","",cfg.show_tray_icon,SettingAction::ToggleTrayIcon)
                    .help("关闭后，再次打开 Glint 即可显示隐藏的面板并打开设置。"),
                GroupRow::segments("资源占用","",&[("省资源",SettingAction::SetResourceMode(0)),("平衡",SettingAction::SetResourceMode(1)),("流畅",SettingAction::SetResourceMode(2))],cfg.resource_mode as usize)
                    .help("省资源：闲置 45 秒后回收不用的内存，每 2 分钟再次回收。平衡：闲置 3 分钟后回收，每 5 分钟再次回收。流畅：收起后不持续回收常用缓存。关闭页面的缓存按相应模式释放。"),
                button("退出 Glint","退出",Action::Exit),
            ]);
            let language=choice_label(Choice::Language,cfg,ui);let font=choice_label(Choice::Font,cfg,ui);
            rows!("外观与语言",&[
                GroupRow::segments("主题","",&[("跟随系统",SettingAction::SetSettingsTheme(0)),("浅色",SettingAction::SetSettingsTheme(1)),("深色",SettingAction::SetSettingsTheme(2))],cfg.ui_theme_mode as usize),
                choice("语言",&language,Choice::Language),
                GroupRow::slider("缩放","",cfg.panel_scale_pct as f32,PANEL_SCALE.min,PANEL_SCALE.max,PANEL_SCALE.step,"%",SliderId::ScalePct)
                    .help("收起后的岛和展开的面板一起放大或缩小。尺寸以缩放前的 DIP 保存；位置距离不随内容缩放。"),
                numeric("背景透明度",cfg.background_opacity_pct as f32,TRANSPARENCY.min,TRANSPARENCY.max,TRANSPARENCY.step,"%",Number::Transparency)
                    .help("0% 为不透明。只改变面板表面，不会同时淡化文字、图标、边缘和控件。"),
                choice("界面字体",&font,Choice::Font).help("选择已安装的界面字体，立即生效。默认使用原有字体；图标和时钟自带字形不受影响。"),
                toggle("字体应用到设置窗口",cfg.font_apply_settings,Flag::FontSettings),
                GroupRow::value("字体预览","Aa Bb 0123 中英文混排"),
            ]);
            rows!("悬停与动画",&[
                GroupRow::segments("展开方式","",&[("悬停展开",SettingAction::SetHoverExpand(true)),("点击展开",SettingAction::SetHoverExpand(false))],usize::from(!cfg.hover_to_expand)),
                GroupRow::slider("展开延迟","",cfg.expand_delay_ms as f32,OPEN_DELAY.min,OPEN_DELAY.max,OPEN_DELAY.step,"毫秒",SliderId::ExpandDelay)
                    .enabled(cfg.hover_to_expand).help("鼠标悬停多久后开始展开。0 毫秒立即展开；点击展开时此项不生效。"),
                GroupRow::slider("收起延迟","",cfg.collapse_delay_ms as f32,CLOSE_DELAY.min,CLOSE_DELAY.max,CLOSE_DELAY.step,"毫秒",SliderId::CollapseDelay)
                    .help("鼠标离开面板范围多久后开始收起。0 毫秒立即开始；正在按下或拖动时不会误收起。"),
                GroupRow::toggle("启用动画","",cfg.animations_enabled,SettingAction::ToggleAnimations),
                GroupRow::toggle("音乐浪花","",cfg.audio_wave_enabled,SettingAction::ToggleAudioWave)
                    .enabled(cfg.animations_enabled).help("收起态底部随播放声音起伏的浪花，不显示律动条。展开或暂停时平滑淡出。"),
                GroupRow::slider("动画时长","",cfg.anim_duration_ms as f32,ANIMATION_DURATION.min,ANIMATION_DURATION.max,ANIMATION_DURATION.step,"毫秒",SliderId::AnimationDuration)
                    .enabled(cfg.animations_enabled).help("展开、收起以及收起外形变化的时长。"),
            ]);
            let qs_hotkey = cfg.hotkey(HotkeyKind::QuickSearch).display();
            let qs_limit_idx = match cfg.basic.quick_search_limit {
                0..=8 => 0,
                9..=14 => 1,
                15..=24 => 2,
                _ => 3,
            };
            rows!("全盘快速搜索",&[
                toggle("启用全盘快速搜索",cfg.basic.quick_search_enabled,Flag::QuickSearchEnabled)
                    .help("内置轻量级全盘文件索引 + 实时文件变更监听 + 应用搜索与计算器，无需安装第三方 Everything。"),
                button("呼出快捷键",&qs_hotkey,Action::EditHotkey(HotkeyKind::QuickSearch)),
                GroupRow::segments("结果数量上限","",&[
                    ("8 条",act(Action::SetQuickSearchLimit(8))),
                    ("12 条",act(Action::SetQuickSearchLimit(12))),
                    ("20 条",act(Action::SetQuickSearchLimit(20))),
                    ("30 条",act(Action::SetQuickSearchLimit(30))),
                ],qs_limit_idx),
                toggle("搜索隐藏文件与系统目录",cfg.basic.quick_search_show_hidden,Flag::QuickSearchHidden),
                button("重建全盘文件索引","立即重建",Action::RebuildQuickSearch)
                    .help("日常新建/删除文件已自动实时同步；如发现索引缺失可手动触发完整重建。"),
            ]);
            rows!("窗口行为",&[toggle("显示在其他窗口上方",cfg.always_on_top,Flag::AlwaysTop)
                .help("关闭后其他窗口可以盖住面板；展开时只升到前面，不抢走键盘焦点。窗口规则仍然有效。")]);
            choice_rows!("窗口规则",&[("有窗口最大化时",Choice::Maximized),("有应用无边框全屏时",Choice::Borderless),
                ("有应用独占全屏时",Choice::Exclusive),("有窗口与 Glint 重叠时",Choice::Occupied)]);
            group(y,hits,sliders,&[
                toggle("同时检测后方窗口",cfg.check_behind_windows,Flag::BehindWindows),
                button("应用单独规则",if ui.show_rules{"收起"}else{"管理"},Action::ToggleRules),
            ]);
            if ui.show_rules {
                for (i,rule) in cfg.basic.fullscreen_rules.iter().enumerate() {
                    literal_section(y,&rule.name);let labels=[0,1,2].map(|kind|choice_label(Choice::RuleBehavior(i,kind),cfg,ui));
                    group(y,hits,sliders,&[choice("最大化",&labels[0],Choice::RuleBehavior(i,0)),choice("无边框全屏",&labels[1],Choice::RuleBehavior(i,1)),
                        choice("独占全屏",&labels[2],Choice::RuleBehavior(i,2)),button("移除规则","移除",Action::RemoveApp(false,i))]);
                }
                group(y,hits,sliders,&[button("添加应用规则","添加应用",Action::AddApp(false))]);
            }
            rows!("自动避障",&[toggle("自动避障",cfg.auto_avoid,Flag::Avoid)
                .help("指定应用处于前台且鼠标靠近时，收起的岛让开，方便点击浏览器标签等内容。按住“避障时展开”快捷键可临时打开，松开恢复。")]);
            if cfg.auto_avoid {
                let app_rows:Vec<_>=cfg.basic.avoid_apps.iter().enumerate().map(|(i,app)|GroupRow::toggle(&app.name,"",app.enabled,act(Action::ToggleAvoidApp(i))).disclosure(act(Action::RemoveApp(true,i)))).collect();
                group(y,hits,sliders,&app_rows);
                let shortcut=cfg.hotkey(HotkeyKind::Avoid).display();
                group(y,hits,sliders,&[button("添加避障应用","添加应用",Action::AddApp(true)),button("避障时展开",&shortcut,Action::EditHotkey(HotkeyKind::Avoid))]);
            }
            let mut compatibility=Vec::new();if cfg.always_on_top {compatibility.push(toggle("持续置顶",cfg.force_topmost,Flag::ForceTop)
                .help("面板被其他置顶窗口盖住时恢复到上层，但不会压住其他应用的菜单，也不会抢键盘焦点。任务栏遮挡会自动恢复，不必打开此项。"));}
            compatibility.push(button("单次置顶","立即置顶",Action::Raise));
            compatibility.push(toggle("鼠标穿透模式",cfg.click_through,Flag::PassThrough));
            if cfg.click_through {compatibility.push(toggle("展开后的面板可以点击",cfg.click_through_panel,Flag::PassThroughPanel));
                compatibility.push(toggle("面板接收键盘",cfg.click_through_keyboard,Flag::PassThroughKeyboard));}
            compatibility.push(toggle("允许录制软件捕获窗口",cfg.window_capture,Flag::Capture)
                .help("开启后 OBS 等软件可用窗口采集捕获 Glint，面板会出现在 Alt + Tab 中。关闭时保持不激活的工具窗口样式。"));
            rows!("兼容性",&compatibility);
        },
        1=>{
            let label=choice_label(Choice::Grip,cfg,ui);rows!("快捷操作",&[choice("双击调整把手",&label,Choice::Grip)]);
            section(y,"收起样式");style_cards(cv,fonts,cfg,x,w,y,hits);
            if cfg.compact_style!=CompactStyle::Line {
                section(y,"显示内容（拖动左侧把手排序）");
                for (i,pref) in cfg.collapsed_pref().parts.iter().enumerate().filter(|(_,p)|p.part!=CompactPart::Equalizer) {
                    group(y,hits,sliders,&[GroupRow::toggle(pref.part.label(),"",pref.shown,act(Action::TogglePart(pref.part)))
                        .disclosure(act(Action::ExpandPart(pref.part))).draggable(SettingAction::BeginListDrag(ListKind::CompactParts,i))]);
                    *y-=28.0;
                    if ui.open_parts.contains(&pref.part) {
                        if pref.part==CompactPart::Clock {clock_options(cv,fonts,cfg,ui,x,w,y,hits,sliders,group,section);}
                        else if pref.part==CompactPart::Music {super::music::render_compact(cfg,ui,y,hits,sliders,section,group);}
                        else if pref.part==CompactPart::Monitor {super::monitor::render_compact(cfg,ui,y,hits,sliders,section,group);}
                        else {let target=match pref.part {CompactPart::Rings=>8,CompactPart::Music|CompactPart::Equalizer=>13,CompactPart::Monitor=>6,CompactPart::Transfer=>7,_=>12};
                            group(y,hits,sliders,&[GroupRow::button("详细设置","","打开对应设置",SettingAction::SelectTab(target),false)]);}
                    }
                }
                *y+=28.0;
            }
            let pref=cfg.collapsed_pref();let geometry=ui.display_geometry();let scale=cfg.panel_scale_pct as f32/100.0;
            let across=matches!(pref.edge,ScreenEdge::Left|ScreenEdge::Right);
            let axis=if across {(geometry.monitor_bottom-geometry.monitor_top) as f32}else{geometry.monitor_width() as f32}/geometry.scale;
            let (wmin,wmax,hmin,hmax,_,tmax)=pref.limits();let max_width=(axis/scale).floor().min(wmax).max(wmin);
            let offset_max=((axis-pref.width.min(max_width)*scale)/2.0).floor().max(0.0);
            let height_axis=if across {geometry.monitor_width()}else{geometry.monitor_bottom-geometry.monitor_top} as f32/geometry.scale;
            let top_max=tmax.min((height_axis-pref.height*scale).floor().max(0.0));
            let edge=choice_label(Choice::Edge,cfg,ui);let anchor=choice_label(Choice::Anchor,cfg,ui);
            let mut sizes=Vec::new();
            if cfg.compact_style!=CompactStyle::Capsule {sizes.push(choice("贴靠位置",&edge,Choice::Edge));}
            let taskbar_on_edge=match pref.edge {ScreenEdge::Top=>geometry.work_top>geometry.monitor_top,ScreenEdge::Bottom=>geometry.work_bottom<geometry.monitor_bottom,
                ScreenEdge::Left=>geometry.work_left>geometry.monitor_left,ScreenEdge::Right=>geometry.work_right<geometry.monitor_right};
            if taskbar_on_edge {sizes.push(choice("贴在",&anchor,Choice::Anchor));}
            if cfg.compact_style!=CompactStyle::Line {sizes.push(GroupRow::toggle("自适应宽度","",cfg.compact_auto_width,SettingAction::ToggleCompactAutoWidth));}
            sizes.push(GroupRow::slider(if across||cfg.compact_style==CompactStyle::Line{"长度"}else{"宽度"},"",pref.width,wmin,max_width,1.0,"DIP",SliderId::CollapsedWidth)
                .enabled(!cfg.compact_auto_width||cfg.compact_style==CompactStyle::Line));
            sizes.push(if cfg.compact_style==CompactStyle::Line {numeric("粗细",pref.height,hmin,hmax,0.5,"DIP",Number::LineThickness)}
                else {GroupRow::slider(if across{"内容大小"}else{"高度"},"",pref.height,hmin,hmax,1.0,"DIP",SliderId::CollapsedHeight)});
            if cfg.compact_style!=CompactStyle::Notch {sizes.push(GroupRow::slider(if cfg.compact_style==CompactStyle::Line{"离边距离"}else{"垂直偏移"},"",pref.top,0.0,top_max,1.0,"DIP",SliderId::TopMargin));}
            sizes.push(GroupRow::slider(if across{"垂直偏移"}else{"水平偏移"},"",pref.offset,-offset_max,offset_max,1.0,"DIP",SliderId::HorizontalOffset));
            sizes.push(button("恢复当前样式尺寸","恢复默认尺寸",Action::ResetCollapsedSize));
            rows!("尺寸与位置",&sizes);
        },
        2=>{
            section(y,"显示的页面（拖动左侧把手排序）");
            for (i,pref) in cfg.page_choices.iter().enumerate() {
                group(y,hits,sliders,&[GroupRow::toggle(pref.kind.settings_label(),"",cfg.page_is_visible(pref.kind),SettingAction::TogglePage(pref.kind))
                    .disclosure(act(Action::ExpandPage(pref.kind))).draggable(SettingAction::BeginListDrag(ListKind::Pages,i))]);*y-=28.0;
                if ui.open_pages.contains(&pref.kind) {
                    let (width,height)=cfg.page_size_pref(pref.kind);let (minw,minh)=cfg.page_minimum(pref.kind);
                    let mon=ui.display_geometry();let maxw=((mon.work_width() as f32/mon.scale-24.0)/(cfg.panel_scale_pct as f32/100.0)).floor().min(1200.0).max(minw);
                    group(y,hits,sliders,&[numeric("宽度",width,minw,maxw,10.0,"DIP",Number::PageWidth(pref.kind)),numeric("高度",height,minh,400.0,10.0,"DIP",Number::PageHeight(pref.kind))]);
                    if matches!(pref.kind,PageKind::Music|PageKind::Monitor|PageKind::Hub|PageKind::Usage) {
                        let sizes=[cfg.page_quick_size(pref.kind,0),cfg.page_quick_size(pref.kind,1),cfg.page_quick_size(pref.kind,2)];
                        let selected=sizes.iter().position(|s|*s==(width,height)).unwrap_or(usize::MAX);
                        group(y,hits,sliders,&[GroupRow::segments("快捷尺寸","",&[("紧凑",act(Action::QuickSize(pref.kind,0))),("标准",act(Action::QuickSize(pref.kind,1))),("宽敞",act(Action::QuickSize(pref.kind,2)))],selected)]);
                    }
                }
            }*y+=28.0;
            let page=if cfg.open_page_mode==0||!cfg.page_is_visible(cfg.default_page()){"上次停留的页面"}else{cfg.default_page().label()};
            let place=choice_label(Choice::ExpandPosition,cfg,ui);
            rows!("通用",&[GroupRow::choice("每次打开时显示",page,ChoiceId::OpenPage,180.0),
                GroupRow::toggle("锁定大小","",cfg.lock_size,SettingAction::ToggleSizeLock).help("锁定展开页面的边缘拖拽及调整大小快捷键；仍可在上方修改每页宽高，不影响收起把手。"),
                GroupRow::segments("鼠标滚轮","",&[("不做任何事",SettingAction::SetWheelAction(0)),("切换页面",SettingAction::SetWheelAction(1)),("调整音量",SettingAction::SetWheelAction(2))],cfg.wheel_action as usize),
                choice("展开位置",&place,Choice::ExpandPosition).help("收起面板比展开页面宽时，可以在鼠标所在的位置展开；否则仍在收起面板的中心展开。")]);
        },
        3=>{
            section(y,"面板主题");theme_cards(cv,fonts,cfg,x,w,y,hits);
            let doc=ui.theme(cfg);let current=cfg.current_theme_document();
            let name=if cfg.language=="en-US"&&!current.name_en.is_empty(){&current.name_en}else{&current.name};
            let description=if cfg.language=="en-US"&&!current.description_en.is_empty(){&current.description_en}else{&current.description};
            rows!("当前主题",&[GroupRow::literal_value("名称",name),GroupRow::literal_value("说明",description)]);
            if current.night.is_some() {
                let follows=current.follows_system(&cfg.theme_daylight_setting());
                let day=choice_label(Choice::DayBegin,cfg,ui);let night=choice_label(Choice::NightBegin,cfg,ui);
                group(y,hits,sliders,&[toggle("跟随系统深浅",follows,Flag::ThemeSystem)
                    .help("Windows 使用深色模式时显示夜间外观，浅色模式时显示白天外观。关闭后使用下方时间；保留主题自身的非半小时设定。"),
                    choice("白天开始",&day,Choice::DayBegin).enabled(!follows),choice("夜晚开始",&night,Choice::NightBegin).enabled(!follows)]);
            }
            if !current.author.is_empty(){group(y,hits,sliders,&[GroupRow::literal_value("作者",&current.author)]);}
            if current.homepage.starts_with("https://"){group(y,hits,sliders,&[button("来源","打开主页",Action::OpenThemeSource)]);}
            if let Some(path)=&current.source_path {let name=path.file_name().unwrap_or_default().to_string_lossy();group(y,hits,sliders,&[button("文件",&name,Action::OpenThemeFile)]);}
            for error in &ui.theme_errors {group(y,hits,sliders,&[GroupRow::value("主题文件提示",error)]);}
            let editable=current.file_error.is_none();
            if let Some(error)=&current.file_error {group(y,hits,sliders,&[GroupRow::value("请先修正主题文件",error)
                .help("主题文件有错误时保留上次正确的外观，但暂停颜色编辑、重命名和覆盖保存，避免把原文件的内容覆盖掉。")]);}
            let readable=doc.readability();
            if !readable.adjustments.is_empty() {
                let count=readable.adjustments.len();let label=if cfg.language=="en-US"{format!("{count} colors adjusted")}else{format!("已调整 {count} 项颜色")};
                group(y,hits,sliders,&[button("可读性调整",&label,Action::ToggleReadability)
                    .help("低于对比度下限的颜色沿原色相自动调亮或调暗。这里只影响显示，不修改主题文件；无法全部达标时保留最好的折中。")]);
                if ui.readability_open {for adjustment in &readable.adjustments {
                    let title=THEME_COLOR_KEYS.iter().find(|v|v.0==adjustment.key).map(|v|v.1).or_else(||THEME_APP_KEYS.iter().find(|v|v.0==adjustment.key).map(|v|v.1)).unwrap_or(&adjustment.key);
                    let suffix=if adjustment.reached{""}else{if cfg.language=="en-US"{" · not fully reached"}else{" · 无法完全达标"}};
                    let value=format!("{} → {} · {:.1}:1 / {}:1{suffix}",adjustment.before,adjustment.after,adjustment.ratio,adjustment.minimum);
                    group(y,hits,sliders,&[GroupRow::value(title,&value)]);*y-=28.0;
                }*y+=28.0;}
            }
            if ui.theme_draft.is_some(){group(y,hits,sliders,&[GroupRow::value("修改未保存","保存前面板保持原样。可保存为新主题，或覆盖当前自定义主题。")]);}
            if editable {
            let seeds=[("背景",ColorTarget::Seed(0)),("前景",ColorTarget::Seed(1)),("强调色",ColorTarget::Seed(2))];
            section(y,"颜色");for (title,target) in seeds {group(y,hits,sliders,&[color_row(title,target,cfg,ui)]);*y-=28.0;}*y+=28.0;
            group(y,hits,sliders,&[button("高级设置",if ui.advanced{"收起"}else{"展开全部颜色"},Action::ToggleAdvanced)]);
            if ui.advanced {
                let mut last="";for (i,(_,title,group_title)) in THEME_COLOR_KEYS.into_iter().enumerate() {
                    if group_title!=last {section(y,group_title);last=group_title;}
                    group(y,hits,sliders,&[color_row(title,ColorTarget::Theme(i),cfg,ui)]);*y-=28.0;
                }
                group(y,hits,sliders,&[color_row("气泡边框",ColorTarget::Theme(37),cfg,ui)]);*y+=28.0;
                section(y,"应用默认颜色");for (i,(_,title)) in THEME_APP_KEYS.into_iter().enumerate() {
                    group(y,hits,sliders,&[color_row(title,ColorTarget::App(i),cfg,ui)]);*y-=28.0;
                }*y+=28.0;
                section(y,"效果");let effects:Vec<_>=THEME_EFFECTS.iter().enumerate().map(|(i,(key,label,min,max,step,_))|{
                    let percent=if glint_core::theme_settings::theme_effect_is_percent(i){100.0}else{1.0};
                    numeric(label,doc.effect(key)*percent,*min*percent,*max*percent,*step*percent,if percent>1.0{"%"}else{"DIP"},Number::ThemeEffect(i))
                        .enabled(i!=6||doc.effect("pixel").round()>0.0)
                        .disclosure(act(Action::UndoEffect(i)))
                }).collect();group(y,hits,sliders,&effects);
                group(y,hits,sliders,&[GroupRow::value("主题文件","表面与边缘渐变、时间预设颜色和渐变、颜色选择器预设色，可在主题文件中修改。")]);
            }
            }
            rows!("保存与自定义",&[button("放弃未保存修改","全部撤销",Action::UndoTheme).enabled(ui.theme_draft.is_some()),
                button("保存为新主题",if ui.theme_draft.is_some(){"保存并使用"}else{"新建并使用"},Action::SaveTheme).enabled(editable),
                button("覆盖当前自定义主题","保存修改",Action::OverwriteTheme).enabled(editable&&ui.theme_draft.is_some()&&current.source_path.is_some()),
                button("从文件导入主题","选择主题文件",Action::ImportTheme),button("导出当前主题","另存主题文件",Action::ExportTheme).enabled(editable)]);
            if !cfg.basic.own_themes.is_empty() {section(y,"自定义主题");for (i,theme) in cfg.basic.own_themes.iter().enumerate() {
                group(y,hits,sliders,&[button(&theme.name,if cfg.basic.panel_theme_id==theme.id{"正在使用"}else{"使用"},Action::ChooseOwnTheme(i))
                    .disclosure(act(Action::RemoveTheme(i)))]);*y-=28.0;
                group(y,hits,sliders,&[button("主题名称","重命名",Action::RenameTheme(i)).enabled(theme.resolve_with(&cfg.basic.own_themes).is_ok_and(|d|d.file_error.is_none()))]);*y-=28.0;
            }*y+=28.0;}
            rows!("主题文件夹",&[button("管理本地主题","打开文件夹",Action::OpenThemeFolder),button("重新读取主题文件","重新加载",Action::ReloadThemes)]);
        },
        4=>{
            for (title,kinds) in [("展开与显示",&HotkeyKind::ALL[0..4]),("切换页面",&HotkeyKind::ALL[4..14]),("位置与大小",&HotkeyKind::ALL[14..16]),
                ("自动避障",&HotkeyKind::ALL[16..17]),("其他",&HotkeyKind::ALL[17..22])] {
                section(y,title);let labels:Vec<_>=kinds.iter().map(|kind|kind.label()).collect();
                let bindings:Vec<_>=kinds.iter().map(|kind|cfg.hotkey(*kind).display()).collect();
                let rows:Vec<_>=kinds.iter().enumerate().map(|(i,kind)|button(&labels[i],&bindings[i],Action::EditHotkey(*kind))
                    .disclosure(act(Action::ClearHotkey(*kind))).enabled(kind.page_index().is_none_or(|index|index<cfg.ordered_visible_pages().len()))).collect();
                group(y,hits,sliders,&rows);
                for kind in kinds {if let Some(note)=ui.hotkey_problems.get(&(*kind as usize)){group(y,hits,sliders,&[GroupRow::value("快捷键冲突",note)]);}}
            }
            rows!("说明",&[GroupRow::value("录入","点击快捷键框后按组合；Esc 取消，× 清除"),GroupRow::value("方向键组合","位置和大小：Alt + 其他修饰键 + 方向键")]);
        },
        14=>{
            rows!("配置",&[button("以当前配置新建","新建副本",Action::NewProfile(false)).enabled(cfg.basic.profiles.len()<20),
                button("以默认设置新建","新建默认配置",Action::NewProfile(true)).enabled(cfg.basic.profiles.len()<20)]);
            if cfg.basic.profiles.is_empty() {group(y,hits,sliders,&[GroupRow::value("当前","尚未命名的当前配置")]);}
            for (i,profile) in cfg.basic.profiles.iter().enumerate() {
                let current=cfg.basic.current_profile==Some(profile.id);
                group(y,hits,sliders,&[GroupRow{title:&profile.name,sub:"",ctrl:RowCtrl::Profile{index:i,current},grip:None,enabled:true,help:None,disclosure:None}]);*y-=28.0;
            }*y+=28.0;
            let mode=choice_label(Choice::DisplayMode,cfg,ui);rows!("显示器",&[choice("显示位置",&mode,Choice::DisplayMode)]);
            if ui.displays.is_empty() {group(y,hits,sliders,&[GroupRow::value("显示器","离屏预览不读取真实显示器")]);}
            for (i,display) in ui.displays.iter().enumerate() {
                let selected=if cfg.basic.display_primary {display.primary}else{cfg.basic.displays.iter().any(|p|p.id==display.id&&p.shown)};
                let label=choice_label(Choice::DisplayProfile(i),cfg,ui);let dimensions=format!("{} × {} · {}%",display.geometry.monitor_width(),
                    display.geometry.monitor_bottom-display.geometry.monitor_top,display.geometry.dpi*100/96);
                literal_section(y,&glint_core::locale::display_name(&display.name,&cfg.language));group(y,hits,sliders,&[GroupRow::value("分辨率与缩放",&dimensions),
                    GroupRow::toggle("显示面板","",selected,act(Action::DisplayShown(i))).enabled(!cfg.basic.display_primary),
                    choice("使用配置",&label,Choice::DisplayProfile(i)).enabled(!cfg.basic.display_primary)]);
            }
            for (i,display) in cfg.basic.displays.iter().enumerate().filter(|(_,d)|!ui.displays.iter().any(|connected|connected.id==d.id)) {
                let label=format!("{}{}",glint_core::locale::display_name(if display.name.is_empty(){display.id.as_str()}else{display.name.as_str()},&cfg.language),
                    if cfg.language=="en-US"{" (disconnected)"}else{"（未连接）"});
                group(y,hits,sliders,&[button(&label,"移除",Action::RemoveDisplay(i))]);
            }
            rows!("自动切换",&[button("应用切换规则","添加规则",Action::AddProfileRule).enabled(cfg.basic.profile_rules.len()<32&&!cfg.basic.profiles.is_empty())]);
            for (i,rule) in cfg.basic.profile_rules.iter().enumerate() {
                let profile=choice_label(Choice::ProfileRuleProfile(i),cfg,ui);let trigger=choice_label(Choice::ProfileRuleTrigger(i),cfg,ui);
                group(y,hits,sliders,&[GroupRow::toggle(&rule.app.name,"",rule.app.enabled,act(Action::ToggleProfileRule(i)))
                    .disclosure(act(Action::ExpandRule(rule.id))).draggable(SettingAction::BeginListDrag(ListKind::ProfileRules,i))]);*y-=28.0;
                if ui.open_rules.contains(&rule.id) {
                    group(y,hits,sliders,&[choice("生效条件",&trigger,Choice::ProfileRuleTrigger(i)).enabled(rule.app.enabled),
                        choice("切换到配置",&profile,Choice::ProfileRuleProfile(i)).enabled(rule.app.enabled)]);*y-=28.0;
                    for (j,display) in ui.displays.iter().enumerate() {let label=choice_label(Choice::RuleDisplay(i,j),cfg,ui);
                        group(y,hits,sliders,&[choice(&glint_core::locale::display_name(&display.name,&cfg.language),&label,Choice::RuleDisplay(i,j)).enabled(rule.app.enabled)]);*y-=28.0;}
                    group(y,hits,sliders,&[button("移除规则","移除",Action::RemoveProfileRule(i))]);*y-=28.0;
                }
            }
            *y+=28.0;
        },_=>{}
    }
    true
}

fn style_cards(cv:&Canvas<'_>,fonts:&SettingsFonts,cfg:&GlintConfig,x:f32,w:f32,y:&mut f32,hits:&mut Vec<HitZone>) {
    let width=(w-24.0)/3.0;
    for (i,(style,name)) in [(CompactStyle::Notch,"刘海"),(CompactStyle::Capsule,"胶囊"),(CompactStyle::Line,"指示条")].into_iter().enumerate() {
        let r=RectF::new(x+i as f32*(width+12.0),*y,width,104.0);let on=style==cfg.compact_style;
        cv.fill_rr(r.x,r.y,r.w,76.0,10.0,cv.color(0x1F222C,1.0));
        cv.stroke_rr(r.x+0.5,r.y+0.5,r.w-1.0,75.0,9.5,if on{1.8}else{0.9},cv.color(if on{COL_ACCENT_LT}else{COL_DIVIDER},1.0));
        let mx=r.x+r.w/2.0;let sy=r.y+if style==CompactStyle::Capsule{10.0}else{1.0};
        if style==CompactStyle::Line {cv.fill_rr(mx-28.0,sy+3.0,56.0,4.0,2.0,cv.color(COL_ACCENT_LT,1.0));}
        else {cv.fill_rr(mx-48.0,sy,96.0,22.0,if style==CompactStyle::Capsule{11.0}else{6.0},cv.color(0x050507,1.0));
            if style==CompactStyle::Notch {cv.fill_rr(mx-54.0,sy,108.0,6.0,0.0,cv.color(0x050507,1.0));}
            cv.stroke_circle(mx-27.0,sy+11.0,4.0,1.8,cv.color(0x98DBB0,1.0));cv.stroke_circle(mx-12.0,sy+11.0,4.0,1.8,cv.color(0x9CB9FF,1.0));
            cv.text(&fonts.small,"14:32",mx+4.0,sy,42.0,22.0,cv.color(COL_CORAL,1.0));}
        cv.text(&fonts.small_center,name,r.x,r.y+80.0,r.w,22.0,cv.color(if on{COL_INK1}else{COL_INK2},1.0));
        hits.push(HitZone{rect:r,action:SettingAction::SetCompactStyle(style),in_sidebar:false});
    }*y+=122.0;
}
fn theme_cards(cv:&Canvas<'_>,fonts:&SettingsFonts,cfg:&GlintConfig,x:f32,w:f32,y:&mut f32,hits:&mut Vec<HitZone>) {
    let width=(w-24.0)/3.0;
    for (i,kind) in ThemeKind::ALL.into_iter().enumerate() {
        let r=RectF::new(x+i as f32*(width+12.0),*y,width,112.0);let on=kind==cfg.theme&&cfg.basic.own_themes.iter().all(|t|t.id!=cfg.basic.panel_theme_id);
        cv.fill_rr(r.x,r.y,r.w,82.0,10.0,cv.color(0x292E3C,1.0));
        let palette=kind.palette();let surface=if kind==ThemeKind::Light{0xF4F5F8}else if kind==ThemeKind::Glass{0x303540}else{0x000000};
        cv.fill_rr(r.x+12.0,r.y+12.0,r.w-24.0,58.0,16.0,cv.color(surface,if kind==ThemeKind::Glass{0.72}else{1.0}));
        cv.stroke_rr(r.x+12.5,r.y+12.5,r.w-25.0,57.0,15.5,0.8,c(if kind==ThemeKind::Light{0x30000000}else{0x30FFFFFF},1.0));
        cv.stroke_circle(r.x+31.0,r.y+40.0,7.0,2.4,c(((palette.codex.r*255.0) as u32)<<16|((palette.codex.g*255.0) as u32)<<8|(palette.codex.b*255.0) as u32,1.0));
        cv.text(&fonts.small,"14:32",r.x+50.0,r.y+25.0,r.w-72.0,30.0,cv.color(if kind==ThemeKind::Light{0x1D1D1F}else{0xF5F5F7},1.0));
        cv.stroke_rr(r.x+0.5,r.y+0.5,r.w-1.0,81.0,9.5,if on{1.8}else{0.9},cv.color(if on{COL_ACCENT_LT}else{COL_DIVIDER},1.0));
        cv.text(&fonts.small_center,kind.display_name(),r.x,r.y+88.0,r.w,22.0,cv.color(if on{COL_INK1}else{COL_INK2},1.0));
        hits.push(HitZone{rect:r,action:SettingAction::SetTheme(kind),in_sidebar:false});
    }*y+=132.0;
}
#[allow(clippy::too_many_arguments)]
fn clock_options<F,G>(cv:&Canvas<'_>,fonts:&SettingsFonts,cfg:&GlintConfig,_ui:&UiState,x:f32,w:f32,y:&mut f32,hits:&mut Vec<HitZone>,sliders:&mut Vec<SliderHit>,group:&F,section:&G)
where F:Fn(&mut f32,&mut Vec<HitZone>,&mut Vec<SliderHit>,&[GroupRow<'_>]),G:Fn(&mut f32,&str) {
    section(y,"时间样式");let tile_w=(w-20.0)/3.0;
    for (i,style) in ClockStyle::ALL.into_iter().enumerate() {
        let r=RectF::new(x+(i%3) as f32*(tile_w+10.0),*y+(i/3) as f32*80.0,tile_w,70.0);
        cv.fill_rr(r.x,r.y,r.w,r.h,8.0,cv.color(COL_HOVER,1.0));
        cv.stroke_rr(r.x+0.5,r.y+0.5,r.w-1.0,r.h-1.0,7.5,if cfg.basic.clock_style==style{1.5}else{0.7},cv.color(if cfg.basic.clock_style==style{COL_ACCENT_LT}else{COL_DIVIDER},1.0));
        let face=crate::fonts::measured_clock_face(style,cfg.basic.clock_24hour,cfg.compact_clock_seconds,"14:32:08","11/24 周二",&cfg.ui_font);
        let scale=1.8_f32.min((r.w-18.0)/face.width);
        let palette=cfg.panel_palette();let surface=palette.surface_top;
        cv.fill_rr(r.x+5.0,r.y+4.0,r.w-10.0,43.0,5.0,D2D1_COLOR_F{r:surface.r,g:surface.g,b:surface.b,a:1.0});
        cv.clock(fonts,&face,r.x+(r.w-face.width*scale)*0.5,r.y+4.0,scale,&cfg.clock_colors(None),&cfg.ui_font);
        cv.text(&fonts.small_center,style.label(),r.x,r.y+50.0,r.w,18.0,cv.color(COL_INK2,1.0));
        hits.push(HitZone{rect:r,action:SettingAction::Basic(Action::Choose(Choice::ClockStyle,i)),in_sidebar:false});
    }*y+=320.0;
    let mut rows=vec![GroupRow::colors("颜色","",colors::ColorSource::ClockModes)];
    if cfg.basic.clock_color_mode==ClockColorMode::Gradient {rows.push(GroupRow::colors("渐变","",colors::ColorSource::ClockGradients));}
    rows.extend([toggle("24 小时制",cfg.basic.clock_24hour,Flag::Clock24),
        GroupRow::toggle("显示秒数","",cfg.compact_clock_seconds,SettingAction::ToggleCompactSeconds)]);
    group(y,hits,sliders,&rows);
}

pub(super) fn number_value(id:Number,cfg:&GlintConfig,ui:&UiState)->f32 {match id {
    Number::Transparency=>cfg.background_opacity_pct as f32,Number::LineThickness=>cfg.collapsed_height_dip,
    Number::PageWidth(page)=>cfg.page_size_pref(page).0,Number::PageHeight(page)=>cfg.page_size_pref(page).1,
    Number::ThemeEffect(i)=>ui.theme(cfg).effect(THEME_EFFECTS[i].0)*if glint_core::theme_settings::theme_effect_is_percent(i){100.0}else{1.0},
}}

fn color_row<'a>(title:&'a str,target:ColorTarget,cfg:&GlintConfig,ui:&UiState)->GroupRow<'a> {
    let changed=color_text(target,cfg,ui)!=color_text(target,cfg,&UiState::default());
    let mut row=GroupRow::colors(title,if changed{"修改未保存"}else{""},colors::ColorSource::Target(target));
    if changed&&!matches!(target,ColorTarget::Seed(_)){row=row.disclosure(SettingAction::Basic(Action::UndoColor(target)));}row
}

pub(super) fn apply(st:&mut SettingsState,action:Action)->bool {
    let edits_current=matches!(action,Action::EditColor(ColorTarget::Theme(_)|ColorTarget::App(_)|ColorTarget::Seed(_))|
        Action::ColorHex(ColorTarget::Theme(_)|ColorTarget::App(_)|ColorTarget::Seed(_))|
        Action::PickColor(ColorTarget::Theme(_)|ColorTarget::App(_)|ColorTarget::Seed(_),_)|
        Action::CommitPicker(ColorTarget::Theme(_)|ColorTarget::App(_)|ColorTarget::Seed(_))|
        Action::UndoColor(ColorTarget::Theme(_)|ColorTarget::App(_)|ColorTarget::Seed(_))|
        Action::SetNumber(Number::ThemeEffect(_),_)|Action::UndoEffect(_)|Action::SaveTheme|Action::OverwriteTheme|Action::ExportTheme);
    if edits_current&&st.config.current_theme_document().file_error.is_some(){st.basic_ui.status="请先修正主题文件，未修改原文件".into();return false;}
    st.basic_ui.status.clear();
    match action {
        Action::Toggle(flag)=>{match flag {
            Flag::FontSettings=>st.config.font_apply_settings=!st.config.font_apply_settings,
            Flag::AlwaysTop=>st.config.always_on_top=!st.config.always_on_top,Flag::ForceTop=>st.config.force_topmost=!st.config.force_topmost,
            Flag::BehindWindows=>st.config.check_behind_windows=!st.config.check_behind_windows,Flag::Avoid=>st.config.auto_avoid=!st.config.auto_avoid,
            Flag::Capture=>st.config.window_capture=!st.config.window_capture,Flag::PassThrough=>st.config.click_through=!st.config.click_through,
            Flag::PassThroughPanel=>st.config.click_through_panel=!st.config.click_through_panel,Flag::PassThroughKeyboard=>st.config.click_through_keyboard=!st.config.click_through_keyboard,
            Flag::Clock24=>st.config.basic.clock_24hour=!st.config.basic.clock_24hour,Flag::ThemeSystem=>{
                let doc=st.config.current_theme_document();let setting=st.config.theme_daylight_setting();
                let follow=!doc.follows_system(&setting);let (day,night)=doc.daylight_hours(&setting);
                st.config.basic.theme_daylight=if follow {if doc.follows_system(""){String::new()}else{"system".into()}}
                    else if !doc.follows_system("")&&doc.daylight_hours("")==(day,night){String::new()}
                    else{format!("{}-{}",glint_core::theme_resolver::time_label(day),glint_core::theme_resolver::time_label(night))};
                st.config.basic.theme_follow_system=false;st.config.basic.theme_day_start=390;st.config.basic.theme_night_start=1110;
            },
            Flag::QuickSearchEnabled=>{st.config.basic.quick_search_enabled=!st.config.basic.quick_search_enabled;},
            Flag::QuickSearchHidden=>{st.config.basic.quick_search_show_hidden=!st.config.basic.quick_search_show_hidden;},
        }},
        Action::Choose(id,index)=>{
            match id {
                Choice::Language=>st.config.language=if index==1{"en-US"}else{"zh-CN"}.into(),
                Choice::Font=>st.config.ui_font=st.basic_ui.font_names.get(index).cloned().unwrap_or_default(),
                Choice::Maximized=>st.config.on_maximized=index.min(2) as u8,Choice::Borderless=>st.config.on_borderless_fs=index.min(2) as u8,
                Choice::Exclusive=>st.config.on_exclusive_fs=index.min(2) as u8,Choice::Occupied=>st.config.on_overlap=index.min(2) as u8,
                Choice::Grip=>st.config.double_click_grip=index.min(2) as u8,
                Choice::Edge=>{st.config.save_active_collapsed();let style=st.config.compact_style;
                    if let Some(pref)=st.config.basic.collapsed.iter_mut().find(|p|p.style==style) {pref.edge=match index {1=>ScreenEdge::Bottom,2=>ScreenEdge::Left,3=>ScreenEdge::Right,_=>ScreenEdge::Top};}},
                Choice::Anchor=>st.config.dock_taskbar_edge=index==1,
                Choice::ClockStyle=>st.config.basic.clock_style=ClockStyle::ALL[index.min(10)],
                Choice::ClockColor=>{st.config.basic.clock_color_mode=match index {1=>ClockColorMode::Amber,2=>ClockColorMode::Cyan,3=>ClockColorMode::Pink,4=>ClockColorMode::Lime,
                    5=>ClockColorMode::Custom,6=>ClockColorMode::Gradient,7=>ClockColorMode::Cover,_=>ClockColorMode::White};
                    if let Some(color)=[0xF5F5F7,0xFF9F43,0x5CE1E6,0xFF8FB1,0xE4FF6A].get(index) {st.config.clock_color_hex=*color;}
                    if index==5 {
                        if let Some(anchor)=st.hits.iter().find(|h|h.action==SettingAction::Basic(action)).map(|h|h.rect) {
                            super::hsv_picker::open_picker(st,ColorTarget::Clock,anchor);
                        }
                    }},
                Choice::ExpandPosition=>st.config.expand_pos_mode=index.min(1) as u8,Choice::DisplayMode=>{
                    st.config.basic.display_primary=index==0;
                    if index==1&&st.config.basic.displays.iter().all(|d|!d.shown) {if let Some(display)=st.basic_ui.displays.iter().find(|d|d.primary).or(st.basic_ui.displays.first()) {
                        st.config.basic.displays.push(glint_core::DisplayPreference{id:display.id.clone(),name:display.name.clone(),shown:true,profile_id:None});}}
                },
                Choice::DisplayProfile(i)=>{if let Some(display)=st.basic_ui.displays.get(i) {
                    let id=display.id.clone();let hidden=index==st.config.basic.profiles.len()+1;
                    if hidden&&st.config.basic.displays.iter().filter(|d|d.shown&&d.id!=id).count()==0 {st.basic_ui.status="至少要有一台显示器显示面板。".into();return false;}
                    let profile_id=index.checked_sub(1).and_then(|i|st.config.basic.profiles.get(i)).map(|p|p.id);
                    if let Some(pref)=st.config.basic.displays.iter_mut().find(|p|p.id==id) {pref.shown=!hidden;pref.profile_id=profile_id;pref.name=display.name.clone();}
                    else {st.config.basic.displays.push(glint_core::DisplayPreference{id,name:display.name.clone(),shown:!hidden,profile_id});}
                }},
                Choice::RuleBehavior(i,kind)=>{if let Some(rule)=st.config.basic.fullscreen_rules.get_mut(i) {let value=index.checked_sub(1).map(|i|i.min(2) as u8);
                    match kind {0=>rule.maximized=value,1=>rule.borderless=value,_=>rule.exclusive=value}}},
                Choice::ProfileRuleProfile(i)=>{let id=index.checked_sub(1).and_then(|i|st.config.basic.profiles.get(i)).map_or(0,|p|p.id);if let Some(rule)=st.config.basic.profile_rules.get_mut(i) {rule.profile_id=id;}},
                Choice::ProfileRuleTrigger(i)=>if let Some(rule)=st.config.basic.profile_rules.get_mut(i) {rule.while_running=index==1;},
                Choice::RuleDisplay(i,j)=>{
                    let target=st.basic_ui.displays.get(j).map(|d|(d.id.clone(),d.name.clone()));
                    let hidden=index==st.config.basic.profiles.len()+2;let profile_id=index.checked_sub(2).and_then(|i|st.config.basic.profiles.get(i)).map(|p|p.id);
                    if let (Some(rule),Some((id,name)))=(st.config.basic.profile_rules.get_mut(i),target) {
                        rule.displays.retain(|d|d.id!=id);if index!=0{rule.displays.push(glint_core::ProfileRuleDisplay{id,name,hidden,profile_id});}
                    }
                }
                Choice::DayBegin|Choice::NightBegin=>{
                    let doc=st.config.current_theme_document();let (mut day,mut night)=doc.daylight_hours(&st.config.theme_daylight_setting());
                    let value=daylight_times(id,&st.config,&st.basic_ui).get(index).copied().unwrap_or(0);
                    if id==Choice::DayBegin{day=value;}else{night=value;}
                    if day==night{st.basic_ui.status="白天开始与夜晚开始不能相同".into();return false;}
                    st.config.basic.theme_daylight=if !doc.follows_system("")&&doc.daylight_hours("")==(day,night){String::new()}
                        else{format!("{}-{}",glint_core::theme_resolver::time_label(day),glint_core::theme_resolver::time_label(night))};
                    st.config.basic.theme_follow_system=false;st.config.basic.theme_day_start=390;st.config.basic.theme_night_start=1110;
                }
                Choice::ProfileActions(_)|Choice::AppPicker(_)=>return false,
            }
        },
        Action::SetNumber(id,value)=>{let divisor=match id {Number::LineThickness=>2.0,Number::ThemeEffect(_)=>100.0,_=>1.0};let value=value as f32/divisor;
            match id {Number::Transparency=>st.config.background_opacity_pct=value.clamp(0.0,90.0) as u8,
                Number::LineThickness=>st.config.collapsed_height_dip=value.clamp(2.0,8.0),
                Number::PageWidth(page)=>{let (_,h)=st.config.page_size_pref(page);st.config.set_page_size(page,value,h);},
                Number::PageHeight(page)=>{let (w,_)=st.config.page_size_pref(page);st.config.set_page_size(page,w,value);},
                Number::ThemeEffect(i)=>{let mut doc=st.basic_ui.theme(&st.config);doc.effects.insert(THEME_EFFECTS[i].0.into(),serde_json::json!(value.clamp(THEME_EFFECTS[i].2,THEME_EFFECTS[i].3)));st.basic_ui.theme_draft=Some(doc);return false;}
            }
        },
        Action::TogglePart(part)=>{let shown=st.config.collapsed_pref().parts.iter().find(|p|p.part==part).is_some_and(|p|p.shown);st.config.set_compact_part(part,!shown);},
        Action::ExpandPage(page)=>{if !st.basic_ui.open_pages.remove(&page){st.basic_ui.open_pages.insert(page);}return false;},
        Action::ExpandPart(part)=>{if !st.basic_ui.open_parts.remove(&part){st.basic_ui.open_parts.insert(part);}return false;},
        Action::ResetCollapsedSize=>{let current=st.config.collapsed_pref();let mut pref=CollapsedPref::for_style(current.style);pref.parts=current.parts;pref.monitor_readings=current.monitor_readings;pref.monitor_table=current.monitor_table;st.config.load_collapsed_pref(pref);},
        Action::QuickSize(page,index)=>{let (w,h)=st.config.page_quick_size(page,index);st.config.set_page_size(page,w,h);},
        Action::Raise=>{unsafe {let _=PostMessageW(st.owner_hwnd,crate::window::WM_GLINT_RAISE,WPARAM(0),LPARAM(0));}return false;},
        Action::AgentDemo(mode)=>{st.basic_ui.agent_demo=mode;unsafe {let _=PostMessageW(st.owner_hwnd,crate::window::WM_GLINT_AGENT_DEMO,WPARAM(mode as usize),LPARAM(0));}return false;},
        Action::RebuildQuickSearch=>{unsafe {let _=PostMessageW(st.owner_hwnd,crate::window::WM_GLINT_REBUILD_SEARCH,WPARAM(0),LPARAM(0));}return false;},
        Action::SetQuickSearchLimit(n)=>{st.config.basic.quick_search_limit=n.clamp(4,40);},
        Action::Exit=>{unsafe {let _=PostMessageW(st.owner_hwnd,WM_CLOSE,WPARAM(0),LPARAM(0));}return false;},
        Action::EditHotkey(kind)=>{begin_edit(st,EditTarget::Hotkey(kind),String::new());return false;},
        Action::ClearHotkey(kind)=>{let _=st.config.set_hotkey(HotkeyBinding{kind,key:0,modifiers:0});},
        Action::EditColor(target)=>{
            if let Some(anchor)=st.hits.iter().find(|h|h.action==SettingAction::Basic(action)).map(|h|h.rect) {
                super::hsv_picker::open_picker(st,target,anchor);
            }
            return false;
        },
        Action::ColorHex(target)=>{
            let text=st.basic_ui.color_picker.as_ref().filter(|p|p.target==target).map(|p|p.pending_hex())
                .unwrap_or_else(||color_text(target,&st.config,&st.basic_ui));
            begin_edit(st,EditTarget::Color(target),text);return false;
        },
        Action::CommitPicker(target)=>{
            let text=st.basic_ui.color_picker.take().filter(|p|p.target==target).map(|p|p.pending_hex())
                .unwrap_or_else(||color_text(target,&st.config,&st.basic_ui));
            return apply_color(st,target,&text);
        },
        Action::PickColor(target,value)=>{st.basic_ui.color_picker=None;let text=preserve_alpha_color(target,value,&st.config,&st.basic_ui);return apply_color(st,target,&text);},
        Action::UndoColor(target)=>{match target {ColorTarget::Agent(p)=>{st.config.agent_colors[p.index()]=None;return true;},ColorTarget::Assistant=>{st.config.assistant_orb_color=None;return true;},ColorTarget::MusicLyric=>{st.config.music.lyric_color=None;return true;},ColorTarget::Monitor(role)=>{st.config.set_monitor_color(role,None);return true;},
            ColorTarget::MonitorWarning=>{st.config.monitor_options.warning_color=None;return true;},ColorTarget::MonitorCritical=>{st.config.monitor_options.critical_color=None;return true;},
            ColorTarget::UsageAppTheme(id)=>{return super::usage::set_app_color(&mut st.config,id,false,None);},
            ColorTarget::UsageAppOffPeak(id)=>{return super::usage::set_app_color(&mut st.config,id,true,None);},_=>{}}
            let text=reset_color_text(target,&st.config);return apply_color(st,target,&text);},
        Action::UndoEffect(i)=>{let mut doc=st.basic_ui.theme(&st.config);let key=THEME_EFFECTS[i].0;
            doc.effects.insert(key.into(),serde_json::json!(st.config.current_theme_document().effect(key)));st.basic_ui.theme_draft=Some(doc);return false;},
        Action::GradientPreset(index)=>if let Some((_,colors))=st.config.clock_gradient_presets().get(index) {st.config.basic.clock_gradient=colors.clone();},
        Action::ToggleAdvanced=>{st.basic_ui.advanced=!st.basic_ui.advanced;return false;},
        Action::ToggleReadability=>{st.basic_ui.readability_open=!st.basic_ui.readability_open;return false;},
        Action::UndoTheme=>{st.basic_ui.theme_draft=None;return false;},
        Action::SaveTheme=>{let doc=st.basic_ui.theme(&st.config);let name=doc.name.clone();st.basic_ui.theme_draft=Some(doc);begin_edit(st,EditTarget::ThemeName(None),name);st.basic_ui.status="输入新主题的名称，Enter 保存，Esc 取消".into();return false;},
        Action::OverwriteTheme=>return overwrite_theme(st),
        Action::RenameTheme(index)=>{if let Some(theme)=st.config.basic.own_themes.get(index) && theme.resolve_with(&st.config.basic.own_themes).is_ok_and(|d|d.file_error.is_none()) {
            let name=theme.name.clone();begin_edit(st,EditTarget::ThemeName(Some(index)),name);}return false;},
        Action::ImportTheme=>return import_theme(st),Action::ExportTheme=>{export_theme(st);return false;},
        Action::ChooseOwnTheme(index)=>{if let Some(id)=st.config.basic.own_themes.get(index).map(|theme|theme.id.clone()){return st.basic_ui.switch_theme(&mut st.config,&id);}},
        Action::RemoveTheme(index)=>{if let Some(theme)=st.config.basic.own_themes.get(index).cloned(){
            if let Some(path)=&theme.source_path {if let Err(error)=crate::settings_files::delete_theme(path){st.basic_ui.status=format!("未删除主题：{error}");return false;}}
            st.config.basic.own_themes.remove(index);st.basic_ui.theme_drafts.remove(&theme.id);
            if st.config.basic.panel_theme_id==theme.id {st.config.choose_builtin_theme(ThemeKind::Dark);st.basic_ui.theme_draft=None;}
        }},
        Action::OpenThemeFile=>{if let Some(path)=st.config.current_theme_document().source_path {SystemControls::open_uri(&path.to_string_lossy());}return false;},
        Action::OpenThemeSource=>{let source=st.config.current_theme_document().homepage;if source.starts_with("https://"){SystemControls::open_uri(&source);}return false;},
        Action::OpenThemeFolder=>{let folder=GlintConfig::data_dir().join("themes");if let Err(error)=std::fs::create_dir_all(&folder){st.basic_ui.status=error.to_string();}
            else{SystemControls::open_uri(&folder.to_string_lossy());}return false;},
        Action::ReloadThemes=>{let mut folder=crate::settings_files::ThemeFolder::default();let changed=folder.refresh(&mut st.config,true);st.basic_ui.theme_errors=folder.errors;st.basic_ui.status="主题文件已重新读取".into();return changed;},
        Action::AddApp(avoid)=>{open_apps(st,if avoid{AppTarget::Avoid}else{AppTarget::WindowRule},action);return false;},
        Action::ChooseRunningApp(target,index)=>{if let Some(app)=st.basic_ui.apps.get(index).cloned(){return add_app(st,target,AppRule{name:app.name,path:app.path,..Default::default()});}return false;},
        Action::BrowseApp(target)=>{if let Some(path)=crate::settings_files::choose_application(st.hwnd){
            let name=path.file_stem().unwrap_or_default().to_string_lossy().into_owned();return add_app(st,target,AppRule{name,path:path.to_string_lossy().into_owned(),..Default::default()});}return false;},
        Action::ManualApp(target)=>{begin_edit(st,if target==AppTarget::ProfileRule{EditTarget::AddProfileRule}else{EditTarget::AddApp(target==AppTarget::Avoid)},String::new());return false;},
        Action::RemoveApp(avoid,index)=>{let list=if avoid{&mut st.config.basic.avoid_apps}else{&mut st.config.basic.fullscreen_rules};if index<list.len(){list.remove(index);}},
        Action::ToggleAvoidApp(index)=>if let Some(app)=st.config.basic.avoid_apps.get_mut(index){app.enabled=!app.enabled;},
        Action::ToggleRules=>{st.basic_ui.show_rules=!st.basic_ui.show_rules;return false;},
        Action::NewProfile(defaults)=>{if let Some(id)=st.config.create_profile(defaults){let index=st.config.basic.profiles.iter().position(|p|p.id==id).unwrap();
            begin_edit(st,EditTarget::ProfileName(index),st.config.basic.profiles[index].name.clone());}},
        Action::ActivateProfile(index)=>{if let Some(id)=st.config.basic.profiles.get(index).map(|p|p.id){st.config.update_current_profile();st.config.activate_profile(id);}},
        Action::RenameProfile(index)=>{if let Some(profile)=st.config.basic.profiles.get(index){begin_edit(st,EditTarget::ProfileName(index),profile.name.clone());}return false;},
        Action::CopyProfile(index)=>if let Some(id)=st.config.basic.profiles.get(index).map(|p|p.id){st.config.duplicate_profile(id);},
        Action::RemoveProfile(index)=>{if let Some(id)=st.config.basic.profiles.get(index).map(|p|p.id){return st.config.remove_profile(id);}},
        Action::DisplayShown(index)=>{if let Some(display)=st.basic_ui.displays.get(index){let id=display.id.clone();
            let currently=st.config.basic.displays.iter().any(|p|p.id==id&&p.shown);
            if currently&&st.config.basic.displays.iter().filter(|d|d.shown&&d.id!=id).count()==0 {st.basic_ui.status="至少要有一台显示器显示面板。".into();return false;}
            if let Some(pref)=st.config.basic.displays.iter_mut().find(|p|p.id==id){pref.shown=!pref.shown;}
            else {st.config.basic.displays.push(glint_core::DisplayPreference {id,name:display.name.clone(),shown:true,profile_id:None});}
        }},
        Action::RemoveDisplay(index)=>{if index<st.config.basic.displays.len(){st.config.basic.displays.remove(index);}},
        Action::AddProfileRule=>{open_apps(st,AppTarget::ProfileRule,action);return false;},
        Action::RemoveProfileRule(index)=>if index<st.config.basic.profile_rules.len(){st.config.basic.profile_rules.remove(index);},
        Action::ToggleProfileRule(index)=>if let Some(rule)=st.config.basic.profile_rules.get_mut(index){rule.app.enabled=!rule.app.enabled;},
        Action::ExpandRule(id)=>{if !st.basic_ui.open_rules.remove(&id){st.basic_ui.open_rules.insert(id);}return false;},
    }
    st.config.normalize_limits();true
}

fn edit_action(target:EditTarget)->SettingAction {
    match target {EditTarget::Number(id)=>SettingAction::BeginNumberEdit(id),EditTarget::Hotkey(kind)=>SettingAction::Basic(Action::EditHotkey(kind)),
        EditTarget::Color(target)=>SettingAction::Basic(Action::ColorHex(target)),EditTarget::ProfileName(index)=>SettingAction::Basic(Action::RenameProfile(index)),
        EditTarget::AddApp(avoid)=>SettingAction::Basic(Action::AddApp(avoid)),EditTarget::AddProfileRule=>SettingAction::Basic(Action::AddProfileRule),
        EditTarget::ThemeName(index)=>SettingAction::Basic(index.map_or(Action::SaveTheme,Action::RenameTheme)),
        EditTarget::Usage(u)=>super::usage::edit_action(u)}
}
fn edit_hit_rect(target:EditTarget,hits:&[HitZone])->Option<RectF> {
    let action=edit_action(target);let mut matching=hits.iter().filter(|h|h.action==action);
    // The eyedropper and HEX field share an action, but the native EDIT belongs
    // in the wide text field, never inside a 32 DIP icon.
    if matches!(target,EditTarget::Color(_)){matching.max_by(|a,b|a.rect.w.total_cmp(&b.rect.w)).map(|h|h.rect)}
    else{matching.next().map(|h|h.rect)}
}
pub(super) fn edit_rect(edit:&Edit,hits:&[HitZone])->Option<RectF> {edit_hit_rect(edit.target,hits)}
pub(super) fn visible_reload_changed(old:&GlintConfig,new:&GlintConfig)->bool {
    let value=|cfg:&GlintConfig|{let mut v=serde_json::to_value(cfg).unwrap_or_default();
        // Saving a slider updates the current profile's stored values. Those aren't
        // another edit: don't interrupt the same pointer gesture on its own save echo.
        if let Some(profiles)=v.get_mut("basic").and_then(|v|v.get_mut("profiles")).and_then(|v|v.as_array_mut()){
            for profile in profiles{if let Some(profile)=profile.as_object_mut(){profile.remove("values");}}
        }v};
    value(old)!=value(new)||old.current_theme_document().file_error!=new.current_theme_document().file_error
}
/// Remap identity-bearing fields before an external reload replaces the list.
/// Other profile-scoped fields are cancelled if their scope or collapsed style changed.
pub(super) fn remap_edit(edit:&mut Edit,old:&GlintConfig,new:&GlintConfig)->bool {
    let scope=|c:&GlintConfig|c.runtime_scope.as_ref().and_then(|s|s.profile_id).or(c.basic.current_profile);
    let same_scope=scope(old)==scope(new);
    let same_theme=old.current_theme_document().id==new.current_theme_document().id;
    match edit.target {
        EditTarget::ProfileName(index)=>{let Some(id)=old.basic.profiles.get(index).map(|p|p.id)else{return false;};
            let Some(index)=new.basic.profiles.iter().position(|p|p.id==id)else{return false;};edit.target=EditTarget::ProfileName(index);true},
        EditTarget::ThemeName(Some(index))=>{let Some(id)=old.basic.own_themes.get(index).map(|d|&d.id)else{return false;};
            let Some(index)=new.basic.own_themes.iter().position(|d|&d.id==id)else{return false;};
            if !new.basic.own_themes[index].resolve_with(&new.basic.own_themes).is_ok_and(|d|d.file_error.is_none()){return false;}
            edit.target=EditTarget::ThemeName(Some(index));true},
        EditTarget::ThemeName(None)|EditTarget::Color(ColorTarget::Theme(_)|ColorTarget::App(_)|ColorTarget::Seed(_))|
        EditTarget::Number(SliderId::Basic(Number::ThemeEffect(_)))=>same_theme&&new.current_theme_document().file_error.is_none(),
        EditTarget::Color(ColorTarget::Device(index,field))=>{
            if !same_scope{return false;}
            let Some(name)=old.device_prefs.get(index).map(|p|&p.name)else{return false;};
            let Some(index)=new.device_prefs.iter().position(|p|p.name.eq_ignore_ascii_case(name))else{return false;};
            edit.target=EditTarget::Color(ColorTarget::Device(index,field));true},
        EditTarget::Color(ColorTarget::Wave|ColorTarget::MusicLyric|ColorTarget::Agent(_)|ColorTarget::Assistant)=>same_scope,
        EditTarget::Color(ColorTarget::Monitor(_)|ColorTarget::MonitorWarning|ColorTarget::MonitorCritical)=>same_scope,
        EditTarget::Color(ColorTarget::Gradient(index))=>same_scope&&same_theme&&index<new.basic.clock_gradient.len(),
        EditTarget::Color(_)=>same_scope&&same_theme,
        EditTarget::Number(SliderId::CollapsedWidth|SliderId::CollapsedHeight|SliderId::TopMargin|SliderId::HorizontalOffset|
            SliderId::Basic(Number::LineThickness))=>same_scope&&old.compact_style==new.compact_style,
        EditTarget::Number(_)|EditTarget::AddApp(_)=>same_scope,
        EditTarget::Hotkey(_)|EditTarget::AddProfileRule|EditTarget::Usage(_)=>true,
    }
}
pub(super) fn begin_edit(st:&mut SettingsState,target:EditTarget,text:String) {
    finish_edit(st,false);
    let rect=edit_hit_rect(target,&st.hits).unwrap_or(RectF::new(400.0,40.0,220.0,30.0));
    let limits=if let EditTarget::Number(id)=target{st.sliders.iter().find(|s|s.kind==id).copied()}else{None};
    st.basic_ui.edit=Some(Edit{target,text,rect,select_all:true,limits,held_modifiers:0});
    st.basic_ui.bring_edit_into_view=true;
    if matches!(target,EditTarget::Hotkey(_)){unsafe {
        let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(st.hwnd);
        let _=PostMessageW(st.owner_hwnd,crate::window::WM_GLINT_HOTKEY_RECORDING,WPARAM(1),LPARAM(0));}}
}
fn color_text(target:ColorTarget,cfg:&GlintConfig,ui:&UiState)->String {
    match target {ColorTarget::Clock=>format!("#{:06X}",cfg.clock_color_hex),ColorTarget::Gradient(i)=>format!("#{:06X}",cfg.basic.clock_gradient.get(i).copied().unwrap_or(0xFFFFFF)),
        ColorTarget::Monitor(role)=>format!("#{:06X}",super::monitor::role_color(cfg,ui,role)),
        ColorTarget::MonitorWarning=>format!("#{:06X}",cfg.monitor_options.warning_color.unwrap_or_else(||{let c=ui.theme(cfg).palette().warning;((c.r*255.0).round() as u32)<<16|((c.g*255.0).round() as u32)<<8|(c.b*255.0).round() as u32})),
        ColorTarget::MonitorCritical=>format!("#{:06X}",cfg.monitor_options.critical_color.unwrap_or_else(||{let c=ui.theme(cfg).palette().critical;((c.r*255.0).round() as u32)<<16|((c.g*255.0).round() as u32)<<8|(c.b*255.0).round() as u32})),
        ColorTarget::Agent(p)=>{let c=cfg.agent_color(p);format!("#{:06X}",((c.r*255.0).round() as u32)<<16|((c.g*255.0).round() as u32)<<8|(c.b*255.0).round() as u32)},
        ColorTarget::Assistant=>format!("#{:06X}",cfg.assistant_orb_color.unwrap_or(0x3898FF)),
        ColorTarget::Wave=>format!("#{:06X}",cfg.wave_color_hex),
        ColorTarget::MusicLyric=>{let c=cfg.panel_palette().text_primary;format!("#{:06X}",cfg.music.lyric_color.unwrap_or(((c.r*255.0) as u32)<<16|((c.g*255.0) as u32)<<8|(c.b*255.0) as u32))},
        ColorTarget::UsageAppTheme(id)=>super::usage::app_color_hex(cfg,id,false),
        ColorTarget::UsageAppOffPeak(id)=>super::usage::app_color_hex(cfg,id,true),
        ColorTarget::Device(i,field)=>cfg.device_prefs.get(i).map(|p|format!("#{:06X}",device_color_value(p,field))).unwrap_or_else(||"#FFFFFF".into()),
        _=>{let doc=ui.theme(cfg).resolved();match target {
            ColorTarget::Theme(i)=>if i==37{doc.colors.get("bubbleBorder").cloned()}else{THEME_COLOR_KEYS.get(i).and_then(|(key,_,_)|doc.colors.get(*key)).cloned()},
            ColorTarget::App(i)=>THEME_APP_KEYS.get(i).and_then(|(key,_)|doc.apps.get(*key)).cloned(),
            ColorTarget::Seed(i)=>["surface","textPrimary","accent"].get(i as usize).and_then(|key|doc.colors.get(*key)).cloned(),_=>None
        }.unwrap_or_else(||"#FFFFFF".into())}
    }
}
pub(super) fn finish_edit(st:&mut SettingsState,accept:bool)->bool {
    let Some(mut edit)=st.basic_ui.edit.take() else{st.native_entry=None;return false;};
    if let Some(editor)=st.native_entry.take(){edit.text=editor.text();drop(editor);}
    if matches!(edit.target,EditTarget::Hotkey(_)){unsafe {let _=PostMessageW(st.owner_hwnd,crate::window::WM_GLINT_HOTKEY_RECORDING,WPARAM(0),LPARAM(0));}}
    if !accept{return false;}
    let text=edit.text.trim();match edit.target {
        EditTarget::Number(id)=>{let Ok(value)=text.parse::<f32>() else{st.basic_ui.status="请输入有效数字，已保留原值".into();return false;};
            if !value.is_finite(){st.basic_ui.status="数值必须是有限数字".into();return false;}
            let value=edit.limits.map_or(value,|s|((value/s.step).round()*s.step).clamp(s.min,s.max));
            apply_setting_action(st,slider_action(id,value))},
        EditTarget::Color(target)=>{st.popup=None;st.basic_ui.color_picker=None;apply_color(st,target,text)},
        EditTarget::ProfileName(index)=>{let name:String=text.chars().take(40).collect();if name.is_empty(){st.basic_ui.status="配置名称不能为空".into();return false;}
            if let Some(profile)=st.config.basic.profiles.get_mut(index){profile.name=name;true}else{false}},
        EditTarget::ThemeName(index)=>{
            let name:String=text.chars().take(40).collect();if name.is_empty(){st.basic_ui.status="主题名称不能为空".into();return false;}
            if let Some(index)=index {let Some(mut doc)=st.config.basic.own_themes.get(index).cloned()else{return false;};
                if !doc.resolve_with(&st.config.basic.own_themes).is_ok_and(|d|d.file_error.is_none()){st.basic_ui.status="请先修正主题文件，未修改原文件".into();return false;}
                doc.name=name.clone();doc.name_en=name;
                let path=doc.source_path.clone().unwrap_or_else(||GlintConfig::data_dir().join("themes").join(format!("{}.json",doc.id)));
                if let Err(error)=crate::settings_files::write_theme(&path,&doc){st.basic_ui.status=format!("重命名失败：{error}");return false;}
                doc.cached_file=path.file_name().map(|n|n.to_string_lossy().into_owned());doc.source_path=Some(path);
                if let Some(draft)=st.basic_ui.theme_draft.as_mut() && draft.id==doc.id{draft.name=doc.name.clone();draft.name_en=doc.name_en.clone();}
                if let Some(draft)=st.basic_ui.theme_drafts.get_mut(&doc.id){draft.name=doc.name.clone();draft.name_en=doc.name_en.clone();}
                st.config.basic.own_themes[index]=doc;st.config.active_theme=None;true
            } else {save_theme(st,&name)}
        },
        EditTarget::AddApp(avoid)=>{if text.is_empty(){return false;}let path=if text.contains('\\')||text.contains('/') {text.to_string()}else{String::new()};
            let name=std::path::Path::new(text).file_stem().unwrap_or_default().to_string_lossy().into_owned();
            add_app(st,if avoid{AppTarget::Avoid}else{AppTarget::WindowRule},AppRule{name,path,..Default::default()})},
        EditTarget::AddProfileRule=>{if text.is_empty(){return false;}
            let name=std::path::Path::new(text).file_stem().unwrap_or_default().to_string_lossy().into_owned();
            add_app(st,AppTarget::ProfileRule,AppRule{name,path:if text.contains('\\')||text.contains('/'){text.into()}else{String::new()},..Default::default()})},
        EditTarget::Usage(u)=>super::usage::commit_edit(st,u,text),
        EditTarget::Hotkey(_)=>false,
    }
}

pub(super) fn record_hotkey(st:&mut SettingsState,key:u16,pressed:bool)->bool {
    let Some(Edit{target:EditTarget::Hotkey(kind),..})=st.basic_ui.edit.as_ref() else{return false;};let kind=*kind;
    let modifiers=crate::hotkey::current_modifiers();
    let modifier=matches!(key,0x10..=0x12|0x5B|0x5C|0xA0..=0xA5);
    let edit=st.basic_ui.edit.as_mut().unwrap();
    if modifier {
        edit.text=if modifiers==0{String::new()}else{HotkeyBinding{kind:HotkeyKind::Move,key:0,modifiers}.display().trim_end_matches(" + 方向键").to_string()+"…"};
    }
    let Some(result)=glint_core::basic_settings::record_hotkey_binding(kind,&mut edit.held_modifiers,key,pressed,modifiers)else{return false;};
    match result.and_then(|binding|st.config.set_hotkey(binding)){Ok(())=>{finish_edit(st,false);true},Err(error)=>{st.basic_ui.status=error;false}}
}

pub(super) fn load_fonts(ui:&mut UiState) {
    if ui.font_names.len()>1 {return;}
    unsafe {if let Ok(factory)=DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) {
        let mut collection=None;
        if factory.GetSystemFontCollection(&mut collection,false).is_ok() && let Some(collection)=collection {
            for i in 0..collection.GetFontFamilyCount(){if let Ok(family)=collection.GetFontFamily(i){if let Ok(names)=family.GetFamilyNames(){
                if let Ok(length)=names.GetStringLength(0){let mut value=vec![0u16;length as usize+1];if names.GetString(0,&mut value).is_ok(){ui.font_names.push(String::from_utf16_lossy(&value[..length as usize]));}}
            }}}
        }
    }}
    ui.font_names[1..].sort_by_cached_key(|s|s.to_lowercase());ui.font_names.dedup();
}

fn open_apps(st:&mut SettingsState,target:AppTarget,action:Action) {
    st.basic_ui.apps=crate::screen_policy::running_apps();
    st.basic_ui.apps.retain(|a|!a.name.is_empty()&&!a.name.eq_ignore_ascii_case("glint"));
    st.basic_ui.apps.sort_by_cached_key(|a|a.name.to_lowercase());
    st.basic_ui.apps.dedup_by(|a,b|a.name.eq_ignore_ascii_case(&b.name)&&a.path.eq_ignore_ascii_case(&b.path));
    st.basic_ui.popup_scroll=0;
    st.popup=st.hits.iter().find(|h|h.action==SettingAction::Basic(action)).map(|h|Popup{anchor:RectF{w:260.0,..h.rect},kind:PopupKind::Choice(ChoiceId::Basic(Choice::AppPicker(target)))});
}
fn add_app(st:&mut SettingsState,target:AppTarget,app:AppRule)->bool {
    if app.name.trim().is_empty(){st.basic_ui.status="请输入应用名称或选择程序".into();return false;}
    if target==AppTarget::ProfileRule {
        if st.config.basic.profile_rules.len()>=32{return false;}
        let id=st.config.basic.profile_rules.iter().map(|r|r.id).max().unwrap_or(0)+1;
        st.config.basic.profile_rules.push(glint_core::ProfileRule{id,app,while_running:true,profile_id:0,..Default::default()});
        st.basic_ui.open_rules.insert(id);true
    } else {
        let list=if target==AppTarget::Avoid{&mut st.config.basic.avoid_apps}else{&mut st.config.basic.fullscreen_rules};
        if list.iter().any(|a|a.name.eq_ignore_ascii_case(&app.name)&&a.path.eq_ignore_ascii_case(&app.path)){st.basic_ui.status="这个应用已在列表中".into();false}
        else{list.push(app);true}
    }
}

pub(super) fn color_text_for(target:ColorTarget,cfg:&GlintConfig,ui:&UiState)->String {color_text(target,cfg,ui)}
fn preserve_alpha_color(target:ColorTarget,value:u32,cfg:&GlintConfig,ui:&UiState)->String {
    let value=value&0xFFFFFF;
    if target.supports_alpha() {
        let text=color_text(target,cfg,ui);
        let alpha=glint_core::parse_theme_color(&text).map_or(255,|c|(c.a*255.0).round() as u32);
        if alpha<255||text.trim_start_matches('#').len()==8{return format!("#{alpha:02X}{value:06X}");}
    }
    format!("#{value:06X}")
}
fn apply_color(st:&mut SettingsState,target:ColorTarget,text:&str)->bool {
    match set_color(&mut st.config,&mut st.basic_ui,target,text) {
        Ok(changed)=>changed,Err(error)=>{st.basic_ui.status=error;false}
    }
}
fn device_color_value(pref:&glint_core::DevicePref,field:DeviceColor)->u32 {
    match field{DeviceColor::Normal=>pref.color_hex,DeviceColor::Charge=>pref.charge_hex,DeviceColor::Warning=>pref.warn_hex,DeviceColor::Critical=>pref.low_hex}
}
fn reset_color_text(target:ColorTarget,cfg:&GlintConfig)->String {
    if target.is_theme(){return color_text(target,cfg,&UiState::default());}
    if let ColorTarget::Device(_,field)=target{return format!("#{:06X}",device_color_value(&glint_core::DevicePref::new_default(""),field));}
    color_text(target,&GlintConfig::default(),&UiState::default())
}
/// Runtime colors apply immediately; theme colors remain in the existing draft.
/// RGB-only targets explicitly reject ARGB instead of silently discarding alpha.
fn set_color(cfg:&mut GlintConfig,ui:&mut UiState,target:ColorTarget,text:&str)->Result<bool,String> {
    if !target.valid(cfg){return Err("颜色对应的项目已不存在，未修改其他项目".into());}
    if target.is_theme()&&cfg.current_theme_document().file_error.is_some(){return Err("请先修正主题文件，未修改原文件".into());}
    let error=if target.supports_alpha(){"颜色应为 #RRGGBB 或 #AARRGGBB"}else{"此项颜色应为 #RRGGBB，不支持透明度"};
    let Some(color)=glint_core::parse_theme_color(text)else{return Err(error.into());};
    if !target.supports_alpha()&&text.trim().trim_start_matches('#').len()!=6{return Err(error.into());}
    let hex=((color.r*255.0).round() as u32)<<16|((color.g*255.0).round() as u32)<<8|(color.b*255.0).round() as u32;
    let normalized=if text.trim().trim_start_matches('#').len()==8{format!("#{:02X}{hex:06X}",(color.a*255.0).round() as u32)}else{format!("#{hex:06X}")};
    match target {
        ColorTarget::Clock=>{cfg.clock_color_hex=hex;cfg.basic.clock_color_mode=ClockColorMode::Custom;Ok(true)},
        ColorTarget::Gradient(index)=>{cfg.basic.clock_gradient[index]=hex;Ok(true)},
        ColorTarget::Agent(p)=>{cfg.agent_colors[p.index()]=Some(hex);Ok(true)},
        ColorTarget::Assistant=>{cfg.assistant_orb_color=Some(hex);Ok(true)},
        ColorTarget::Wave=>{cfg.wave_color_hex=hex;Ok(true)},
        ColorTarget::MusicLyric=>{cfg.music.lyric_color=Some(hex);Ok(true)},
        ColorTarget::Monitor(role)=>{cfg.set_monitor_color(role,Some(hex));Ok(true)},
        ColorTarget::MonitorWarning=>{cfg.monitor_options.warning_color=Some(hex);Ok(true)},
        ColorTarget::MonitorCritical=>{cfg.monitor_options.critical_color=Some(hex);Ok(true)},
        ColorTarget::UsageAppTheme(id)=>Ok(super::usage::set_app_color(cfg,id,false,Some(hex))),
        ColorTarget::UsageAppOffPeak(id)=>Ok(super::usage::set_app_color(cfg,id,true,Some(hex))),
        ColorTarget::Device(index,field)=>{let pref=&mut cfg.device_prefs[index];match field{
            DeviceColor::Normal=>pref.color_hex=hex,DeviceColor::Charge=>pref.charge_hex=hex,
            DeviceColor::Warning=>pref.warn_hex=hex,DeviceColor::Critical=>pref.low_hex=hex}Ok(true)},
        _=>{let mut doc=ui.theme(cfg);match target {
            ColorTarget::Theme(i)=>{doc.colors.insert(if i==37{"bubbleBorder"}else{THEME_COLOR_KEYS[i].0}.into(),normalized);},
            ColorTarget::App(i)=>{doc.apps.insert(THEME_APP_KEYS[i].0.into(),normalized);},
            ColorTarget::Seed(i)=>{let key=["surface","textPrimary","accent"][i as usize];doc.derive_seed(key,color);
                // Seed derivation intentionally computes opaque related tokens, but
                // the selected seed itself must retain its explicit transparency.
                doc.colors.insert(key.into(),normalized);},_=>{}
        }ui.theme_draft=Some(doc);Ok(false)}
    }
}
fn unique_theme_id(name:&str,cfg:&GlintConfig)->String {
    let clean=crate::settings_files::normalize_theme_id(name);
    let base=if clean.is_empty()||matches!(clean.as_str(),"dark"|"light"|"glass"){format!("custom-{}",std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis())}else{clean};
    let mut id=base.clone();let mut i=2;
    while cfg.basic.own_themes.iter().any(|d|d.id==id)||GlintConfig::data_dir().join("themes").join(format!("{id}.json")).exists() {id=format!("{base}-{i}");i+=1;}id
}
fn save_theme(st:&mut SettingsState,name:&str)->bool {
    let Some(mut doc)=st.basic_ui.theme_draft.clone()else{return false;};
    // The draft is flattened consistently: no stale parent plus half-flattened overrides.
    doc.id=unique_theme_id(name,&st.config);doc.name=name.into();doc.name_en=name.into();doc.extends=String::new();doc.include_clock_choice(&st.config);
    let path=GlintConfig::data_dir().join("themes").join(format!("{}.json",doc.id));
    if let Err(error)=crate::settings_files::write_theme(&path,&doc){st.basic_ui.status=format!("保存主题失败：{error}");return false;}
    let id=doc.id.clone();doc.cached_file=path.file_name().map(|n|n.to_string_lossy().into_owned());doc.source_path=Some(path);st.config.basic.own_themes.push(doc);
    st.basic_ui.theme_draft=None;st.config.choose_theme_id(&id);st.basic_ui.status="主题已保存并应用".into();true
}
fn overwrite_theme(st:&mut SettingsState)->bool {
    let Some(mut doc)=st.basic_ui.theme_draft.clone()else{return false;};let current=st.config.current_theme_document();
    let Some(path)=current.source_path else{return false;};doc.id=current.id.clone();doc.extends=String::new();doc.include_clock_choice(&st.config);
    if let Err(error)=crate::settings_files::write_theme(&path,&doc){st.basic_ui.status=format!("未覆盖主题：{error}");return false;}
    doc.cached_file=path.file_name().map(|n|n.to_string_lossy().into_owned());doc.source_path=Some(path);if let Some(old)=st.config.basic.own_themes.iter_mut().find(|d|d.id==doc.id){*old=doc;}
    st.basic_ui.theme_draft=None;st.config.active_theme=None;st.config.theme=st.config.current_theme_document().kind();st.basic_ui.status="主题修改已保存".into();true
}
fn import_theme(st:&mut SettingsState)->bool {
    let Some(path)=crate::settings_files::choose_json_file(st.hwnd,&st.config.language,false)else{return false;};
    let result=std::fs::read_to_string(&path).map_err(|e|e.to_string()).and_then(|text|crate::settings_files::parse_theme_document(&text));
    match result {Ok(mut doc)=>{
        doc.id=unique_theme_id(if doc.id.is_empty(){&doc.name}else{&doc.id},&st.config);
        if let Err(error)=doc.resolve_with(&st.config.basic.own_themes){st.basic_ui.status=format!("未导入：{error}");return false;}
        let path=GlintConfig::data_dir().join("themes").join(format!("{}.json",doc.id));
        if let Err(error)=crate::settings_files::write_theme(&path,&doc){st.basic_ui.status=format!("未导入：{error}");return false;}
        let id=doc.id.clone();doc.cached_file=path.file_name().map(|n|n.to_string_lossy().into_owned());doc.source_path=Some(path);st.config.basic.own_themes.push(doc);
        st.basic_ui.switch_theme(&mut st.config,&id);st.basic_ui.status="主题已导入并应用".into();true
    },Err(error)=>{st.basic_ui.status=format!("未导入：{error}");false}}
}
fn export_theme(st:&mut SettingsState) {
    let Some(path)=crate::settings_files::choose_json_file(st.hwnd,&st.config.language,true)else{return;};let mut doc=st.basic_ui.theme(&st.config);doc.include_clock_choice(&st.config);
    match crate::settings_files::write_theme(&path,&doc) {
        Ok(())=>st.basic_ui.status="主题已导出".into(),Err(error)=>st.basic_ui.status=format!("导出失败：{error}")
    }
}

#[cfg(test)]mod tests {
    use super::*;
    fn editor(target:EditTarget)->Edit{Edit{target,text:"输入了一半".into(),rect:RectF::new(0.0,0.0,100.0,30.0),select_all:false,limits:None,held_modifiers:0}}
    #[test]fn presets_preserve_alpha_for_tokens_apps_and_seeds_without_applying_the_draft(){
        for (target,key,app) in [(ColorTarget::Theme(37),"bubbleBorder",false),(ColorTarget::App(0),"claude",true),
            (ColorTarget::Seed(0),"surface",false),(ColorTarget::Seed(1),"textPrimary",false),(ColorTarget::Seed(2),"accent",false)] {
            let mut cfg=GlintConfig::default();let before=serde_json::to_value(&cfg).unwrap();let mut ui=UiState::default();
            let mut doc=cfg.current_theme_document();if app{doc.apps.insert(key.into(),"#66112233".into());}else{doc.colors.insert(key.into(),"#66112233".into());}
            ui.theme_draft=Some(doc);
            let text=preserve_alpha_color(target,0xABCDEF,&cfg,&ui);assert_eq!(text,"#66ABCDEF");
            assert!(!set_color(&mut cfg,&mut ui,target,&text).unwrap());
            assert_eq!(color_text(target,&cfg,&ui),"#66ABCDEF");
            assert_eq!(serde_json::to_value(&cfg).unwrap(),before);
        }
    }
    #[test]fn rgb_only_colors_reject_alpha_and_invalid_values_without_changing_settings(){
        let mut cfg=GlintConfig::default();cfg.device_prefs.push(glint_core::DevicePref::new_default("Fixture headset"));
        let before=serde_json::to_value(&cfg).unwrap();let mut ui=UiState::default();
        for target in [ColorTarget::Clock,ColorTarget::Wave,ColorTarget::Gradient(0),ColorTarget::Device(0,DeviceColor::Normal)] {
            for text in ["#80112233","#FF112233","#GGHHII","#12"] {assert!(set_color(&mut cfg,&mut ui,target,text).is_err());}
        }
        assert_eq!(serde_json::to_value(&cfg).unwrap(),before);assert!(ui.theme_draft.is_none());
        assert!(set_color(&mut cfg,&mut ui,ColorTarget::Device(99,DeviceColor::Normal),"#112233").is_err());
        assert!(set_color(&mut cfg,&mut ui,ColorTarget::Theme(999),"#112233").is_err());
    }
    #[test]fn device_color_entry_tracks_identity_across_reordering_and_never_edits_a_replacement(){
        let mut old=GlintConfig::default();old.device_prefs=vec![glint_core::DevicePref::new_default("Headset A"),glint_core::DevicePref::new_default("Mouse B")];
        let mut edit=editor(EditTarget::Color(ColorTarget::Device(0,DeviceColor::Charge)));let mut new=old.clone();new.device_prefs.reverse();
        assert!(remap_edit(&mut edit,&old,&new));assert!(edit.target==EditTarget::Color(ColorTarget::Device(1,DeviceColor::Charge)));
        assert_eq!(edit.text,"输入了一半");let old=new.clone();new.device_prefs.remove(1);
        assert!(!remap_edit(&mut edit,&old,&new));assert_eq!(new.device_prefs[0].name,"Mouse B");
    }
    #[test]fn color_input_is_placed_in_the_hex_field_not_the_eyedropper(){
        let target=ColorTarget::Wave;let action=SettingAction::Basic(Action::ColorHex(target));
        let field=RectF::new(500.0,340.0,168.0,28.0);
        let hits=vec![HitZone{rect:RectF::new(700.0,280.0,32.0,32.0),action,in_sidebar:false},HitZone{rect:field,action,in_sidebar:false}];
        assert_eq!(edit_rect(&editor(EditTarget::Color(target)),&hits),Some(field));
    }
    #[test]fn runtime_color_changes_remain_independent_and_reset_to_reference_defaults(){
        let mut cfg=GlintConfig::default();cfg.device_prefs.push(glint_core::DevicePref::new_default("Fixture"));let mut ui=UiState::default();
        let clock=cfg.clock_color_hex;let gradient=cfg.basic.clock_gradient.clone();
        assert!(set_color(&mut cfg,&mut ui,ColorTarget::Wave,"#ABCDEF").unwrap());
        assert_eq!(cfg.wave_color_hex,0xABCDEF);assert_eq!(cfg.clock_color_hex,clock);assert_eq!(cfg.basic.clock_gradient,gradient);
        assert!(set_color(&mut cfg,&mut ui,ColorTarget::Device(0,DeviceColor::Warning),"#123456").unwrap());
        assert_eq!(cfg.device_prefs[0].warn_hex,0x123456);assert_eq!(cfg.device_prefs[0].color_hex,0x30D158);
        let reset=reset_color_text(ColorTarget::Device(0,DeviceColor::Warning),&cfg);assert_eq!(reset,"#E2C275");
        assert!(set_color(&mut cfg,&mut ui,ColorTarget::Device(0,DeviceColor::Warning),&reset).unwrap());
        assert_eq!(cfg.device_prefs[0].warn_hex,0xE2C275);assert!(ui.theme_draft.is_none());
    }
    #[test]fn profile_name_survives_reordering_but_never_edits_a_replacement(){
        let mut old=GlintConfig::default();let a=old.create_profile(false).unwrap();let b=old.create_profile(true).unwrap();
        let index=old.basic.profiles.iter().position(|p|p.id==a).unwrap();let mut edit=editor(EditTarget::ProfileName(index));let mut new=old.clone();new.basic.profiles.reverse();
        assert!(remap_edit(&mut edit,&old,&new));let EditTarget::ProfileName(index)=edit.target else{panic!("profile target changed");};
        assert_eq!(new.basic.profiles[index].id,a);assert_eq!(edit.text,"输入了一半");
        let old=new.clone();new.basic.profiles.retain(|p|p.id!=a);assert!(!remap_edit(&mut edit,&old,&new));assert!(new.basic.profiles.iter().any(|p|p.id==b));
    }
    #[test]fn theme_name_uses_identity_and_broken_files_stop_active_editors(){
        let mut old=GlintConfig::default();let theme=|id:&str|PanelThemeDocument{id:id.into(),name:id.into(),..Default::default()};
        old.basic.own_themes=vec![theme("a"),theme("b")];let mut edit=editor(EditTarget::ThemeName(Some(0)));let mut new=old.clone();new.basic.own_themes.reverse();
        assert!(remap_edit(&mut edit,&old,&new));assert!(matches!(edit.target,EditTarget::ThemeName(Some(1))));
        let old=new.clone();new.basic.own_themes[1].file_error=Some("broken".into());assert!(!remap_edit(&mut edit,&old,&new));
        new.basic.panel_theme_id="a".into();let mut color=editor(EditTarget::Color(ColorTarget::Seed(0)));let old=new.clone();assert!(!remap_edit(&mut color,&old,&new));
    }
    #[test]fn style_change_cancels_dimension_entry_and_keeps_global_shortcuts(){
        let old=GlintConfig::default();let mut new=old.clone();new.select_compact_style(CompactStyle::Line);
        assert!(!remap_edit(&mut editor(EditTarget::Number(SliderId::CollapsedWidth)),&old,&new));
        assert!(remap_edit(&mut editor(EditTarget::Hotkey(HotkeyKind::Expand)),&old,&new));
    }
    #[test]fn effect_sliders_keep_percentage_and_dip_ranges_separate(){
        let cfg=GlintConfig::default();let ui=UiState::default();
        assert!((number_value(Number::ThemeEffect(3),&cfg,&ui)-28.0).abs()<0.001);
        for (index,value) in [(0,1.25),(3,28.0),(4,12.0),(5,3.0),(6,12.0)] {
            let action=slider_action(SliderId::Basic(Number::ThemeEffect(index)),value);
            let encoded=if glint_core::theme_settings::theme_effect_is_percent(index){value.round() as i32}else{(value*100.0).round() as i32};
            assert!(action==SettingAction::Basic(Action::SetNumber(Number::ThemeEffect(index),encoded)));
        }
    }
    #[test]fn a_slider_save_echo_keeps_capture_while_a_real_external_edit_cancels_it(){
        let mut old=GlintConfig::default();old.create_profile(false);old.panel_scale_pct=120;
        let mut echo=old.clone();echo.update_current_profile();assert!(!visible_reload_changed(&old,&echo));
        echo.collapse_delay_ms+=50;assert!(visible_reload_changed(&old,&echo));
    }
    #[test]fn size_limits_follow_the_island_display_not_always_the_primary(){
        let g=|left,width,dpi|crate::dpi::MonitorGeometry{monitor_left:left,monitor_top:0,monitor_right:left+width,monitor_bottom:1080,
            work_left:left,work_top:48,work_right:left+width,work_bottom:1080,dpi,scale:dpi as f32/96.0};
        let mut ui=UiState::default();ui.displays=vec![crate::dpi::DisplayInfo{id:"primary".into(),name:"Main".into(),device_name:String::new(),geometry:g(0,1920,96),primary:true},
            crate::dpi::DisplayInfo{id:"secondary".into(),name:"Second".into(),device_name:String::new(),geometry:g(-2560,2560,144),primary:false}];
        ui.reference_display=Some("secondary".into());assert_eq!(ui.display_geometry().dpi,144);assert_eq!(ui.display_geometry().monitor_left,-2560);
        ui.displays.pop();assert_eq!(ui.display_geometry().dpi,96);
    }
    #[test]fn user_profile_and_app_names_are_literal_even_if_they_match_an_interface_label(){
        let mut cfg=GlintConfig::default();cfg.normalize_limits();cfg.basic.profiles[0].name="控制台".into();let mut ui=UiState::default();
        assert!(choice_is_literal(Choice::DisplayProfile(0),&cfg,&ui,1));assert!(!choice_is_literal(Choice::DisplayProfile(0),&cfg,&ui,0));
        ui.apps.push(crate::screen_policy::AppIdentity{name:"控制台".into(),path:String::new()});
        assert!(choice_is_literal(Choice::AppPicker(AppTarget::Avoid),&cfg,&ui,0));assert!(!choice_is_literal(Choice::AppPicker(AppTarget::Avoid),&cfg,&ui,1));
    }
}

#[cfg(test)]mod agent_colors_tests {
 use super::*;
 #[test]fn colors_round_trip_restore_and_reject_alpha_without_touching_other_pages(){let mut cfg=GlintConfig::default();cfg.deepseek_api_key="fixture".into();let mut ui=UiState::default();for p in glint_core::AgentProvider::ALL{let target=ColorTarget::Agent(p);assert!(set_color(&mut cfg,&mut ui,target,"#123456").unwrap());assert_eq!(color_text(target,&cfg,&ui),"#123456");assert!(set_color(&mut cfg,&mut ui,target,"#80123456").is_err());}set_color(&mut cfg,&mut ui,ColorTarget::Assistant,"#ABCDEF").unwrap();let serial=serde_json::to_string(&cfg).unwrap();let copy:GlintConfig=serde_json::from_str(&serial).unwrap();assert_eq!(copy.agent_colors,[Some(0x123456);4]);assert_eq!(copy.assistant_orb_color,Some(0xABCDEF));assert_eq!(copy.deepseek_api_key,"fixture");}
}
