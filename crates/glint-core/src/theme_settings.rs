//! Theme document compatibility for BrimDeck's basic settings. No optical renderer is replaced.
use std::collections::BTreeMap;
use serde::{Deserialize,Serialize};
use crate::{Color4,GlintConfig,ThemeKind,ThemePalette};

#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(default,rename_all="camelCase")]
pub struct PanelThemeDocument {
    pub format_version:u32, pub id:String,pub name:String,pub name_en:String,
    pub description:String,pub description_en:String,pub author:String,pub license:String,pub homepage:String,
    #[serde(alias="base")] pub extends:String,pub colors:BTreeMap<String,String>,pub apps:BTreeMap<String,String>,
    pub effects:BTreeMap<String,serde_json::Value>,pub seed:BTreeMap<String,String>,
    pub clock:serde_json::Value,pub night:Option<serde_json::Value>,
    pub dusk:Option<serde_json::Value>,pub daylight:Option<ThemeDaylight>,
    pub swatches:Vec<String>,
    #[serde(skip)] pub source_path:Option<std::path::PathBuf>,
    #[serde(skip)] pub file_error:Option<String>,
    #[serde(rename="_file",skip_serializing_if="Option::is_none")] pub cached_file:Option<String>,
    #[serde(skip)] pub is_resolved:bool,
    #[serde(flatten)] pub extra:BTreeMap<String,serde_json::Value>,
}
impl Default for PanelThemeDocument {
    fn default()->Self {Self{format_version:1,id:String::new(),name:String::new(),name_en:String::new(),description:String::new(),description_en:String::new(),
        author:String::new(),license:String::new(),homepage:String::new(),extends:String::new(),colors:Default::default(),apps:Default::default(),
        effects:Default::default(),seed:Default::default(),clock:serde_json::Value::Null,night:None,dusk:None,daylight:None,
        swatches:Vec::new(),source_path:None,file_error:None,cached_file:None,is_resolved:false,extra:Default::default()}}
}
#[derive(Debug,Clone,Serialize,Deserialize,Default)]
#[serde(default,rename_all="camelCase")]
pub struct ThemeDaylight {pub mode:String,pub day:String,pub night:String,pub dusk_minutes:Option<u16>}
#[derive(Debug,Clone,Serialize,Deserialize)]
pub struct ThemeClockChoice {pub style:crate::ClockStyle,pub color:crate::ClockColorMode,pub custom:u32,pub gradient:Vec<u32>,pub daylight:String}
pub const THEME_COLOR_KEYS: [(&str,&str,&str);37] = [
    ("textPrimary","主要文字","文字"),("textSecondary","次要文字","文字"),("textTertiary","辅助文字","文字"),("menuDetail","菜单说明","文字"),
    ("accent","强调色","强调与状态"),("onAccent","强调色上文字","强调与状态"),("danger","危险","强调与状态"),("liked","喜欢","强调与状态"),("rangeFill","范围填充","强调与状态"),
    ("clock","时间","时间与律动条"),("equalizer","律动条","时间与律动条"),
    ("surface","背景","面板与收起形态"),("rim","边缘","面板与收起形态"),("shadow","阴影","面板与收起形态"),
    ("indicator","指示条","面板与收起形态"),("indicatorProgress","指示条进度","面板与收起形态"),("coverPlaceholder","封面占位","面板与收起形态"),("coverOutline","封面描边","面板与收起形态"),
    ("hairline","细分隔线","控件"),("track","滑块轨道","控件"),("ringTrack","环形轨道","控件"),("fill","控件填充","控件"),("fillSelected","选中填充","控件"),
    ("hover","悬停","控件"),("pressed","按下","控件"),("outline","描边","控件"),("input","输入框","控件"),("scrollThumb","滚动条","控件"),
    ("switchFill","页面切换背景","控件"),("seekRail","进度条轨道","控件"),("rowDivider","行分隔线","控件"),("rowHover","行悬停","控件"),
    ("popup","弹出层","弹出层与提示"),("popupBorder","弹出层边框","弹出层与提示"),("tooltip","提示","弹出层与提示"),("tooltipBorder","提示边框","弹出层与提示"),("bubble","气泡","弹出层与提示"),
];
pub const THEME_APP_KEYS:[(&str,&str);17] = [("claude","Claude"),("codex","Codex"),("antigravity","Antigravity"),("cursor","Cursor"),("zcode","ZCode"),
    ("dsh","DeepSeek Harness"),("grokBot","Grok Bot"),("kimi","Kimi"),("opencode","OpenCode"),("codeagent","CodeAgent"),
    ("commandcode","CommandCode"),("workbuddy","WorkBuddy"),("mimo","MiMo"),("manual","手动"),("other","其他"),("warning","预警"),("critical","告警")];
pub const THEME_EFFECTS:[(&str,&str,f32,f32,f32,f32);7] = [
    ("rimWidth","边缘描线宽度",0.0,3.0,0.25,1.0),("shadowBlur","阴影模糊",0.0,40.0,1.0,14.0),
    ("shadowDepth","阴影偏移",0.0,12.0,1.0,4.0),("shadowOpacity","阴影不透明度",0.0,1.0,0.01,0.28),
    ("scanlines","扫描线",0.0,0.12,0.01,0.0),
    ("pixel","像素阶梯",0.0,4.0,1.0,0.0),("texture","像素纹理",0.0,0.12,0.01,0.0)];

pub fn theme_effect_is_percent(index:usize)->bool {matches!(index,3|4|6)}

pub fn parse_theme_color(value:&str)->Option<Color4> {
    let value=value.trim().trim_start_matches('#');
    if !matches!(value.len(),6|8) {return None;}
    let number=u32::from_str_radix(value,16).ok()?;
    Some(if value.len()==8 {Color4::from_argb(number)}else{Color4::from_hex(number,1.0)})
}
impl PanelThemeDocument {
    pub fn builtin(kind:ThemeKind)->Self {
        static CACHE:std::sync::OnceLock<[PanelThemeDocument;3]>=std::sync::OnceLock::new();
        let docs=CACHE.get_or_init(||[include_str!("../assets/themes/dark.json"),include_str!("../assets/themes/light.json"),include_str!("../assets/themes/glass.json")]
            .map(|text|serde_json::from_str(text).expect("bundled reference theme is valid JSON")));
        docs[match kind{ThemeKind::Dark=>0,ThemeKind::Light=>1,ThemeKind::Glass=>2}].clone()
    }
    pub fn validate(&self)->Result<(),String> {
        if self.format_version!=1 {return Err("主题格式版本不支持".into());}
        if self.name.trim().is_empty() {return Err("主题名称不能为空".into());}
        for (key,value) in self.colors.iter().chain(self.apps.iter()).chain(self.seed.iter()) {
            if parse_theme_color(value).is_none() {return Err(format!("颜色 {key} 不是 #RRGGBB 或 #AARRGGBB"));}
        }
        for (key,_,min,max,_,_) in THEME_EFFECTS {
            if let Some(value)=self.effects.get(key) {let v=value.as_f64().ok_or_else(||format!("效果 {key} 必须是数字"))? as f32; if !v.is_finite()||v<min||v>max {return Err(format!("效果 {key} 超出范围"));}}
        }
        self.validate_extras()?;Ok(())
    }
    pub fn kind(&self)->ThemeKind {
        if self.effects.get("pixel").and_then(|v|v.as_f64()).is_some_and(|v|v.round()>0.0) {
            return if self.colors.get("surface").and_then(|v|parse_theme_color(v)).is_some_and(|c|crate::theme_resolver::luminance(c)>=0.18) {ThemeKind::Light}else{ThemeKind::Dark};
        }
        if self.effects.get("material").and_then(|v|v.as_str())==Some("glass"){return ThemeKind::Glass;}
        if self.effects.get("material").and_then(|v|v.as_str())!=Some("solid") && (self.id=="glass"||self.extends=="glass"){return ThemeKind::Glass;}
        if let Some(c)=self.colors.get("surface").and_then(|v|parse_theme_color(v)){return if crate::theme_resolver::luminance(c)>=0.18 {ThemeKind::Light}else{ThemeKind::Dark};}
        if self.id=="light"||self.extends=="light" {ThemeKind::Light}else{ThemeKind::Dark}
    }
    pub fn resolved(&self)->Self {
        if self.is_resolved {return self.clone();}
        self.resolve_with(&[]).unwrap_or_else(|_|Self::builtin(ThemeKind::Dark))
    }
    pub fn resolved_ref(&self)->std::borrow::Cow<'_,Self> {
        if self.is_resolved {std::borrow::Cow::Borrowed(self)}
        else {std::borrow::Cow::Owned(self.resolved())}
    }
    pub fn effect(&self,key:&str)->f32 {
        self.resolved_ref().effects.get(key).and_then(|v|v.as_f64()).map(|v|v as f32).unwrap_or_else(||THEME_EFFECTS.iter().find(|e|e.0==key).map_or(0.0,|e|e.5))
    }
    pub fn palette(&self)->ThemePalette {
        let resolved=self.resolved_ref();let mut p=resolved.kind().palette();
        let readable=crate::theme_readability::readable(&resolved);
        for (key,c) in &readable.colors { let c=*c; match key.as_str() {
            "surface"=>{p.surface_top=Color4{a:p.surface_top.a*c.a,..c};p.surface_bottom=Color4{a:p.surface_bottom.a*c.a,..c};},
            "rim"=>p.rim=c,"switchFill"=>p.switch_fill=c,"fillSelected"=>p.pill_fill=c,"fill"=>p.card_fill=c,
            "hover"=>p.card_hover=c,"hairline"=>p.card_border=c,"track"=>p.track=c,
            "textPrimary"=>p.text_primary=c,"textSecondary"=>p.text_secondary=c,"textTertiary"=>p.text_muted=c,"accent"=>p.accent=c,
            "menuDetail"=>p.menu_detail=c,"onAccent"=>p.on_accent=c,"danger"=>p.danger=c,"liked"=>p.liked=c,"rangeFill"=>p.range_fill=c,
            "clock"=>p.clock=c,"equalizer"=>p.equalizer=c,"shadow"=>p.shadow=c,"indicator"=>p.indicator=c,"indicatorProgress"=>p.indicator_progress=c,
            "coverPlaceholder"=>p.cover_placeholder=c,"coverOutline"=>p.cover_outline=c,"ringTrack"=>p.ring_track=c,
            "pressed"=>p.pressed=c,"outline"=>p.outline=c,"input"=>p.input=c,"scrollThumb"=>p.scroll_thumb=c,
            "seekRail"=>p.seek_rail=c,"rowDivider"=>p.row_divider=c,"rowHover"=>p.row_hover=c,"popup"=>p.popup=c,"popupBorder"=>p.popup_border=c,
            "tooltip"=>p.tooltip=c,"tooltipBorder"=>p.tooltip_border=c,"bubble"=>p.bubble=c,"bubbleBorder"=>p.bubble_border=c,_=>{}
        }}
        for (key,c) in &readable.apps {let c=*c;match key.as_str(){
            "claude"=>p.claude=c,"codex"=>p.codex=c,"antigravity"=>p.antigravity=c,"cursor"=>p.cursor=c,
            "warning"=>p.warning=c,"critical"=>p.critical=c,_=>{}
        }}
        p.shadow_opacity=self.effect("shadowOpacity");p.rim_width=self.effect("rimWidth");p.shadow_blur=self.effect("shadowBlur");p.shadow_depth=self.effect("shadowDepth");p.scanlines=self.effect("scanlines");
        p.pixel=self.effect("pixel").round();p.texture=if p.pixel>0.0{self.effect("texture")}else{0.0};p
    }
}

impl GlintConfig {
    pub fn clock_gradient_presets(&self)->Vec<(String,Vec<u32>)> {
        let doc=self.current_theme_document().resolved();
        let mut presets=Vec::new();
        if let Some(groups)=doc.clock.get("gradients").and_then(|v|v.as_array()) {
            for group in groups.iter().take(8) {
                let stops=group.get("stops").and_then(|v|v.as_array()).map(|stops|stops.iter().filter_map(|v|v.as_str().and_then(parse_theme_color)).map(|c|
                    ((c.r*255.0).round() as u32)<<16|((c.g*255.0).round() as u32)<<8|(c.b*255.0).round() as u32).collect::<Vec<_>>()).unwrap_or_default();
                if stops.len()==3 {let name=group.get(if self.language=="en-US"{"nameEn"}else{"name"}).and_then(|v|v.as_str()).unwrap_or("Gradient");presets.push((name.into(),stops));}
            }
        }
        if presets.is_empty() {presets.push(("日落".into(),vec![0xFFB38A,0xFF7EB3,0xB69CFF]));}
        presets
    }
    pub fn current_theme_document(&self)->PanelThemeDocument {
        let id=self.basic.panel_theme_id.as_str();
        let doc=self.basic.own_themes.iter().find(|t|t.id==id).cloned().or_else(||match id{
            "dark"=>Some(PanelThemeDocument::builtin(ThemeKind::Dark)),"light"=>Some(PanelThemeDocument::builtin(ThemeKind::Light)),
            "glass"=>Some(PanelThemeDocument::builtin(ThemeKind::Glass)),""=>Some(PanelThemeDocument::builtin(self.theme)),_=>None});
        let result=doc.as_ref().ok_or_else(||format!("找不到主题：{id}")).and_then(|doc|doc.resolve_with(&self.basic.own_themes));
        result.unwrap_or_else(|error|{let mut fallback=PanelThemeDocument::builtin(ThemeKind::Dark).resolved();fallback.id=id.into();fallback.file_error=Some(error);
            if let Some(doc)=&doc{fallback.source_path=doc.source_path.clone();fallback.cached_file=doc.cached_file.clone();}fallback})
    }
    pub fn panel_palette(&self)->ThemePalette {
        let mut p=match &self.active_theme {Some(doc)=>doc.palette(),None=>self.current_theme_document().palette()};let alpha=1.0-self.background_opacity_pct as f32/100.0;
        p.surface_top.a*=alpha;p.surface_bottom.a*=alpha;p
    }
    pub fn active_theme_document(&self, system_dark:bool, minute:u16)->PanelThemeDocument {
        self.current_theme_document().look_at(system_dark,minute,&self.theme_daylight_setting())
    }
    pub fn clock_colors(&self,cover:Option<Color4>)->Vec<Color4> {
        use crate::ClockColorMode;
        let pal=self.panel_palette();
        let key=match self.basic.clock_color_mode {ClockColorMode::Amber=>"amber",ClockColorMode::Cyan=>"cyan",ClockColorMode::Pink=>"pink",ClockColorMode::Lime=>"lime",_=>""};
        match self.basic.clock_color_mode {
            ClockColorMode::White=>vec![pal.clock],ClockColorMode::Custom=>vec![self.clock_color()],
            ClockColorMode::Cover=>vec![cover.unwrap_or(pal.clock)],ClockColorMode::Gradient=>self.basic.clock_gradient.iter().map(|hex|Color4::from_hex(*hex,1.0)).collect(),
            _=>{let fallback;let doc=if let Some(doc)=&self.active_theme{doc}else{fallback=self.current_theme_document();&fallback};
                vec![doc.resolved_ref().clock.get("palette").and_then(|v|v.get(key)).and_then(|v|v.as_str()).and_then(parse_theme_color).unwrap_or(self.clock_color())]},
        }
    }
    pub fn choose_builtin_theme(&mut self,theme:ThemeKind) {self.choose_theme_id(&PanelThemeDocument::builtin(theme).id);}
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn resolved_hot_path_borrows_and_mutated_documents_cannot_keep_stale_colors(){
        let mut doc=PanelThemeDocument::builtin(ThemeKind::Dark).resolved();
        assert!(matches!(doc.resolved_ref(),std::borrow::Cow::Borrowed(_)));
        let old=doc.palette();doc.colors.insert("surface".into(),"#FFEEEEEE".into());
        assert_ne!(old.surface_top,doc.palette().surface_top);
        let mut unresolved=doc.clone();unresolved.is_resolved=false;
        assert!(matches!(unresolved.resolved_ref(),std::borrow::Cow::Owned(_)));
        for (key,_,_,_,_,_) in THEME_EFFECTS {assert_eq!(doc.effect(key),doc.resolved().effect(key));}
    }
    #[test] fn all_reference_themes_and_inherited_colors_are_valid(){for kind in ThemeKind::ALL {
        let doc=PanelThemeDocument::builtin(kind);doc.validate().unwrap();assert_eq!(doc.resolved().colors.len(),38);
    }}
    #[test] fn background_transparency_does_not_fade_text_or_controls(){let mut c=GlintConfig::default();
        let p=c.panel_palette();c.background_opacity_pct=90;let transparent=c.panel_palette();
        assert!((transparent.surface_top.a-p.surface_top.a*0.1).abs()<0.0001);assert_eq!(p.text_primary,transparent.text_primary);assert_eq!(p.card_fill,transparent.card_fill);
    }
}
