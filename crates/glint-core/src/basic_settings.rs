//! BrimDeck's basic settings contract. Values are in unscaled DIPs, not screenshots' pixels.
//! Reference: CollapsedGeometry.cs, DeckPages.cs, HotkeyText.cs, MemoryModes.cs and Settings.cs.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::{CompactStyle, GlintConfig, PageKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ScreenEdge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EdgeAnchor {
    Screen,
    #[default]
    Taskbar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompactPart { Rings, Music, Monitor, Equalizer, Clock, Transfer, Devices }

impl CompactPart {
    pub const ALL: [Self; 7] = [Self::Rings, Self::Music, Self::Monitor, Self::Equalizer,
        Self::Clock, Self::Transfer, Self::Devices];
    pub fn label(self) -> &'static str {
        match self { Self::Rings => "AI 用量", Self::Music => "音乐", Self::Monitor => "系统监控",
            Self::Equalizer => "律动条", Self::Clock => "时间", Self::Transfer => "文件中转",
            Self::Devices => "设备电量" }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactPartPref { pub part: CompactPart, pub shown: bool }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CollapsedPref {
    pub style: CompactStyle,
    pub edge: ScreenEdge,
    pub anchor: EdgeAnchor,
    pub width: f32,
    pub height: f32,
    pub top: f32,
    pub offset: f32,
    pub auto_width: bool,
    pub parts: Vec<CompactPartPref>,
    /// Individual system readings, in CPU/GPU/memory/network order, saved per shape.
    pub monitor_readings: Option<[bool;4]>,
    /// Full monitor table, also saved per shape; the four legacy switches stay readable.
    pub monitor_table: Option<Vec<crate::CompactMonitorReading>>,
}

impl Default for CollapsedPref { fn default() -> Self { Self::for_style(CompactStyle::Notch) } }
impl CollapsedPref {
    pub fn for_style(style: CompactStyle) -> Self {
        let (width, height, top, anchor) = match style {
            CompactStyle::Notch => (238.0, 32.0, 0.0, EdgeAnchor::Screen),
            CompactStyle::Capsule => (196.0, 32.0, 5.0, EdgeAnchor::Taskbar),
            CompactStyle::Line => (56.0, 4.0, 4.0, EdgeAnchor::Taskbar),
        };
        Self { style, edge: ScreenEdge::Top, anchor, width, height, top, offset: 0.0,
            auto_width: style != CompactStyle::Line, monitor_readings: None, monitor_table: None,
            parts: CompactPart::ALL.into_iter().map(|part| CompactPartPref { part,
                shown: matches!(part, CompactPart::Rings | CompactPart::Music | CompactPart::Equalizer | CompactPart::Transfer) }).collect() }
    }
    pub fn limits(&self) -> (f32, f32, f32, f32, f32, f32) {
        match self.style {
            CompactStyle::Notch => (72.0, 8000.0, 24.0, 64.0, 0.0, 0.0),
            CompactStyle::Capsule => (48.0, 8000.0, 24.0, 64.0, 0.0, 4000.0),
            CompactStyle::Line => (24.0, 600.0, 2.0, 8.0, 0.0, 16.0),
        }
    }
    pub fn normalize(&mut self) {
        if let Some(table)=&mut self.monitor_table {crate::normalize_compact_readings(table);}
        let fallback = Self::for_style(self.style);
        let (w0,w1,h0,h1,t0,t1) = self.limits();
        let fit = |v: f32, default: f32, min: f32, max: f32| if v.is_finite() { v.clamp(min,max) } else { default };
        self.width = fit(self.width,fallback.width,w0,w1);
        self.height = fit(self.height,fallback.height,h0,h1);
        if self.style == CompactStyle::Line { self.height = (self.height * 2.0).round() / 2.0; }
        self.top = fit(self.top,fallback.top,t0,t1);
        self.offset = fit(self.offset,0.0,-4000.0,4000.0);
        if self.style == CompactStyle::Capsule { self.edge = ScreenEdge::Top; }
        let mut parts = Vec::new();
        for pref in &self.parts {
            if !parts.iter().any(|p: &CompactPartPref| p.part == pref.part) { parts.push(*pref); }
        }
        for pref in fallback.parts { if !parts.iter().any(|p| p.part == pref.part) { parts.push(pref); } }
        self.parts = parts;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ClockStyle {
    #[default]
    Minimal, Stacked, Digits, Dots, Segment, Neon, Serif, Wide, Condensed, Pixel, Rounded,
}
impl ClockStyle {
    pub const ALL: [Self; 11] = [Self::Minimal,Self::Stacked,Self::Digits,Self::Dots,Self::Segment,
        Self::Neon,Self::Serif,Self::Wide,Self::Condensed,Self::Pixel,Self::Rounded];
    pub fn label(self) -> &'static str { match self { Self::Minimal=>"简约",Self::Stacked=>"双行",
        Self::Digits=>"叠放",Self::Dots=>"点阵",Self::Segment=>"数码管",Self::Neon=>"霓虹",
        Self::Serif=>"衬线",Self::Wide=>"宽体",Self::Condensed=>"窄体",Self::Pixel=>"像素",Self::Rounded=>"圆润" } }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ClockColorMode { #[default] White, Amber, Cyan, Pink, Lime, Custom, Gradient, Cover }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HotkeyKind { Hide, Expand, CycleStyle, LineStyle, Page1,Page2,Page3,Page4,Page5,Page6,Page7,Page8,Page9,Page10,
    Move, Resize, Avoid, ClickThrough, OpenSettings, Refresh, NextProfile, QuickSearch }
impl HotkeyKind {
    pub const ALL: [Self;22] = [Self::Hide,Self::Expand,Self::CycleStyle,Self::LineStyle,
        Self::Page1,Self::Page2,Self::Page3,Self::Page4,Self::Page5,Self::Page6,Self::Page7,Self::Page8,Self::Page9,Self::Page10,
        Self::Move,Self::Resize,Self::Avoid,Self::ClickThrough,Self::OpenSettings,Self::Refresh,Self::NextProfile,Self::QuickSearch];
    pub fn label(self) -> String { match self {
        Self::Hide=>"隐藏/显示刘海、胶囊或指示条".into(),Self::Expand=>"展开/收起面板".into(),
        Self::CycleStyle=>"切换刘海、胶囊或指示条".into(),Self::LineStyle=>"切换指示条与刘海或胶囊".into(),
        Self::Move=>"移动刘海、胶囊或指示条".into(),Self::Resize=>"调整面板大小".into(),
        Self::Avoid=>"避障时展开（按住）".into(),Self::ClickThrough=>"开启/关闭鼠标穿透".into(),
        Self::OpenSettings=>"打开/关闭设置".into(),Self::Refresh=>"立即同步用量".into(),Self::NextProfile=>"切换到下一个配置".into(),
        Self::QuickSearch=>"快速搜索（全盘文件与应用）".into(),
        _=>format!("展开/收起第 {} 个页面",self.page_index().unwrap()+1) }
    }
    pub fn page_index(self) -> Option<usize> { let n = self as usize; (n>=Self::Page1 as usize && n<=Self::Page10 as usize).then(|| n-Self::Page1 as usize) }
    pub fn is_arrows(self) -> bool { matches!(self,Self::Move|Self::Resize) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding { pub kind: HotkeyKind, pub modifiers: u32, pub key: u16 }
impl HotkeyBinding {
    pub fn display(self) -> String {
        if self.key==0 && self.modifiers==0 { return "未设置".into(); }
        let mut parts: Vec<String> = Vec::new();
        for (flag,label) in [(2,"Ctrl"),(1,"Alt"),(4,"Shift"),(8,"Win")] { if self.modifiers & flag!=0 { parts.push(label.into()); } }
        if self.kind.is_arrows() { parts.push("方向键".into()); }
        else { parts.push(match self.key {
            0x20=>"Space".into(),0x0D=>"Enter".into(),0x09=>"Tab".into(),0x1B=>"Esc".into(),0x08=>"Backspace".into(),
            0x2E=>"Delete".into(),0x24=>"Home".into(),0x23=>"End".into(),0x21=>"Page Up".into(),0x22=>"Page Down".into(),
            0x25=>"←".into(),0x26=>"↑".into(),0x27=>"→".into(),0x28=>"↓".into(),
            0x70..=0x87=>format!("F{}",self.key-0x70+1),0x30..=0x5A=>char::from_u32(self.key as u32).unwrap().to_string(),
            _=>format!("Key {:02X}",self.key) }); }
        parts.join(" + ")
    }
    pub fn validate(self) -> Result<(), String> {
        if self.modifiers & !15 != 0 { return Err("快捷键修饰键无效".into()); }
        if self.key == 0 && self.modifiers == 0 { return Ok(()); }
        if self.kind.is_arrows() {
            return if self.modifiers & 1 != 0 && self.modifiers & 14 != 0 && self.key == 0 {
                Ok(())
            } else { Err("方向键组合固定包含 Alt，并需搭配 Ctrl、Shift 或 Win".into()) };
        }
        if self.key == 0 || matches!(self.key, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            return Err("请再按一个主按键".into());
        }
        if self.modifiers == 0 && !matches!(self.key, 0x70..=0x87) {
            return Err("仅 F1–F24 可以单独使用，其他按键请搭配修饰键".into());
        }
        if matches!(self.key, 0x30..=0x5A | 0x60..=0x6F | 0xBA..=0xE2 | 0x20) && self.modifiers & 11 == 0 {
            return Err("字母、数字等按键需要搭配 Ctrl、Alt 或 Win".into());
        }
        Ok(())
    }
    pub fn conflicts(self, other: Self) -> bool {
        self.kind!=other.kind && self.modifiers==other.modifiers && self.modifiers+self.key as u32>0
            && (self.key==other.key || (self.kind.is_arrows() && matches!(other.key,0x25..=0x28))
                || (other.kind.is_arrows() && matches!(self.key,0x25..=0x28)))
    }
}

/// Modifier snapshot is supplied by the native layer; tests replay exact press/release
/// sequences without installing hotkeys or reading the user's keyboard.
pub fn record_hotkey_binding(kind:HotkeyKind,held:&mut u32,key:u16,pressed:bool,modifiers:u32)->Option<Result<HotkeyBinding,String>> {
    let flag=match key{0x10|0xA0|0xA1=>4,0x11|0xA2|0xA3=>2,0x12|0xA4|0xA5=>1,0x5B|0x5C=>8,_=>0};
    if kind.is_arrows(){*held|=(modifiers|if pressed{flag}else{0})&14;}
    if flag!=0 {
        if !kind.is_arrows()||pressed||modifiers&14!=0||*held==0{return None;}
    }else if !pressed{return None;}
    if kind.is_arrows()&&*held==0{return Some(Err("请按 Ctrl、Shift 或 Win；Alt 和方向键已固定".into()));}
    let binding=HotkeyBinding{kind,modifiers:if kind.is_arrows(){*held|1}else{modifiers},key:if kind.is_arrows(){0}else{key}};
    Some(binding.validate().map(|_|binding))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppRule {
    pub name: String, pub path: String, pub enabled: bool,
    pub maximized: Option<u8>, pub borderless: Option<u8>, pub exclusive: Option<u8>,
}
impl Default for AppRule { fn default()->Self { Self {name:String::new(),path:String::new(),enabled:true,
    maximized:None,borderless:None,exclusive:None} } }
impl AppRule {
    pub fn matches(&self,name:&str,path:&str)->bool {
        self.enabled && if !self.path.is_empty() {self.path.eq_ignore_ascii_case(path)}
        else {self.name.to_ascii_lowercase().trim_end_matches(".exe")==name.to_ascii_lowercase().trim_end_matches(".exe")}
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsProfile { pub id: u64, pub name: String, pub values: BTreeMap<String,serde_json::Value> }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DisplayPreference { pub id: String, pub name:String, pub shown: bool, pub profile_id: Option<u64> }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize,Default)]
#[serde(default)]
pub struct ProfileRuleDisplay {pub id:String,pub name:String,pub hidden:bool,pub profile_id:Option<u64>}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize,Default)]
#[serde(default)]
pub struct ProfileRule { pub id:u64,pub app: AppRule, pub while_running: bool, pub profile_id: u64, pub display_id: String,pub displays:Vec<ProfileRuleDisplay> }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BasicSettings {
    pub panel_theme_id: String,
    pub own_themes: Vec<crate::theme_settings::PanelThemeDocument>,
    pub theme_follow_system: bool,
    pub theme_day_start: u16,
    pub theme_night_start: u16,
    pub theme_daylight: String,
    pub theme_choices: BTreeMap<String,crate::theme_settings::ThemeClockChoice>,
    pub collapsed: Vec<CollapsedPref>,
    pub shape_style: CompactStyle,
    pub clock_style: ClockStyle,
    pub clock_color_mode: ClockColorMode,
    pub clock_24hour: bool,
    pub clock_gradient: Vec<u32>,
    pub hotkeys: Vec<HotkeyBinding>,
    pub avoid_apps: Vec<AppRule>,
    pub fullscreen_rules: Vec<AppRule>,
    pub display_primary: bool,
    pub displays: Vec<DisplayPreference>,
    pub profiles: Vec<SettingsProfile>,
    pub current_profile: Option<u64>,
    pub profile_rules: Vec<ProfileRule>,
    pub quick_search_enabled: bool,
    pub quick_search_limit: u8,
    pub quick_search_show_hidden: bool,
    pub quick_search_include_hdd: bool,
}
impl Default for BasicSettings {
    fn default()->Self { Self {
        panel_theme_id:String::new(),own_themes:Vec::new(),theme_follow_system:false,
        theme_day_start:390,theme_night_start:1110,
        theme_daylight:String::new(),theme_choices:Default::default(),
        collapsed:[CompactStyle::Notch,CompactStyle::Capsule,CompactStyle::Line].into_iter().map(CollapsedPref::for_style).collect(),
        shape_style:CompactStyle::Notch,clock_style:ClockStyle::Minimal,clock_color_mode:ClockColorMode::White,
        clock_24hour:true,clock_gradient:vec![0xFFB38A,0xFF7EB3,0xB69CFF],hotkeys:Vec::new(),
        avoid_apps:["chrome","msedge","quark","firefox","brave","opera","vivaldi","360chrome","360se","qqbrowser","sogouexplorer","ucbrowser"]
            .into_iter().map(|name|AppRule {name:name.into(),..Default::default()}).collect(),
        fullscreen_rules:Vec::new(),display_primary:true,displays:Vec::new(),profiles:Vec::new(),current_profile:None,profile_rules:Vec::new(),
        quick_search_enabled:true,quick_search_limit:12,quick_search_show_hidden:false,quick_search_include_hdd:false,
    } }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumberSpec { pub min:f32, pub max:f32, pub step:f32, pub default:f32 }
impl NumberSpec { pub fn fit(self,value:f32)->f32 { if value.is_finite() { ((value / self.step).round() * self.step).clamp(self.min,self.max) } else {self.default} } }
pub const PANEL_SCALE: NumberSpec = NumberSpec { min:80.0,max:200.0,step:5.0,default:100.0 };
pub const TRANSPARENCY: NumberSpec = NumberSpec { min:0.0,max:90.0,step:5.0,default:0.0 };
pub const OPEN_DELAY: NumberSpec = NumberSpec { min:0.0,max:2000.0,step:50.0,default:0.0 };
pub const CLOSE_DELAY: NumberSpec = OPEN_DELAY;
pub const ANIMATION_DURATION: NumberSpec = NumberSpec { min:100.0,max:1000.0,step:20.0,default:360.0 };

impl GlintConfig {
    pub fn collapsed_pref(&self)->CollapsedPref {
        let mut pref = self.basic.collapsed.iter().find(|p|p.style==self.compact_style).cloned()
            .unwrap_or_else(||CollapsedPref::for_style(self.compact_style));
        pref.width=self.collapsed_width_dip;pref.height=self.collapsed_height_dip;
        pref.top=self.top_margin_dip;pref.offset=self.offset_x_dip;pref.auto_width=self.compact_auto_width;
        pref.anchor=if self.dock_taskbar_edge {EdgeAnchor::Taskbar}else{EdgeAnchor::Screen};
        pref.monitor_readings=Some([self.compact_show_cpu,self.compact_show_gpu,self.compact_show_mem,self.compact_show_net]);
        pref.monitor_table=Some(self.compact_monitor_readings());
        for part in &mut pref.parts { part.shown=match part.part {
            CompactPart::Rings=>self.compact_show_quota,CompactPart::Music=>self.compact_show_music,
            CompactPart::Monitor=>self.compact_monitor_enabled(),
            CompactPart::Equalizer=>self.audio_wave_enabled,CompactPart::Clock=>self.compact_show_clock,
            CompactPart::Transfer=>self.compact_show_transfer,CompactPart::Devices=>self.compact_show_battery,
        }; }
        pref.normalize();pref
    }
    pub fn save_active_collapsed(&mut self) {
        let pref=self.collapsed_pref();
        if let Some(old)=self.basic.collapsed.iter_mut().find(|p|p.style==pref.style) {*old=pref;}
        else {self.basic.collapsed.push(pref);}
    }
    pub fn select_compact_style(&mut self,style:CompactStyle) {
        if self.compact_style==style {return;}
        self.save_active_collapsed();
        let mut pref=self.basic.collapsed.iter().find(|p|p.style==style).cloned().unwrap_or_else(||CollapsedPref::for_style(style));
        pref.normalize();self.load_collapsed_pref(pref);
    }
    pub fn load_collapsed_pref(&mut self,pref:CollapsedPref) {
        self.compact_style=pref.style;self.notch_mode=pref.style==CompactStyle::Notch;
        self.collapsed_width_dip=pref.width;self.collapsed_height_dip=pref.height;self.top_margin_dip=pref.top;
        self.offset_x_dip=pref.offset;self.compact_auto_width=pref.auto_width;
        self.dock_taskbar_edge=pref.anchor==EdgeAnchor::Taskbar;
        if pref.style!=CompactStyle::Line {self.basic.shape_style=pref.style;}
        for item in pref.parts {
            if item.part==CompactPart::Monitor {
                let mut table=pref.monitor_table.clone().unwrap_or_else(||{
                    let flags=pref.monitor_readings.unwrap_or([true;4]);
                    crate::CompactMonitorItem::ALL.into_iter().map(|kind|{
                        let mut r=crate::CompactMonitorReading::new(kind);
                        r.visible=kind.legacy_index().is_some_and(|i|flags[i]);r
                    }).collect()
                });
                if !item.shown {for r in &mut table {r.visible=false;}}
                self.load_compact_monitor_readings(table);
            } else {self.set_compact_part(item.part,item.shown);}
        }
    }
    pub fn set_compact_part(&mut self,part:CompactPart,shown:bool) {match part {
        CompactPart::Rings=>self.compact_show_quota=shown,CompactPart::Music=>self.compact_show_music=shown,
        CompactPart::Monitor=>{let mut table=self.compact_monitor_readings();
            for r in &mut table {r.visible=shown&&r.item.legacy_index().is_some();}
            self.load_compact_monitor_readings(table);},
        CompactPart::Equalizer=>self.audio_wave_enabled=shown,CompactPart::Clock=>self.compact_show_clock=shown,
        CompactPart::Transfer=>self.compact_show_transfer=shown,CompactPart::Devices=>self.compact_show_battery=shown,
    }}
    pub fn hotkey(&self,kind:HotkeyKind)->HotkeyBinding {
        if let Some(h) = self.basic.hotkeys.iter().find(|h|h.kind==kind).copied() {
            return h;
        }
        if kind == HotkeyKind::QuickSearch && self.basic.quick_search_enabled {
            return HotkeyBinding { kind, modifiers: 1, key: 0x20 }; // Default Alt + Space
        }
        HotkeyBinding {kind,modifiers:0,key:0}
    }
    pub fn set_hotkey(&mut self,binding:HotkeyBinding)->Result<(),String> {
        binding.validate()?;
        if let Some(other)=self.basic.hotkeys.iter().find(|h|binding.conflicts(**h)) {
            return Err(format!("与“{}”冲突",other.kind.label()));
        }
        self.basic.hotkeys.retain(|h|h.kind!=binding.kind);
        if binding.key!=0||binding.modifiers!=0||binding.kind==HotkeyKind::QuickSearch {
            self.basic.hotkeys.push(binding);
        }
        Ok(())
    }
    pub fn configured_usage_apps(&self)->usize {
        [self.usage_show_deepseek,self.usage_show_antigravity,self.usage_show_claude,self.usage_show_codex,self.usage_show_cursor]
            .into_iter().filter(|on|*on).count().max(1)
    }
    pub fn page_minimum(&self,page:PageKind)->(f32,f32) {
        let (w,h)=page.fit_expanded_size(0.0,0.0);
        (if page==PageKind::Usage {(self.configured_usage_apps() as f32*150.0+40.0).clamp(w,1200.0)}else{w},h)
    }
    pub fn page_size_pref(&self,page:PageKind)->(f32,f32) {
        let size=self.page_sizes.iter().find(|p|p.kind==page).map(|p|(p.width_dip,p.height_dip)).unwrap_or_else(||page.expanded_size_dip());
        let min=self.page_minimum(page);(size.0.max(min.0),size.1.max(min.1))
    }
    pub fn page_quick_size(&self,page:PageKind,quick:usize)->(f32,f32) {
        match page {
            PageKind::Controls=>(800.0,300.0),
            PageKind::Monitor|PageKind::Hub=>match quick {0=>(480.0,160.0),2=>(860.0,320.0),_=>(620.0,220.0)},
            PageKind::Music=>match quick {0=>(440.0,140.0),2=>(760.0,300.0),_=>(440.0,200.0)},
            PageKind::Agents=>(760.0,340.0),PageKind::Assistant=>(560.0,280.0),
            PageKind::Usage=>{
                let n=self.configured_usage_apps();
                let size=match (quick,n) {
                    (0,1)=>(500.0,170.0),(1,1)=>(550.0,200.0),(2,1)=>(630.0,220.0),
                    (0,2)=>(500.0,150.0),(1,2)=>(520.0,200.0),(2,2)=>(760.0,310.0),
                    (0,3)=>(530.0,160.0),(1,3)=>(730.0,240.0),(2,3)=>(860.0,310.0),
                    (0,4)=>(700.0,170.0),(1,4)=>(760.0,240.0),(2,4)=>(1100.0,310.0),
                    (0,_)=>( ((n as f32*170.0+12.0)/10.0).ceil()*10.0,170.0),
                    (2,_)=>( ((n as f32*270.0+12.0)/10.0).ceil()*10.0,310.0),
                    _=>( ((n as f32*187.0+12.0)/10.0).ceil()*10.0,240.0),
                }; page.fit_expanded_size(size.0,size.1)
            }
        }
    }
    pub fn profile_values(&self)->BTreeMap<String,serde_json::Value> {
        crate::profiles::profile_values(self)
    }
    pub fn create_profile(&mut self,defaults:bool)->Option<u64> {
        if self.basic.profiles.len()>=20 {return None;}
        self.update_current_profile();
        self.normalize_profiles();
        let id=self.basic.profiles.iter().map(|p|p.id).max().unwrap_or(0)+1;
        let values=if defaults {Self::default().profile_values()}else{self.profile_values()};
        let name=self.next_profile_name();
        self.basic.profiles.push(SettingsProfile {id,name,values});
        self.activate_profile(id);Some(id)
    }
    pub fn activate_profile(&mut self,id:u64)->bool {
        if self.runtime_scope.is_some() {
            let mut source=self.merge_runtime_edit(&self.source_config());let changed=source.activate_profile(id);if changed{*self=source;}return changed;
        }
        let Some(profile)=self.basic.profiles.iter().find(|p|p.id==id).cloned() else {return false;};
        if self.basic.current_profile==Some(id){return true;}
        self.update_current_profile();
        let mut cfg=crate::profiles::with_values(self,&profile.values);
        cfg.basic.current_profile=Some(id);cfg.normalize_limits();*self=cfg;true
    }
    pub fn update_current_profile(&mut self) {
        if self.runtime_scope.is_some(){return;}
        let Some(id)=self.basic.current_profile else {return;};let values=self.profile_values();
        if let Some(p)=self.basic.profiles.iter_mut().find(|p|p.id==id) {p.values=values;}
    }
    pub fn remove_profile(&mut self,id:u64)->bool {
        if self.basic.current_profile==Some(id){return false;}
        if !self.basic.profiles.iter().any(|p|p.id==id) {return false;}
        self.basic.profiles.retain(|p|p.id!=id);
        for rule in &mut self.basic.profile_rules {if rule.profile_id==id{rule.profile_id=0;}for d in &mut rule.displays{if d.profile_id==Some(id){d.profile_id=None;}}}
        for display in &mut self.basic.displays {if display.profile_id==Some(id) {display.profile_id=None;}}
        if self.basic.current_profile==Some(id) {self.basic.current_profile=None;}
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn canonical_ranges_do_not_copy_a_screenshot_scale() {
        assert_eq!((PANEL_SCALE.min,PANEL_SCALE.max,PANEL_SCALE.step),(80.0,200.0,5.0));
        assert_eq!((OPEN_DELAY.max,OPEN_DELAY.step),(2000.0,50.0));
        assert_eq!(ANIMATION_DURATION.default,360.0);
        let line=CollapsedPref::for_style(CompactStyle::Line);assert_eq!((line.width,line.height,line.top),(56.0,4.0,4.0));
    }
    #[test] fn shapes_keep_separate_sizes_and_content() {
        let mut cfg=GlintConfig::default();cfg.collapsed_width_dip=712.0;cfg.compact_show_clock=true;
        cfg.select_compact_style(CompactStyle::Capsule);assert_eq!(cfg.collapsed_width_dip,196.0);assert!(!cfg.compact_show_clock);
        cfg.select_compact_style(CompactStyle::Notch);assert_eq!(cfg.collapsed_width_dip,712.0);assert!(cfg.compact_show_clock);
    }
    #[test] fn profiles_never_copy_credentials_or_global_shortcuts() {
        let mut cfg=GlintConfig::default();cfg.deepseek_api_key="fixture-secret".into();
        cfg.set_hotkey(HotkeyBinding {kind:HotkeyKind::Expand,modifiers:1,key:0x47}).unwrap();
        let id=cfg.create_profile(false).unwrap();assert!(!serde_json::to_string(&cfg.basic.profiles).unwrap().contains("fixture-secret"));
        assert!(cfg.activate_profile(1));
        cfg.panel_scale_pct=175;cfg.deepseek_api_key="new-fixture".into();assert!(cfg.activate_profile(id));
        assert_eq!(cfg.panel_scale_pct,100);assert_eq!(cfg.deepseek_api_key,"new-fixture");assert_eq!(cfg.hotkey(HotkeyKind::Expand).key,0x47);
    }
    #[test] fn arrow_hotkeys_conflict_with_matching_key_combinations() {
        let arrows=HotkeyBinding {kind:HotkeyKind::Move,modifiers:3,key:0};
        assert!(arrows.conflicts(HotkeyBinding {kind:HotkeyKind::Expand,modifiers:3,key:0x25}));
        assert!(!arrows.conflicts(HotkeyBinding {kind:HotkeyKind::Expand,modifiers:1,key:0x25}));
    }
    #[test] fn arrow_recording_waits_for_all_extras_and_supplies_fixed_alt() {
        let mut held=0;
        assert!(record_hotkey_binding(HotkeyKind::Move,&mut held,0x11,true,2).is_none());
        assert!(record_hotkey_binding(HotkeyKind::Move,&mut held,0x10,true,6).is_none());
        assert!(record_hotkey_binding(HotkeyKind::Move,&mut held,0x11,false,4).is_none());
        let result=record_hotkey_binding(HotkeyKind::Move,&mut held,0x10,false,0).unwrap().unwrap();
        assert_eq!((result.modifiers,result.key),(7,0));
        let mut held=0;assert!(record_hotkey_binding(HotkeyKind::Resize,&mut held,0x25,true,1).unwrap().is_err());
        assert!(record_hotkey_binding(HotkeyKind::Resize,&mut held,0x5B,true,8).is_none());
        assert_eq!(record_hotkey_binding(HotkeyKind::Resize,&mut held,0x51,true,8).unwrap().unwrap().modifiers,9);
    }
    #[test] fn ordinary_shortcuts_need_a_main_key_and_valid_modifiers() {
        let mut held=0;assert!(record_hotkey_binding(HotkeyKind::Expand,&mut held,0x11,true,2).is_none());
        assert_eq!(record_hotkey_binding(HotkeyKind::Expand,&mut held,0x47,true,2).unwrap().unwrap().key,0x47);
        assert!(record_hotkey_binding(HotkeyKind::Expand,&mut held,0x47,false,2).is_none());
        assert!(record_hotkey_binding(HotkeyKind::Expand,&mut held,0x47,true,0).unwrap().is_err());
        assert!(AppRule{name:"BROWSER.EXE".into(),..Default::default()}.matches("browser",""));
    }
}
