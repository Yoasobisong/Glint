//! Theme layers and per-theme clock choices. Adapted from BrimDeck's documented theme
//! contract (Apache-2.0); see THIRD_PARTY_NOTICES.md. No filesystem or desktop access.
use serde_json::Value;
use crate::{Color4, GlintConfig, PanelThemeDocument, ThemeKind, ClockStyle, ClockColorMode};

pub fn luminance(c:Color4)->f32 {
    fn linear(v:f32)->f32 {if v<=0.04045{v/12.92}else{((v+0.055)/1.055).powf(2.4)}}
    linear(c.r)*0.2126+linear(c.g)*0.7152+linear(c.b)*0.0722
}
fn contrast(a:Color4,b:Color4)->f32 {let (a,b)=(luminance(a),luminance(b));(a.max(b)+0.05)/(a.min(b)+0.05)}
fn hex(c:Color4)->String {let channel=|v:f32|(v.clamp(0.0,1.0)*255.0).round() as u32;
    if c.a>=0.999 {format!("#{:02X}{:02X}{:02X}",channel(c.r),channel(c.g),channel(c.b))}
    else{format!("#{:02X}{:02X}{:02X}{:02X}",channel(c.a),channel(c.r),channel(c.g),channel(c.b))}}
pub fn merge_value(base:&mut Value,layer:&Value) {
    if let (Some(a),Some(b))=(base.as_object_mut(),layer.as_object()){for (k,v) in b {merge_value(a.entry(k.clone()).or_insert(Value::Null),v);}}
    else{*base=layer.clone();}
}
pub fn parse_time(text:&str)->Option<u16> {let (h,m)=text.trim().split_once(':')?;
    let h=h.parse::<u16>().ok()?;let m=m.parse::<u16>().ok()?;(h<24&&m<60).then_some(h*60+m)}
pub fn time_label(minute:u16)->String {format!("{:02}:{:02}",minute/60,minute%60)}
pub fn parse_hours(text:&str)->Option<(u16,u16)> {let (a,b)=text.split_once('-')?;let (a,b)=(parse_time(a)?,parse_time(b)?);(a!=b).then_some((a,b))}
fn within(from:u16,to:u16,now:u16)->bool {if from<to{now>=from&&now<to}else{now>=from||now<to}}

impl PanelThemeDocument {
    /// A saved/exported theme also carries the clock the user is currently seeing.
    /// Palette presets and unknown document fields are retained.
    pub fn include_clock_choice(&mut self,cfg:&GlintConfig) {
        let styles=["minimal","stacked","digits","dots","segment","neon","serif","wide","condensed","pixel","rounded"];
        let colors=["default","amber","cyan","pink","lime","custom","gradient","cover"];
        if !self.clock.is_object(){self.clock=serde_json::json!({});}
        let clock=self.clock.as_object_mut().unwrap();
        clock.insert("style".into(),Value::String(styles[cfg.basic.clock_style as usize].into()));
        clock.insert("color".into(),Value::String(colors[cfg.basic.clock_color_mode as usize].into()));
        clock.insert("custom".into(),Value::String(format!("#{:06X}",cfg.clock_color_hex&0xFFFFFF)));
        clock.insert("gradient".into(),serde_json::json!(cfg.basic.clock_gradient.iter().map(|v|format!("#{:06X}",v&0xFFFFFF)).collect::<Vec<_>>()));
        if self.night.is_some() {
            let setting=cfg.theme_daylight_setting();let (day,night)=self.daylight_hours(&setting);let follows=self.follows_system(&setting);
            let daylight=self.daylight.get_or_insert_with(Default::default);daylight.mode=if follows{"system"}else{"clock"}.into();
            daylight.day=time_label(day);daylight.night=time_label(night);
        }
    }
    /// Recursive custom inheritance, checked before use, then flattened for cheap rendering.
    pub fn resolve_with(&self,library:&[Self])->Result<Self,String> {
        if self.is_resolved{return Ok(self.clone());}
        fn visit(doc:&PanelThemeDocument,library:&[PanelThemeDocument],chain:&mut Vec<String>)->Result<PanelThemeDocument,String> {
            let key=if doc.id.is_empty(){doc.name.clone()}else{doc.id.clone()};
            if chain.contains(&key)||chain.len()>=32{return Err(format!("主题继承形成循环：{}",chain.join(" → ")));}
            chain.push(key);
            let parent=doc.extends.trim();
            let mut base=if parent.is_empty(){PanelThemeDocument::builtin(ThemeKind::Dark)}else{
                let parent_doc=match parent {"dark"=>PanelThemeDocument::builtin(ThemeKind::Dark),"light"=>PanelThemeDocument::builtin(ThemeKind::Light),
                    "glass"=>PanelThemeDocument::builtin(ThemeKind::Glass),_=>library.iter().find(|d|d.id==parent).cloned().ok_or_else(||format!("找不到基础主题：{parent}"))?};
                visit(&parent_doc,library,chain)?
            };
            base.colors.extend(doc.colors.clone());base.apps.extend(doc.apps.clone());
            for (key,value) in &doc.effects {merge_value(base.effects.entry(key.clone()).or_insert(Value::Null),value);}
            if !doc.clock.is_null(){merge_value(&mut base.clock,&doc.clock);}
            for (target,layer) in [(&mut base.night,&doc.night),(&mut base.dusk,&doc.dusk)] {if let Some(layer)=layer{merge_value(target.get_or_insert(Value::Null),layer);}}
            if let Some(daylight)=&doc.daylight {let mut value=serde_json::to_value(base.daylight.clone().unwrap_or_default()).unwrap();
                let own=serde_json::to_value(daylight).unwrap();merge_value(&mut value,&own);base.daylight=serde_json::from_value(value).ok();}
            base.id=doc.id.clone();base.name=doc.name.clone();base.name_en=doc.name_en.clone();base.description=doc.description.clone();base.description_en=doc.description_en.clone();
            base.author=doc.author.clone();base.license=doc.license.clone();base.homepage=doc.homepage.clone();base.source_path=doc.source_path.clone();base.cached_file=doc.cached_file.clone();base.file_error=doc.file_error.clone().or(base.file_error);
            base.seed.extend(doc.seed.clone());base.extra.extend(doc.extra.clone());
            base.swatches=doc.swatches.clone();base.extends=String::new();base.is_resolved=true;chain.pop();Ok(base)
        }
        visit(self,library,&mut Vec::new())
    }
    pub fn validate_extras(&self)->Result<(),String> {
        fn effects(effects:&serde_json::Map<String,Value>)->Result<(),String>{
            if let Some(material)=effects.get("material") && !matches!(material.as_str(),Some("solid"|"glass")){return Err("材质必须为 solid 或 glass".into());}
            for key in ["surfaceGradient","rimGradient"] {if let Some(value)=effects.get(key){let array=value.as_array().ok_or_else(||format!("{key} 必须为颜色列表"))?;
                if array.len()<2||array.len()>16||array.iter().any(|c|c.as_str().and_then(crate::parse_theme_color).is_none()){return Err(format!("{key} 需要 2–16 个合法颜色"));}}}
            for (key,_,min,max,_,_) in crate::theme_settings::THEME_EFFECTS {if let Some(v)=effects.get(key) && v.as_f64().is_none_or(|v|v<min as f64||v>max as f64){return Err(format!("效果 {key} 超出范围"));}}
            Ok(())
        }
        fn clock(clock:&Value)->Result<(),String> {
            if clock.is_null(){return Ok(());}let object=clock.as_object().ok_or("clock 必须是对象")?;
            for key in ["custom"] {if let Some(c)=object.get(key) && c.as_str().is_none_or(|c|!c.is_empty()&&crate::parse_theme_color(c).is_none()){return Err(format!("clock.{key} 颜色无效"));}}
            if let Some(palette)=object.get("palette") {let palette=palette.as_object().ok_or("clock.palette 必须是对象")?;
                if palette.values().any(|c|c.as_str().and_then(crate::parse_theme_color).is_none()){return Err("时钟预设颜色无效".into());}}
            fn stops(value:&Value)->bool {value.as_array().is_some_and(|a|a.len()==3&&a.iter().all(|c|c.as_str().and_then(crate::parse_theme_color).is_some()))}
            if let Some(gradient)=object.get("gradient") && !stops(gradient){return Err("时钟渐变需要正好三个颜色".into());}
            if let Some(groups)=object.get("gradients") {let groups=groups.as_array().ok_or("clock.gradients 必须是列表")?;
                if groups.is_empty()||groups.len()>8||groups.iter().any(|g|g.get("stops").is_none_or(|s|!stops(s))){return Err("时钟渐变预设需要 1–8 组，每组正好三色".into());}}
            Ok(())
        }
        effects(&self.effects.iter().map(|(k,v)|(k.clone(),v.clone())).collect())?;clock(&self.clock)?;
        for layer in [&self.night,&self.dusk].into_iter().flatten(){let object=layer.as_object().ok_or("日夜外观必须是对象")?;
            for key in ["colors","apps"] {if let Some(values)=object.get(key){let values=values.as_object().ok_or_else(||format!("{key} 必须是对象"))?;
                if values.values().any(|c|c.as_str().and_then(crate::parse_theme_color).is_none()){return Err(format!("日夜外观 {key} 颜色无效"));}}}
            if let Some(value)=object.get("effects"){effects(value.as_object().ok_or("日夜效果必须是对象")?)?;}
            if let Some(value)=object.get("clock"){clock(value)?;}
        }
        if let Some(d)=&self.daylight {
            if !matches!(d.mode.as_str(),""|"clock"|"system"){return Err("daylight.mode 必须为 clock 或 system".into());}
            if (!d.day.is_empty()&&parse_time(&d.day).is_none())||(!d.night.is_empty()&&parse_time(&d.night).is_none()){return Err("日夜时间应为 HH:mm".into());}
            if d.dusk_minutes.is_some_and(|v|!(15..=180).contains(&v)){return Err("黄昏时长应为 15–180 分钟".into());}
        }
        Ok(())
    }
    pub fn daylight_hours(&self,setting:&str)->(u16,u16) {parse_hours(setting).unwrap_or_else(||{
        let day=self.daylight.as_ref().and_then(|d|parse_time(&d.day)).unwrap_or(390);
        let night=self.daylight.as_ref().and_then(|d|parse_time(&d.night)).unwrap_or(1110);
        if day==night{(390,1110)}else{(day,night)}
    })}
    pub fn follows_system(&self,setting:&str)->bool {setting=="system"|| (setting.is_empty()&&self.daylight.as_ref().is_some_and(|d|d.mode=="system"))}
    pub fn look_at(&self,system_dark:bool,minute:u16,setting:&str)->Self {
        let mut doc=self.clone();if doc.night.is_none(){return doc;}
        let (day,night)=doc.daylight_hours(setting);
        let night_due=if doc.follows_system(setting){system_dark}else{!within(day,night,minute%1440)};
        let length=(night+1440-day)%1440;let dusk_minutes=doc.daylight.as_ref().and_then(|d|d.dusk_minutes).unwrap_or(60).clamp(15,180).min(length);
        let dusk_due=!doc.follows_system(setting)&&!night_due&&within((night+1440-dusk_minutes)%1440,night,minute%1440);
        let layer=if night_due{doc.night.clone()}else if dusk_due{doc.dusk.clone()}else{None};
        if let Some(layer)=layer && let Some(object)=layer.as_object(){
            for (key,target) in [("colors",&mut doc.colors),("apps",&mut doc.apps)] {if let Some(values)=object.get(key).and_then(Value::as_object){for (k,v) in values{if let Some(v)=v.as_str(){target.insert(k.clone(),v.into());}}}}
            if let Some(values)=object.get("effects").and_then(Value::as_object){for (k,v) in values{merge_value(doc.effects.entry(k.clone()).or_insert(Value::Null),v);}}
            if let Some(clock)=object.get("clock"){merge_value(&mut doc.clock,clock);}
        }
        doc.is_resolved=true;doc
    }

    /// The same three-seed proportions as the original; foreground stays legible when
    /// the background changes from dark to light. Advanced token edits remain explicit.
    pub fn derive_seed(&mut self,key:&str,value:Color4) {
        let resolved=self.resolved();let old=resolved.colors.get("surface").and_then(|c|crate::parse_theme_color(c)).unwrap_or(Color4::from_hex(0,1.0));
        let mut surface=old;let mut fg=resolved.colors.get("textPrimary").and_then(|c|crate::parse_theme_color(c)).unwrap_or(Color4::from_hex(0xF5F5F7,1.0));
        let mut accent=resolved.colors.get("accent").and_then(|c|crate::parse_theme_color(c)).unwrap_or(Color4::from_hex(0x0A84FF,1.0));
        let value=value.with_alpha(1.0);match key {"surface"=>surface=value,"textPrimary"=>fg=value,"accent"=>accent=value,_=>return}
        self.colors.insert(key.into(),hex(value));let dark=luminance(surface)<0.18;let flipped=dark!=(luminance(old)<0.18);
        if key=="surface"&&flipped&&contrast(fg,surface)<4.5{fg=Color4::from_hex(if dark{0xF5F5F7}else{0x1D1D1F},1.0);self.colors.insert("textPrimary".into(),hex(fg));}
        if key!="accent" {
            self.colors.insert("clock".into(),hex(fg));
            for (key,d,l) in [("textSecondary",0x9E,0xB8),("textTertiary",0x8C,0xA0),("equalizer",0x9E,0x8C),("menuDetail",0x80,0x8C),
                ("hairline",0x17,0x14),("track",0x32,0x35),("ringTrack",0x32,0x35),("fill",0x12,0x0D),("fillSelected",0x24,0x1A),("hover",0x18,0x12),
                ("pressed",0x24,0x1F),("outline",0x24,0x26),("popupBorder",0x24,0x24),("coverPlaceholder",0x0F,0x0D),("coverOutline",0x14,0x1A),
                ("rim",0x12,0x1F),("switchFill",0x0F,0x0A),("seekRail",0x2E,0x24),("rowDivider",0x0D,0x0F),("rowHover",0x0A,0x0A),
                ("tooltipBorder",0x38,0x29),("bubbleBorder",0x1A,0x24)] {self.colors.insert(key.into(),hex(fg.with_alpha(if dark{d}else{l} as f32/255.0)));}
            for (key,d,l) in [("popup",0.10,-0.8),("input",0.06,0.045),("tooltip",0.12,-0.8),("bubble",0.17,-0.8),("scrollThumb",0.33,0.30),("indicator",0.58,0.34),("indicatorProgress",0.35,0.85)] {
                let amount: f32=if dark{d}else{l};let to=if amount<0.0{Color4::from_hex(0xFFFFFF,1.0)}else{fg};let t=amount.abs();
                self.colors.insert(key.into(),hex(Color4::rgba(surface.r+(to.r-surface.r)*t,surface.g+(to.g-surface.g)*t,surface.b+(to.b-surface.b)*t,1.0)));
            }
        }
        if key=="accent"||flipped {let white=Color4::from_hex(0xFFFFFF,1.0);let black=Color4::from_hex(0,1.0);
            self.colors.insert("onAccent".into(),hex(if contrast(white,accent)>=contrast(black,accent){white}else{black}));
            self.colors.insert("rangeFill".into(),hex(accent.with_alpha(if dark{0x38}else{0x2E} as f32/255.0)));
        }
    }
}

impl GlintConfig {
    pub fn theme_daylight_setting(&self)->String {
        if !self.basic.theme_daylight.is_empty(){return self.basic.theme_daylight.clone();}
        if self.basic.theme_follow_system{return "system".into();}
        if (self.basic.theme_day_start,self.basic.theme_night_start)!=(390,1110){return format!("{}-{}",time_label(self.basic.theme_day_start),time_label(self.basic.theme_night_start));}
        String::new()
    }
    pub fn choose_theme_id(&mut self,id:&str)->bool {
        let old=self.current_theme_document();let to=match id {"dark"=>PanelThemeDocument::builtin(ThemeKind::Dark),"light"=>PanelThemeDocument::builtin(ThemeKind::Light),"glass"=>PanelThemeDocument::builtin(ThemeKind::Glass),
            _=>match self.basic.own_themes.iter().find(|t|t.id==id){Some(t)=>t.clone(),None=>return false}};
        let Ok(next)=to.resolve_with(&self.basic.own_themes)else{return false;};
        if old.id==id{return true;}
        self.basic.theme_choices.insert(old.id.clone(),crate::theme_settings::ThemeClockChoice{style:self.basic.clock_style,color:self.basic.clock_color_mode,
            custom:self.clock_color_hex,gradient:self.basic.clock_gradient.clone(),daylight:self.theme_daylight_setting()});
        let previous=self.clock_gradient_presets();self.theme=next.kind();self.basic.panel_theme_id=id.into();self.active_theme=None;
        if let Some(choice)=self.basic.theme_choices.get(id).cloned() {self.basic.clock_style=choice.style;self.basic.clock_color_mode=choice.color;self.clock_color_hex=choice.custom;
            self.basic.clock_gradient=choice.gradient;self.basic.theme_daylight=choice.daylight;}
        else {
            if let Some(i)=previous.iter().position(|(_,stops)|*stops==self.basic.clock_gradient) {let choices=self.clock_gradient_presets();self.basic.clock_gradient=choices[i.min(choices.len()-1)].1.clone();}
            self.basic.theme_daylight=String::new();self.apply_theme_clock(&next);
        }
        self.basic.theme_follow_system=false;self.basic.theme_day_start=390;self.basic.theme_night_start=1110;true
    }
    pub fn apply_theme_clock(&mut self,doc:&PanelThemeDocument) {
        let style=doc.clock.get("style").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        let names=["minimal","stacked","digits","dots","segment","neon","serif","wide","condensed","pixel","rounded"];
        if let Some(i)=names.iter().position(|n|*n==style){self.basic.clock_style=ClockStyle::ALL[i];}
        let color=doc.clock.get("color").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        let mode=match color.as_str(){"default"|"white"=>Some(ClockColorMode::White),"amber"=>Some(ClockColorMode::Amber),"cyan"=>Some(ClockColorMode::Cyan),"pink"=>Some(ClockColorMode::Pink),
            "lime"=>Some(ClockColorMode::Lime),"custom"=>Some(ClockColorMode::Custom),"gradient"=>Some(ClockColorMode::Gradient),"cover"=>Some(ClockColorMode::Cover),_=>None};
        if let Some(mode)=mode{self.basic.clock_color_mode=mode;}
        if mode==Some(ClockColorMode::Custom) && let Some(c)=doc.clock.get("custom").and_then(Value::as_str).and_then(crate::parse_theme_color) {
            self.clock_color_hex=((c.r*255.0).round() as u32)<<16|((c.g*255.0).round() as u32)<<8|(c.b*255.0).round() as u32;
        }
        if mode==Some(ClockColorMode::Gradient) && let Some(stops)=doc.clock.get("gradient").and_then(Value::as_array) && stops.len()==3 {
            self.basic.clock_gradient=stops.iter().filter_map(|v|v.as_str().and_then(crate::parse_theme_color)).map(|c|((c.r*255.0).round() as u32)<<16|((c.g*255.0).round() as u32)<<8|(c.b*255.0).round() as u32).collect();
        }
    }
}

#[cfg(test)]mod tests {
    use super::*;
    #[test]fn saved_theme_carries_clock_choice_without_losing_presets_or_authoring_fields(){
        let mut cfg=GlintConfig::default();cfg.basic.clock_style=ClockStyle::Serif;cfg.basic.clock_color_mode=ClockColorMode::Custom;cfg.clock_color_hex=0xCDA1F0;
        let mut doc=PanelThemeDocument::builtin(ThemeKind::Glass).resolved();let presets=doc.clock["palette"].clone();
        doc.extra.insert("fixture".into(),serde_json::json!({"kept":true}));doc.include_clock_choice(&cfg);doc.validate().unwrap();
        assert_eq!(doc.clock["style"],"serif");assert_eq!(doc.clock["custom"],"#CDA1F0");assert_eq!(doc.clock["palette"],presets);
        let mut fresh=GlintConfig::default();fresh.apply_theme_clock(&doc);assert_eq!(fresh.basic.clock_style,ClockStyle::Serif);assert_eq!(fresh.clock_color_hex,cfg.clock_color_hex);
        assert_eq!(doc.extra["fixture"]["kept"],true);
    }
    #[test]fn custom_chain_merges_clock_fields_and_rejects_cycles_or_missing_bases(){
        let a=PanelThemeDocument{id:"a".into(),name:"a".into(),extends:"glass".into(),clock:serde_json::json!({"style":"serif"}),..Default::default()};
        let b=PanelThemeDocument{id:"b".into(),name:"b".into(),extends:"a".into(),clock:serde_json::json!({"color":"cyan"}),..Default::default()};
        let r=b.resolve_with(&[a.clone()]).unwrap();assert_eq!(r.kind(),ThemeKind::Glass);assert_eq!(r.clock["style"],"serif");assert_eq!(r.clock["color"],"cyan");assert!(r.clock.get("gradients").is_some());
        let mut cycle=a;cycle.extends="b".into();assert!(b.resolve_with(&[cycle]).is_err());assert!(b.resolve_with(&[]).is_err());
    }
    #[test]fn day_dusk_night_and_system_keep_the_custom_theme(){
        let raw=PanelThemeDocument{id:"fixture".into(),name:"fixture".into(),night:Some(serde_json::json!({"colors":{"accent":"#FF0000"}})),
            dusk:Some(serde_json::json!({"colors":{"accent":"#FFAA00"}})),..Default::default()};let d=raw.resolved();
        assert_eq!(d.daylight_hours(""),(390,1110));assert_eq!(d.look_at(false,1050,"").colors["accent"],"#FFAA00");
        assert_eq!(d.look_at(false,1110,"").colors["accent"],"#FF0000");assert_eq!(d.look_at(true,720,"system").colors["accent"],"#FF0000");
        assert_eq!(d.look_at(false,720,"system").id,"fixture");assert_eq!(d.look_at(false,720,"system").colors["accent"],d.colors["accent"]);
        assert_eq!(d.look_at(false,100,"20:00-08:00").colors["accent"],d.colors["accent"]);
    }
    #[test]fn theme_choices_return_and_preset_gradients_carry(){
        let mut c=GlintConfig::default();c.basic.clock_style=ClockStyle::Pixel;c.basic.clock_gradient=c.clock_gradient_presets()[2].1.clone();
        assert!(c.choose_theme_id("light"));assert_eq!(c.basic.clock_style,ClockStyle::Minimal);assert!(c.choose_theme_id("dark"));assert_eq!(c.basic.clock_style,ClockStyle::Pixel);
    }
    #[test]fn seeds_derive_related_tokens_and_keep_light_foreground_readable(){let mut doc=PanelThemeDocument::builtin(ThemeKind::Dark);doc.derive_seed("surface",Color4::from_hex(0xFAFAFC,1.0));
        assert_eq!(doc.colors["textPrimary"],"#1D1D1F");assert_ne!(doc.colors["input"],"#0F0F11");assert_eq!(doc.kind(),ThemeKind::Light);}
    #[test]fn layer_and_clock_validation_is_not_silently_ignored(){let mut doc=PanelThemeDocument::builtin(ThemeKind::Dark);doc.night=Some(serde_json::json!({"colors":{"surface":"bad"}}));assert!(doc.validate().is_err());
        doc.night=None;doc.clock=serde_json::json!({"gradients":[{"stops":["#FFFFFF"]}]});assert!(doc.validate().is_err());}
}
