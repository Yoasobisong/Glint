//! DeviceStrip.cs / DeviceInks / DeviceGlyphs port from BrimDeck (Apache-2.0).
//! Compact device selection never alters the expanded list or device settings.
use glint_core::{Color4,DeviceBattery,DeviceKind,GlintConfig,MonitorColors,ThemePalette};
use glint_render::{DeviceGlyph,UiPainter};

/// The compact row follows the listening device first. Keep all enabled audio
/// batteries (e.g. two earbuds); other devices are the fallback, not extra clutter.
pub(crate) fn visible<'a>(cfg:&GlintConfig,batteries:&'a [DeviceBattery])->Vec<&'a DeviceBattery> {
    let mut shown=cfg.visible_batteries(batteries,true);
    let audio=|b:&&DeviceBattery|matches!(glyph(b),DeviceGlyph::Headphones|DeviceGlyph::Earbuds);
    if shown.iter().any(audio){shown.retain(audio);}
    shown
}

#[derive(Debug,Clone,Copy)]
pub(crate) struct Metrics {
    pub ring:f32,pub row:f32,pub width:f32,pub gap:f32,
    pub stroke:f32,pub icon:f32,pub font:f32,pub figure_x:f32,pub baseline:f32,pub badge:f32,pub badge_cut:f32,
}
pub(crate) fn metrics(cfg:&GlintConfig,scale:f32)->Metrics {
    let scale=if scale.is_finite()&&scale>0.0{scale}else{1.0};
    let whole=|v:f32| (v*scale).round()/scale;
    let ring=whole(20.0).max(4.0/scale);let row=whole(24.0).max(1.0/scale);
    let font=((11.5*scale*2.0).round()/2.0).max(1.0)/scale;
    let figure=glint_render::compact_figure_metrics(&cfg.ui_font,&cfg.language,font);
    let figure_x=ring+whole(4.0);
    let badge=whole(7.5);let badge_cut=1.5_f32.max(badge*scale*0.18)/scale;
    Metrics {ring,row,width:if cfg.device_show_figures{figure_x+(figure.width*scale).ceil()/scale}else{ring},
        gap:whole(if cfg.device_show_figures{8.0}else{6.0}),stroke:(1.5*scale).max(1.0)/scale,
        icon:whole(12.0),font,figure_x,baseline:((row*0.5+font*0.36)*scale).round()/scale,badge,badge_cut}
}

pub(crate) fn glyph(bat:&DeviceBattery)->DeviceGlyph {
    let name=bat.name.to_ascii_lowercase();let label=bat.kind_label.to_ascii_lowercase();
    let has=|terms:&[&str]|terms.iter().any(|t|name.contains(t)||label.contains(t));
    // More-specific shapes precede the legacy broad "headphones" inference.
    if has(&["airpods max"]){return DeviceGlyph::Headphones;}
    if has(&["airpods","earbuds","buds","wf-","入耳","耳塞","真无线"]){return DeviceGlyph::Earbuds;}
    if has(&["controller","gamepad","dualshock","dualsense","xbox","手柄"]){return DeviceGlyph::Controller;}
    if has(&["stylus","pencil","surface pen","触控笔","手写笔","数位笔"])
        ||label=="pen"||label=="笔"{return DeviceGlyph::Pen;}
    if has(&["iphone","手机"])||label=="phone"{return DeviceGlyph::Phone;}
    match bat.inferred_kind(){
        DeviceKind::Mouse=>DeviceGlyph::Mouse,DeviceKind::Keyboard=>DeviceGlyph::Keyboard,
        DeviceKind::Headphones=>DeviceGlyph::Headphones,DeviceKind::Speaker=>DeviceGlyph::Output,
        DeviceKind::Laptop|DeviceKind::Other=>DeviceGlyph::Battery,
    }
}

fn readable(ink:Color4,surface:Color4,ratio:f64)->Color4 {
    use glint_core::theme_readability::contrast;
    if contrast(ink,surface)>=ratio{return ink;}
    let target=if contrast(Color4::from_hex(0xffffff,1.0),surface)>contrast(Color4::from_hex(0,1.0),surface){1.0}else{0.0};
    let mix=|t:f32|Color4::rgba(ink.r+(target-ink.r)*t,ink.g+(target-ink.g)*t,ink.b+(target-ink.b)*t,1.0);
    let (mut lo,mut hi)=(0.0,1.0);for _ in 0..16{let mid=(lo+hi)*0.5;if contrast(mix(mid),surface)>=ratio{hi=mid;}else{lo=mid;}}
    mix(hi)
}
fn inks(bat:&DeviceBattery,cfg:&GlintConfig,pal:&ThemePalette,colors:MonitorColors)->(Color4,Color4) {
    let own=cfg.device_prefs.iter().any(|p|p.name.eq_ignore_ascii_case(&bat.name));
    let ring=if own {Color4::from_hex(cfg.battery_color(&bat.name,bat.percent,bat.charging),1.0)}
        else if bat.charging{Color4::from_hex(0x6BD68A,1.0)}
        else if bat.percent<=cfg.device_low_pct{colors.critical}
        else if bat.percent<=cfg.device_warn_pct{colors.warning}else{pal.text_primary};
    let surface=pal.surface_top.with_alpha(1.0);
    let ring=readable(ring,surface,3.0);
    let figure=if bat.charging||bat.percent>cfg.device_warn_pct{pal.text_primary}else{readable(ring,surface,4.6)};
    (ring,figure)
}
pub(crate) fn draw(p:&mut UiPainter<'_>,bat:&DeviceBattery,cfg:&GlintConfig,pal:&ThemePalette,colors:MonitorColors,scale:f32,alpha:f32) {
    let m=metrics(cfg,scale);let known=bat.percent<=100;let (ring,figure)=inks(bat,cfg,pal,colors);
    let (cx,cy)=(m.ring*0.5,m.row*0.5);let radius=(m.ring-m.stroke)*0.5;
    p.draw_ring(cx,cy,radius,m.stroke,if known{bat.percent as f32/100.0}else{0.0},pal.ring_track.with_alpha(pal.ring_track.a*alpha),ring.with_alpha(alpha));
    p.draw_device_glyph(glyph(bat),cx-m.icon*0.5,cy-m.icon*0.5,m.icon,pal.text_primary.with_alpha(alpha*if known{1.0}else{0.5}));
    if known&&bat.charging{
        let (bx,by)=(cx+radius*0.7071,cy+radius*0.7071);
        let surface=pal.surface_top.with_alpha(alpha);
        p.fill_circle(bx,by,m.badge*0.5+m.badge_cut,surface);
        p.fill_circle(bx,by,m.badge*0.5,ring.with_alpha(alpha));
        let bolt=m.badge*0.66;p.draw_device_glyph(DeviceGlyph::Bolt,bx-bolt*0.5,by-bolt*0.5,bolt,surface);
    }
    if cfg.device_show_figures{
        let text=if known{format!("{}%",bat.percent)}else{"—".into()};
        p.draw_compact_figure(&text,m.figure_x,m.baseline,m.width-m.figure_x,m.font,
            if known{figure.with_alpha(alpha)}else{pal.text_muted.with_alpha(alpha)});
    }
}

#[cfg(test)]mod tests {
    use super::*;
    fn battery(name:&str,label:&str)->DeviceBattery{DeviceBattery{name:name.into(),kind_label:label.into(),percent:75,charging:false}}
    #[test]fn audio_devices_take_priority_and_hidden_audio_does_not_hide_the_fallback(){
        let mut cfg=GlintConfig::default();let all=vec![battery("Mouse","鼠标"),battery("WH-CH720N","耳机"),battery("AirPods Pro","耳机")];
        assert_eq!(visible(&cfg,&all).iter().map(|b|b.name.as_str()).collect::<Vec<_>>(),vec!["WH-CH720N","AirPods Pro"]);
        assert_eq!(visible(&cfg,&all[..1])[0].name,"Mouse");
        for name in ["WH-CH720N","AirPods Pro"]{let mut pref=cfg.device_pref(name);pref.show_collapsed=false;cfg.upsert_device_pref(pref);}
        assert_eq!(visible(&cfg,&all).iter().map(|b|b.name.as_str()).collect::<Vec<_>>(),vec!["Mouse"]);
        assert_eq!(cfg.visible_batteries(&all,false).len(),3);
    }
    #[test]fn device_shapes_match_the_original_family(){
        for (name,label,want) in [("PRO 2 LIGHTSPEED","鼠标",DeviceGlyph::Mouse),("MX Keys","键盘",DeviceGlyph::Keyboard),
            ("WH-CH720N","耳机",DeviceGlyph::Headphones),("AirPods Max","耳机",DeviceGlyph::Headphones),
            ("AirPods Pro","耳机",DeviceGlyph::Earbuds),("WF-1000XM5","耳机",DeviceGlyph::Earbuds),
            ("DualSense","蓝牙",DeviceGlyph::Controller),("Surface Pen","蓝牙",DeviceGlyph::Pen),
            ("iPhone","蓝牙",DeviceGlyph::Phone),("JBL","音箱",DeviceGlyph::Output),("本机电池","本机",DeviceGlyph::Battery),
            ("Unknown peripheral","蓝牙",DeviceGlyph::Battery)]{assert_eq!(glyph(&battery(name,label)),want,"{name}");}
    }
    #[test]fn ring_has_exact_outer_diameter_and_figure_gap(){
        let mut cfg=GlintConfig::default();cfg.device_show_figures=true;
        for scale in [0.75,1.0,1.2,1.5,2.0]{let m=metrics(&cfg,scale);let r=(m.ring-m.stroke)*0.5;
            assert!(((2.0*r+m.stroke)*scale-(20.0*scale).round()).abs()<0.001);
            assert!((m.gap*scale-(8.0*scale).round()).abs()<0.001);
            assert!((m.badge_cut*scale-1.5_f32.max((7.5*scale).round()*0.18)).abs()<0.001);
            let exact=glint_render::compact_figure_metrics(&cfg.ui_font,&cfg.language,m.font).width;
            assert!(m.width-m.figure_x>=exact-0.001);assert!(m.width-m.figure_x<exact+1.0/scale+0.001);
        }
        let m=metrics(&cfg,1.0);assert_eq!(m.figure_x,24.0);assert_eq!(m.icon,12.0);assert_eq!(m.badge,8.0);assert_eq!(m.baseline,16.0);
        cfg.device_show_figures=false;let m=metrics(&cfg,1.0);assert_eq!((m.width,m.gap),(20.0,6.0));
    }
    #[test]fn default_normal_ink_is_text_not_green_and_low_figures_are_readable(){
        let cfg=GlintConfig::default();let mut bat=battery("Mouse","鼠标");
        for light in [false,true]{let pal=if light{glint_core::ThemeKind::Light}else{glint_core::ThemeKind::Dark}.palette();
            let colors=MonitorColors::new(&cfg,&pal,light);bat.percent=75;bat.charging=false;
            let (ring,figure)=inks(&bat,&cfg,&pal,colors);assert_eq!(ring,pal.text_primary);assert_eq!(figure,pal.text_primary);
            bat.percent=10;let (_,figure)=inks(&bat,&cfg,&pal,colors);
            assert!(glint_core::theme_readability::contrast(figure,pal.surface_top.with_alpha(1.0))>=4.599);
            bat.charging=true;let (_,figure)=inks(&bat,&cfg,&pal,colors);assert_eq!(figure,pal.text_primary);
        }
    }
}
