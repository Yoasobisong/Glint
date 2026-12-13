//! Shared settings, saved profile values and transient display/rule overrides have separate scopes.
use std::collections::{BTreeMap,HashSet};
use serde_json::Value;
use crate::{GlintConfig,SettingsProfile,ProfileRuleDisplay};

const GLOBAL:&[&str]=&["config_version","show_tray_icon","resource_mode","ui_theme_mode","language","ui_font","font_apply_settings",
    "click_through","click_through_panel","click_through_keyboard","deepseek_api_key","device_prefs","clipboard_record","clipboard_max_items",
    "usage_settings","usage_show_deepseek","usage_show_antigravity","usage_show_claude","usage_show_codex","usage_show_cursor",
    "agent_watch_claude","agent_watch_codex","agent_watch_antigravity"];
const BASIC_GLOBAL:&[&str]=&["profiles","current_profile","profile_rules","display_primary","displays","hotkeys","own_themes"];

#[derive(Debug,Clone)]
pub struct RuntimeScope {pub profile_id:Option<u64>,pub source:Value,pub before:Value}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub struct DisplayResolution {pub shown:bool,pub profile_id:Option<u64>,pub holding_rule:Option<u64>}

pub fn profile_values(cfg:&GlintConfig)->BTreeMap<String,Value> {
    let mut value=serde_json::to_value(cfg).unwrap_or_default();
    if let Some(obj)=value.as_object_mut(){for key in GLOBAL{obj.remove(*key);}
        if let Some(basic)=obj.get_mut("basic").and_then(Value::as_object_mut){for key in BASIC_GLOBAL{basic.remove(*key);}}
        return obj.iter().map(|(k,v)|(k.clone(),v.clone())).collect();}
    BTreeMap::new()
}
fn overlay(target:&mut Value,patch:&Value) {
    if let (Some(old),Some(new))=(target.as_object_mut(),patch.as_object()) {if new.is_empty(){old.clear();return;}for (k,v) in new {
        if v.is_null(){old.remove(k);continue;}
        if let Some(prev)=old.get_mut(k) {overlay(prev,v);}else{old.insert(k.clone(),v.clone());}
    }}else{*target=patch.clone();}
}
pub fn with_values(source:&GlintConfig,values:&BTreeMap<String,Value>)->GlintConfig {
    let mut all=serde_json::to_value(source).unwrap_or_default();
    let defaults=profile_values(&GlintConfig::default());
    // Old profiles take defaults for missing fields, never the previous profile's settings.
    overlay(&mut all,&serde_json::to_value(defaults).unwrap_or_default());
    // Filter out unknown/old global members even if a hand-edited profile contains them.
    let mut picked=values.clone();for key in GLOBAL{picked.remove(*key);}
    if let Some(basic)=picked.get_mut("basic").and_then(Value::as_object_mut){for key in BASIC_GLOBAL{basic.remove(*key);}}
    if !picked.is_empty(){overlay(&mut all,&serde_json::to_value(picked).unwrap_or_default());}
    let mut cfg:GlintConfig=serde_json::from_value(all).unwrap_or_else(|_|source.clone());cfg.runtime_scope=None;cfg.active_theme=None;cfg
}
/// A recursively field-granular patch: concurrent changes to another field/profile survive.
fn difference(before:&Value,after:&Value)->Option<Value> {
    if before==after{return None;}
    if let (Some(b),Some(a))=(before.as_object(),after.as_object()) {
        let mut changed=serde_json::Map::new();for (k,v) in a {if let Some(delta)=difference(b.get(k).unwrap_or(&Value::Null),v){changed.insert(k.clone(),delta);}}
        for k in b.keys().filter(|k|!a.contains_key(*k)){changed.insert(k.clone(),Value::Null);}
        return Some(Value::Object(changed));
    }
    Some(after.clone())
}

impl GlintConfig {
    pub fn activate_next_profile(&mut self)->bool {
        let n=self.basic.profiles.len();if n==0{return false;}
        let index=self.basic.current_profile.and_then(|id|self.basic.profiles.iter().position(|p|p.id==id)).map_or(0,|i|(i+1)%n);
        self.activate_profile(self.basic.profiles[index].id)
    }
    pub fn source_config(&self)->Self {
        self.runtime_scope.as_ref().and_then(|s|serde_json::from_value(s.source.clone()).ok()).unwrap_or_else(||{let mut c=self.clone();c.runtime_scope=None;c})
    }
    pub fn next_profile_name(&self)->String {
        for n in 1..=21{let name=if self.language=="en-US"{format!("Profile {n}")}else{format!("配置 {n}")};
            if !self.basic.profiles.iter().any(|p|p.name.eq_ignore_ascii_case(&name)){return name;}}
        "配置".into()
    }
    pub fn duplicate_profile(&mut self,id:u64)->Option<u64> {
        if self.basic.profiles.len()>=20{return None;}
        let values=if self.runtime_scope.as_ref().is_some_and(|s|s.profile_id==Some(id)) {self.profile_values()}
            else if Some(id)==self.basic.current_profile {self.source_config().profile_values()}
            else{self.basic.profiles.iter().find(|p|p.id==id)?.values.clone()};
        let new=self.basic.profiles.iter().map(|p|p.id).max().unwrap_or(0)+1;let name=self.next_profile_name();
        self.basic.profiles.push(SettingsProfile{id:new,name,values});Some(new)
    }
    pub fn normalize_profiles(&mut self) {
        let mut ids=HashSet::new();self.basic.profiles.retain(|p|p.id!=0&&ids.insert(p.id));self.basic.profiles.truncate(20);
        if self.basic.profiles.is_empty(){let values=self.profile_values();let name=self.next_profile_name();self.basic.profiles.push(SettingsProfile{id:1,name,values});self.basic.current_profile=Some(1);}
        if self.basic.current_profile.is_none_or(|id|!self.basic.profiles.iter().any(|p|p.id==id)) {self.basic.current_profile=self.basic.profiles.first().map(|p|p.id);}
        let known:HashSet<_>=self.basic.profiles.iter().map(|p|p.id).collect();let mut names=HashSet::new();
        for p in &mut self.basic.profiles {
            let clean=p.name.split_whitespace().collect::<Vec<_>>().join(" ");let base=if clean.is_empty(){format!("配置 {}",p.id)}else{clean.chars().take(40).collect()};
            let mut name=base.clone();for n in 2..22{if names.insert(name.to_lowercase()){break;}let suffix=format!(" {n}");name=format!("{}{}",base.chars().take(40-suffix.chars().count()).collect::<String>(),suffix);}
            p.name=name;
        }
        let mut rule_ids=HashSet::new();let mut next_id=self.basic.profile_rules.iter().map(|r|r.id).max().unwrap_or(0)+1;
        for r in &mut self.basic.profile_rules {
            if r.id==0||!rule_ids.insert(r.id){r.id=next_id;next_id+=1;rule_ids.insert(r.id);}
            if !r.display_id.is_empty(){r.displays.push(ProfileRuleDisplay{id:std::mem::take(&mut r.display_id),profile_id:(r.profile_id!=0).then_some(r.profile_id),..Default::default()});r.profile_id=0;}
            if !known.contains(&r.profile_id){r.profile_id=0;}
            let mut seen=HashSet::new();r.displays.retain(|d|!d.id.is_empty()&&seen.insert(d.id.clone()));
            for d in &mut r.displays{if d.hidden||d.profile_id.is_some_and(|id|!known.contains(&id)){d.profile_id=None;}}
        }
        self.basic.profile_rules.truncate(32);
        let mut seen=HashSet::new();self.basic.displays.retain(|d|!d.id.is_empty()&&seen.insert(d.id.clone()));
        for d in &mut self.basic.displays{if d.profile_id.is_some_and(|id|!known.contains(&id)){d.profile_id=None;}}
    }
    pub fn resolve_display(&self,id:&str,primary:bool,rule:Option<usize>,ignore_switch:bool)->DisplayResolution {
        let own=self.basic.displays.iter().find(|d|d.id==id);
        let mut shown=if self.basic.display_primary{primary}else{own.is_some_and(|d|d.shown)};
        let rule=rule.and_then(|i|self.basic.profile_rules.get(i)).filter(|r|r.app.enabled);
        let current=rule.filter(|r|!ignore_switch&&r.profile_id!=0).map(|r|r.profile_id).or(self.basic.current_profile);
        let mut profile_id=if self.basic.display_primary{current}else{own.and_then(|d|d.profile_id).or(current)};
        if let Some(rule)=rule && let Some(d)=rule.displays.iter().find(|d|d.id==id){shown=!d.hidden;profile_id=d.profile_id.or(current);}
        DisplayResolution{shown,profile_id,holding_rule:rule.map(|r|r.id)}
    }
    pub fn for_display(&self,resolved:DisplayResolution)->Self {
        let mut cfg=resolved.profile_id.filter(|id|Some(*id)!=self.basic.current_profile).and_then(|id|self.basic.profiles.iter().find(|p|p.id==id))
            .map(|p|with_values(self,&p.values)).unwrap_or_else(||{let mut c=self.clone();c.runtime_scope=None;c});
        cfg.normalize_limits();
        cfg.runtime_scope=Some(RuntimeScope{profile_id:resolved.profile_id,source:serde_json::to_value(self).unwrap_or_default(),before:serde_json::to_value(&cfg).unwrap_or_default()});cfg
    }
    pub fn merge_runtime_edit(&self,latest:&Self)->Self {
        let Some(scope)=self.runtime_scope.as_ref()else{return self.clone();};
        let before:Self=serde_json::from_value(scope.before.clone()).unwrap_or_default();
        let mut root=serde_json::to_value(latest).unwrap_or_default();let after=serde_json::to_value(self).unwrap_or_default();
        // Global edits only when this operation really changed them.
        for key in GLOBAL {if let Some(value)=difference(scope.before.get(*key).unwrap_or(&Value::Null),after.get(*key).unwrap_or(&Value::Null)){root[*key]=value;}}
        for key in BASIC_GLOBAL {if let Some(value)=difference(scope.before.get("basic").and_then(|b|b.get(*key)).unwrap_or(&Value::Null),after.get("basic").and_then(|b|b.get(*key)).unwrap_or(&Value::Null)){root["basic"][*key]=value;}}
        let mut next:Self=serde_json::from_value(root).unwrap_or_else(|_|latest.clone());next.runtime_scope=None;next.active_theme=None;
        if let Some(patch)=difference(&serde_json::to_value(before.profile_values()).unwrap_or_default(),&serde_json::to_value(self.profile_values()).unwrap_or_default()) {
            if scope.profile_id==next.basic.current_profile {let mut all=serde_json::to_value(&next).unwrap_or_default();overlay(&mut all,&patch);next=serde_json::from_value(all).unwrap_or(next);}
            else if let Some(profile)=next.basic.profiles.iter_mut().find(|p|Some(p.id)==scope.profile_id){let mut values=serde_json::to_value(&profile.values).unwrap_or_default();overlay(&mut values,&patch);profile.values=serde_json::from_value(values).unwrap_or_default();}
        }
        next.normalize_limits();next.update_current_profile();next
    }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn monitor_color_removal_does_not_erase_another_displays_changes(){
        use crate::{MonitorRole,MonitorPaletteKind};
        let mut source=GlintConfig::default();source.normalize_limits();let other=source.create_profile(false).unwrap();
        source.set_monitor_color(MonitorRole::Cpu,Some(0x123456));source.set_monitor_color(MonitorRole::Gpu,Some(0xABCDEF));source.update_current_profile();source.activate_profile(1);
        let mut edit=source.for_display(DisplayResolution{shown:true,profile_id:Some(other),holding_rule:None});edit.set_monitor_color(MonitorRole::Cpu,None);
        let mut newer=source.clone();newer.clock_color_hex=0x654321;newer.update_current_profile();
        let saved=edit.merge_runtime_edit(&newer);assert_eq!(saved.clock_color_hex,0x654321);
        let profile=saved.basic.profiles.iter().find(|p|p.id==other).unwrap();let shown=with_values(&saved,&profile.values);
        assert_eq!(shown.monitor_palette,MonitorPaletteKind::Custom);assert!(!shown.monitor_options.custom.colors.contains_key(&MonitorRole::Cpu));
        assert_eq!(shown.monitor_options.custom.colors[&MonitorRole::Gpu],0xABCDEF);
    }
    #[test] fn old_profile_without_monitor_colors_cannot_inherit_the_previous_profiles_overrides(){
        let mut c=GlintConfig::default();c.set_monitor_color(crate::MonitorRole::Cpu,Some(0x123456));c.monitor_options.gpu_key=Some("one".into());
        let shown=with_values(&c,&BTreeMap::new());assert!(shown.monitor_options.custom.colors.is_empty());assert!(shown.monitor_options.gpu_key.is_none());
    }
    #[test]fn next_profile_wraps_and_never_copies_global_settings(){
        let mut cfg=GlintConfig::default();assert!(!cfg.activate_next_profile());cfg.normalize_limits();let second=cfg.create_profile(true).unwrap();
        cfg.deepseek_api_key="fixture".into();cfg.language="en-US".into();assert!(cfg.activate_next_profile());assert_eq!(cfg.basic.current_profile,Some(1));
        assert!(cfg.activate_next_profile());assert_eq!(cfg.basic.current_profile,Some(second));assert_eq!(cfg.deepseek_api_key,"fixture");assert_eq!(cfg.language,"en-US");
    }
    #[test] fn automatic_overrides_do_not_overwrite_shared_or_other_display_settings() {
        let mut source=GlintConfig::default();source.normalize_limits();let id=source.create_profile(false).unwrap();source.activate_profile(1);
        let mut shown=source.for_display(DisplayResolution{shown:true,profile_id:Some(id),holding_rule:Some(4)});shown.panel_scale_pct=150;
        let mut newer=source.clone();newer.language="en-US".into();newer.collapsed_width_dip=900.0;
        let saved=shown.merge_runtime_edit(&newer);assert_eq!(saved.language,"en-US");assert_eq!(saved.collapsed_width_dip,900.0);assert_eq!(saved.basic.current_profile,Some(1));
        assert_eq!(saved.basic.profiles.iter().find(|p|p.id==id).unwrap().values["panel_scale_pct"],150);
    }
    #[test] fn old_profiles_get_defaults_and_cannot_replace_credentials() {
        let mut c=GlintConfig::default();c.panel_scale_pct=180;c.deepseek_api_key="fixture".into();
        let values=BTreeMap::from([("deepseek_api_key".into(),serde_json::json!("wrong"))]);let shown=with_values(&c,&values);
        assert_eq!(shown.panel_scale_pct,100);assert_eq!(shown.deepseek_api_key,"fixture");
    }
    #[test] fn all_displays_resolve_independently_and_rules_can_keep_the_current_profile() {
        let mut c=GlintConfig::default();c.normalize_limits();let own=c.create_profile(false).unwrap();c.activate_profile(1);c.basic.display_primary=false;
        c.basic.displays=vec![crate::DisplayPreference{id:"one".into(),shown:true,..Default::default()},crate::DisplayPreference{id:"two".into(),shown:true,profile_id:Some(own),..Default::default()}];
        c.basic.profile_rules.push(crate::ProfileRule{id:7,displays:vec![ProfileRuleDisplay{id:"one".into(),hidden:true,..Default::default()}],..Default::default()});
        assert!(!c.resolve_display("one",true,Some(0),false).shown);assert_eq!(c.resolve_display("two",false,Some(0),false).profile_id,Some(own));
        assert!(c.resolve_display("one",true,None,false).shown);
    }
    #[test] fn the_active_profile_cannot_be_removed_or_overwritten_by_copy() {
        let mut c=GlintConfig::default();c.normalize_limits();assert!(!c.remove_profile(1));let copy=c.duplicate_profile(1).unwrap();assert_eq!(c.basic.current_profile,Some(1));assert!(c.remove_profile(copy));
    }
    #[test] fn copying_global_current_while_editing_another_display_keeps_the_correct_source() {
        let mut c=GlintConfig::default();c.normalize_limits();c.panel_scale_pct=125;
        let other=c.create_profile(false).unwrap();c.panel_scale_pct=160;c.update_current_profile();c.activate_profile(1);
        let mut scoped=c.for_display(DisplayResolution{shown:true,profile_id:Some(other),holding_rule:Some(3)});
        scoped.panel_scale_pct=180;
        let global_copy=scoped.duplicate_profile(1).unwrap();let local_copy=scoped.duplicate_profile(other).unwrap();
        assert_eq!(scoped.basic.profiles.iter().find(|p|p.id==global_copy).unwrap().values["panel_scale_pct"],125);
        assert_eq!(scoped.basic.profiles.iter().find(|p|p.id==local_copy).unwrap().values["panel_scale_pct"],180);
        let saved=scoped.merge_runtime_edit(&c);assert_eq!(saved.panel_scale_pct,125);assert_eq!(saved.basic.current_profile,Some(1));
        assert!(saved.basic.profiles.iter().any(|p|p.id==global_copy));
    }
    #[test] fn scoped_creation_switch_and_removal_do_not_erase_shared_settings() {
        let mut c=GlintConfig::default();c.normalize_limits();let second=c.create_profile(false).unwrap();c.activate_profile(1);
        c.deepseek_api_key="fixture".into();c.basic.displays.push(crate::DisplayPreference{id:"two".into(),shown:true,profile_id:Some(second),..Default::default()});
        let mut edit=c.for_display(DisplayResolution{shown:true,profile_id:Some(second),holding_rule:None});edit.panel_scale_pct=175;
        let copy=edit.create_profile(false).unwrap();assert_eq!(edit.basic.current_profile,Some(copy));assert_eq!(edit.panel_scale_pct,175);
        assert_eq!(edit.deepseek_api_key,"fixture");assert_eq!(edit.basic.displays[0].profile_id,Some(second));
        assert!(!edit.remove_profile(copy));assert!(edit.remove_profile(second));assert_eq!(edit.basic.displays[0].profile_id,None);
    }
}
