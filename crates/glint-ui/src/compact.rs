//! BrimDeck compact row metrics: 24 DIP row, 20 DIP cover, 12/20 DIP quota rings,
//! 16 DIP device dials, 8 DIP part gaps; devices keep 8/6 DIP gaps with/without figures.
use glint_core::{AppSnapshot,CompactPart,CompactStyle,GlintConfig,ScreenEdge};
fn clock_width(cfg:&GlintConfig)->f32{glint_render::clock_reserved_width(cfg.basic.clock_style,cfg.basic.clock_24hour,cfg.compact_clock_seconds,&cfg.ui_font)}
use glint_core::music::{compact_text,compact_cover};
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub(crate) enum Item { MusicCover,Music,Quota(usize),Monitor(glint_core::CompactMonitorItem),Clock,Battery(usize),Transfer }
#[derive(Debug,Clone,Copy)]
pub(crate) struct Slot {pub item:Item,pub width:f32,pub height:f32,pub gap:f32,pub flexible_gap:bool}
#[derive(Debug,Clone)]
pub(crate) struct Plan {pub slots:Vec<Slot>,pub length:f32,pub depth:f32,pub scale:f32,pub padding:f32,pub side:bool}
enum QuotaKind {
    Ring { name: String, shares: Vec<Option<f32>>, letters: bool },
    Figures { text: String },
}
struct Quota { kind: QuotaKind, color: glint_core::Color4, width: f32, stale: bool }
fn figure_text_width(text: &str) -> f32 {
    let w: f32 = text.chars().map(|c| {
        if c == ' ' { 4.0 }
        else if c == '.' || c == ',' || c == ':' { 3.5 }
        else if c.is_ascii() { 6.8 }
        else { 11.5 }
    }).sum();
    (w + 2.0).ceil().max(16.0)
}
fn minute_of_day_from_clock(hhmm: &str) -> u16 {
    if let Some((h, m)) = hhmm.split_once(':') {
        if let (Ok(hh), Ok(mm)) = (h.trim().parse::<u16>(), m.trim().parse::<u16>()) {
            return (hh.min(23) * 60 + mm.min(59)) % (24 * 60);
        }
    }
    0
}
fn quota_color(entry: &glint_core::UsageAppEntry, cfg: &GlintConfig, minute: u16) -> glint_core::Color4 {
    if entry.is_off_peak(minute) && !entry.off_peak_color.is_empty() {
        return entry.resolved_off_peak_color();
    }
    if !entry.theme_color.is_empty() {
        return entry.resolved_theme_color();
    }
    let pal = cfg.panel_palette();
    match entry.quota_source {
        glint_core::UsageProviderId::Claude => pal.claude,
        glint_core::UsageProviderId::Codex => pal.codex,
        glint_core::UsageProviderId::Antigravity => pal.antigravity,
        _ => entry.resolved_theme_color(),
    }
}
fn quotas(data:&AppSnapshot,cfg:&GlintConfig)->Vec<Quota> {
    use glint_core::usage_spec::{AppQuotaAppearance, QuotaRingStyle, compute_quota_ring, figure_choices, resolve_quota_snapshot};
    let diameter = if cfg.usage_settings.ring_style == QuotaRingStyle::Single { 12.0 } else { 20.0 };
    if !data.usage.providers_v2.is_empty() {
        let en = cfg.language == "en-US";
        let minute = minute_of_day_from_clock(&data.clock_hhmm);
        let enabled = cfg.usage_settings.enabled_apps();
        let mut out = Vec::new();
        // BrimDeck MainWindow.Music.cs: Rings first, then Figures; Hidden entries are omitted.
        for entry in enabled.iter().filter(|e| e.quota_appearance == AppQuotaAppearance::Rings) {
            let snapshot = resolve_quota_snapshot(entry, &data.usage.providers_v2);
            let remaining = entry.ring_remaining.unwrap_or(cfg.usage_settings.ring_remaining);
            let ring = compute_quota_ring(&snapshot, Some(entry), cfg.usage_settings.ring_style, remaining);
            // Balance-only sources with no target have empty shares and get no fake ring.
            if ring.shares.is_empty() {
                continue;
            }
            out.push(Quota {
                kind: QuotaKind::Ring {
                    name: entry.name(en),
                    shares: ring.shares.iter().map(|s| s.map(|v| (v / 100.0) as f32)).collect(),
                    letters: entry.ring_letters.unwrap_or(cfg.usage_settings.ring_letters),
                },
                color: quota_color(entry, cfg, minute),
                width: diameter,
                stale: snapshot.last_seen_at_epoch.is_some() && !snapshot.live_quota,
            });
        }
        for entry in enabled.iter().filter(|e| e.quota_appearance == AppQuotaAppearance::Figures) {
            let snapshot = resolve_quota_snapshot(entry, &data.usage.providers_v2);
            let metrics = figure_choices(&snapshot, Some(entry));
            if metrics.is_empty() {
                continue;
            }
            let text = metrics
                .iter()
                .map(|m| m.value_text())
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            if text.is_empty() {
                continue;
            }
            let width = figure_text_width(&text);
            out.push(Quota {
                kind: QuotaKind::Figures { text },
                color: quota_color(entry, cfg, minute),
                width,
                stale: snapshot.last_seen_at_epoch.is_some() && !snapshot.live_quota,
            });
        }
        return out;
    }
    data.usage.providers.iter().map(|q| Quota {
        kind: QuotaKind::Ring {
            name: q.name.clone(),
            shares: vec![q.primary_frac.or(q.quota_fraction).map(|v| if cfg.usage_settings.ring_remaining { 1.0 - v } else { v })],
            letters: cfg.usage_settings.ring_letters,
        },
        color: q.color,
        width: diameter,
        stale: false,
    }).collect()
}
pub(crate) fn music_title<'a>(data:&'a AppSnapshot,cfg:&GlintConfig)->Option<&'a str> {compact_text(&data.audio,cfg)}
fn gap(a:Item,b:Item,side:bool,device_gap:f32)->f32 {
    if side {return 4.0;}
    match (a,b) {(Item::Monitor(_),Item::Monitor(_))=>6.0,(Item::Battery(_),Item::Battery(_))=>device_gap,_=>8.0}
}
fn content(slots:&[Slot],side:bool,device_gap:f32)->f32 {slots.iter().enumerate().map(|(i,s)|
    (if side{s.height}else{s.width})+if i+1<slots.len(){gap(s.item,slots[i+1].item,side,device_gap)}else{0.0}).sum()}
pub(crate) fn offer_visible(data:&AppSnapshot,cfg:&GlintConfig)->bool {
    cfg.compact_show_transfer && cfg.collapsed_pref().style!=CompactStyle::Line && data.hub.incoming_offer.is_some()
}
/// One layout for drawing and hit testing, also on vertical screen edges.
pub(crate) fn offer_buttons(r:crate::RectDip,cfg:&GlintConfig)->(crate::RectDip,crate::RectDip) {
    let s=cfg.collapsed_pref().height/32.0;
    let side=matches!(cfg.collapsed_pref().edge,ScreenEdge::Left|ScreenEdge::Right);
    let (x,y)=if side {(r.x+(r.w-88.0*s)*0.5,r.y+r.h-32.0*s)}else{(r.x+r.w-104.0*s,r.y+(r.h-22.0*s)*0.5)};
    (crate::RectDip::new(x,y,40.0*s,22.0*s),crate::RectDip::new(x+46.0*s,y,42.0*s,22.0*s))
}
pub(crate) fn offer_action(r:crate::RectDip,data:&AppSnapshot,cfg:&GlintConfig,x:f32,y:f32)->Option<crate::UiAction> {
    if !offer_visible(data,cfg){return None;}
    let (reject,accept)=offer_buttons(r,cfg);
    if reject.contains(x,y){Some(crate::UiAction::RefuseLocalSendOffer)}
    else if accept.contains(x,y){Some(crate::UiAction::AcceptLocalSendOffer)}else{None}
}
fn offer_summary(o:&glint_core::IncomingTransferOffer)->String {
    if o.is_text || o.total_bytes==0 {return o.summary.clone();}
    let n=o.total_bytes as f64;
    let size=if n>=1073741824.0{format!("{:.1} GB",n/1073741824.0)}else if n>=1048576.0{format!("{:.1} MB",n/1048576.0)}else if n>=1024.0{format!("{:.1} KB",n/1024.0)}else{format!("{} B",o.total_bytes)};
    format!("{} · {}",o.summary,size)
}
fn draw_offer(p:&mut glint_render::UiPainter<'_>,r:crate::RectDip,data:&AppSnapshot,cfg:&GlintConfig,ui:&crate::UiViewState,pal:&glint_core::ThemePalette,alpha:f32) {
    use glint_render::{TextStyle,TextAlign};
    let Some(o)=data.hub.incoming_offer.as_ref()else{return;};
    let s=cfg.collapsed_pref().height/32.0;
    let side=matches!(cfg.collapsed_pref().edge,ScreenEdge::Left|ScreenEdge::Right);
    let (reject,accept)=offer_buttons(r,cfg);
    let primary=pal.text_primary.with_alpha(alpha);
    let secondary=pal.text_secondary.with_alpha(pal.text_secondary.a*alpha);
    // v6 LocalSend glowing cyan pulse dot (#38bdf8) with soft aura halo
    let ix = r.x + 17.0 * s;
    let iy = if side { r.y + 17.0 * s } else { r.y + r.h * 0.5 };
    let cyan = glint_core::Color4::from_hex(0x38BDF8, alpha);
    p.fill_circle(ix, iy, 7.0 * s, cyan.with_alpha(0.24 * alpha));
    p.fill_circle(ix, iy, 4.2 * s, cyan.with_alpha(0.96 * alpha));
    p.fill_circle(ix - 0.8 * s, iy - 0.8 * s, 1.4 * s, glint_core::Color4::new(0.92, 0.99, 1.0, 0.85 * alpha));
    let name_style=TextStyle::Sized{dip:12.0*s,semibold:true,align:TextAlign::Left};
    let meta_style=TextStyle::Sized{dip:11.5*s,semibold:false,align:TextAlign::Left};
    if side {
        p.draw_text(&o.peer_alias,r.x+30.0*s,r.y+5.0*s,(r.w-42.0*s).max(1.0),24.0*s,name_style,primary);
        p.draw_text(&offer_summary(o),r.x+12.0*s,r.y+30.0*s,(r.w-24.0*s).max(1.0),22.0*s,meta_style,secondary);
    }else{
        let x=r.x+30.0*s;let available=(reject.x-x-12.0*s).max(1.0);
        let name_w=p.measure_text_width(&o.peer_alias,name_style).min(available*0.45);
        p.draw_text(&o.peer_alias,x,r.y,name_w,r.h,name_style,primary);
        p.draw_text(&offer_summary(o),x+name_w+8.0*s,r.y,(available-name_w-8.0*s).max(1.0),r.h,meta_style,secondary);
    }
    for (b,label,green) in [(reject,if cfg.language=="en-US"{"Reject"}else{"拒绝"},false),(accept,if cfg.language=="en-US"{"Accept"}else{"接收"},true)] {
        let hover=ui.hovered_pt.is_some_and(|(x,y)|b.contains(x,y));
        let color=if green{glint_core::Color4::from_hex(if hover{0x41E576}else{0x20D45C},alpha)}else{pal.text_primary.with_alpha(if hover{0.18*alpha}else{0.10*alpha})};
        p.fill_round_rect(b.x,b.y,b.w,b.h,b.h*0.5,color);
        p.draw_text(label,b.x,b.y,b.w,b.h,TextStyle::Sized{dip:11.0*s,semibold:true,align:TextAlign::Center},if green{glint_core::Color4::from_hex(0x07190D,alpha)}else{primary});
    }
}
pub(crate) fn plan(data:&AppSnapshot,cfg:&GlintConfig)->Plan {
    let pref=cfg.collapsed_pref();let side=matches!(pref.edge,ScreenEdge::Left|ScreenEdge::Right);
    if pref.style==CompactStyle::Line {return Plan{slots:Vec::new(),length:pref.width,depth:pref.height,scale:1.0,padding:0.0,side};}
    let scale=pref.height/32.0;let device=crate::compact_devices::metrics(cfg,scale);let padding=if pref.style==CompactStyle::Notch{30.0}else{16.0};
    if offer_visible(data,cfg) {
        // An actionable offer must not disappear when a manually-sized row is too short.
        return Plan{slots:Vec::new(),length:if side{88.0*scale}else{(480.0*scale).max(if pref.auto_width{0.0}else{pref.width})},depth:if side{220.0*scale}else{pref.height},scale,padding,side};
    }
    let mut slots=Vec::new();let mut push=|item,width,height|slots.push(Slot{item,width,height,gap:0.0,flexible_gap:false});
    if cfg.compact_show_transfer&&data.hub.transfer_progress.is_some() {push(Item::Transfer,if side{160.0}else{240.0},if side{48.0}else{24.0});}
    else {
        // Reordering music moves only its text. The original always anchors the cover first.
        if pref.parts.iter().any(|p|p.shown&&p.part==CompactPart::Music)&&compact_cover(&data.audio,cfg){push(Item::MusicCover,20.0,24.0);}
        for part in pref.parts.iter().filter(|p|p.shown) {match part.part {
            CompactPart::Music=>{
                if let Some(text)=music_title(data,cfg) {
                    let follow=if cfg.music_compact_text==1{cfg.music.title_auto_width}else{cfg.music.lyric_auto_width};
                    let width=if follow{(text.chars().map(|c|if c.is_ascii(){6.0}else{11.5}).sum::<f32>()+1.0).ceil().max(48.0)}else{160.0};
                    push(Item::Music,width,24.0);
                }
            },
            CompactPart::Rings=>{
                for (i, q) in quotas(data,cfg).into_iter().enumerate() { push(Item::Quota(i), q.width, 24.0); }
            },
            CompactPart::Monitor=>for v in crate::compact_monitor::views(&data.monitor,cfg){push(Item::Monitor(v.item),v.width,24.0);},
            CompactPart::Equalizer=>{}, // saved legacy entry remains readable, but never reserves space or paints
            CompactPart::Clock=>push(Item::Clock,clock_width(cfg),24.0),
            CompactPart::Devices=>for i in 0..crate::compact_devices::visible(cfg,&data.controls.batteries).len(){push(Item::Battery(i),device.width,device.row);},
            CompactPart::Transfer=>{},
        }}
    }
    if !pref.auto_width {
        let capacity=(pref.width/scale-padding*2.0).max(0.0);
        if !side { // title gives up its spare room before any telemetry disappears
            let used=content(&slots,false,device.gap);
            if let Some(s)=slots.iter_mut().find(|s|s.item==Item::Music){s.width=(s.width-(used-capacity).max(0.0)).max(18.0);}
        }
        for item in glint_core::CompactMonitorItem::LEAVE_ORDER {
            if content(&slots,side,device.gap)<=capacity{break;}
            if let Some(i)=slots.iter().position(|s|s.item==Item::Monitor(item)){slots.remove(i);}
        }
        while content(&slots,side,device.gap)>capacity {
            let i=slots.iter().rposition(|s|matches!(s.item,Item::Quota(_)|Item::Battery(_)))
                .or_else(||slots.iter().position(|s|s.item==Item::Music))
                .or_else(||slots.iter().position(|s|s.item==Item::MusicCover))
                .or_else(||(!slots.is_empty()).then_some(slots.len().saturating_sub(1)));
            if let Some(i)=i{slots.remove(i);}else{break;}
        }
    }
    for i in 0..slots.len().saturating_sub(1){let a=slots[i].item;let b=slots[i+1].item;slots[i].gap=gap(a,b,side,device.gap);
        slots[i].flexible_gap=!side&&!matches!((a,b),(Item::Quota(_),Item::Quota(_))|(Item::Monitor(_),Item::Monitor(_))|(Item::Battery(_),Item::Battery(_)));}
    let minimum=if pref.style==CompactStyle::Notch{72.0}else{48.0};
    let length=if pref.auto_width{((content(&slots,side,device.gap)+padding*2.0)*scale).ceil().max(minimum)}else{pref.width};
    let depth=if side{(slots.iter().map(|s|s.width).fold(16.0,f32::max)+16.0)*scale}else{pref.height};
    Plan{slots,length,depth,scale,padding,side}
}
pub(crate) fn draw(painter:&mut glint_render::UiPainter<'_>,r:crate::RectDip,state:&glint_core::IslandState,data:&AppSnapshot,cfg:&GlintConfig,ui:&crate::UiViewState,pal:&glint_core::ThemePalette,alpha:f32) {
    use glint_core::MonitorColors;use glint_render::{IconKind,TextStyle,TextAlign};
    if state.line_mode {
        painter.fill_round_rect(r.x,r.y,r.w,r.h,r.w.min(r.h)*0.5,pal.indicator.with_alpha(alpha));
        if cfg.music.indicator_progress&&data.audio.has_session&&data.audio.media.duration_sec>0.0 {let f=(data.audio.media.display_position()/data.audio.media.duration_sec).clamp(0.0,1.0) as f32;
            painter.fill_round_rect(r.x,r.y,if r.w>r.h{r.w*f}else{r.w},if r.w>r.h{r.h}else{r.h*f},r.w.min(r.h)*0.5,pal.accent.with_alpha(alpha));}
        return;
    }
    if offer_visible(data,cfg){draw_offer(painter,r,data,cfg,ui,pal,alpha);return;}
    if ui.device_notice.active(){ui.device_notice.draw(painter,r,state,cfg,pal,alpha);return;}
    let mut p=plan(data,cfg);let batteries=crate::compact_devices::visible(cfg,&data.controls.batteries);let q=quotas(data,cfg);
    let monitor_views=crate::compact_monitor::views(&data.monitor,cfg);let colors=MonitorColors::new(cfg,pal,state.theme.is_light());
    let available=((if p.side{r.h}else{r.w})/p.scale-p.padding*2.0).max(0.0);
    let used=content(&p.slots,p.side,crate::compact_devices::metrics(cfg,p.scale).gap);let mut free=(available-used).max(0.0);
    // BrimDeck CompactSpacing: text first, gaps capped at two units, remaining room centered.
    // While the collapsed pill is mid-animation widening for a longer lyric, temporarily fit
    // the music slot to the current animated width so neither the lyric nor right-side items pop out.
    if !p.side {
        if let Some(s) = p.slots.iter_mut().find(|s| s.item == Item::Music) {
            if used > available {
                s.width = (s.width - (used - available)).max(16.0);
            } else {
                let add = free.min((160.0 - s.width).max(0.0));
                s.width += add;
                free -= add;
            }
        }
    }
    let n=p.slots.iter().filter(|s|s.flexible_gap).count();let extra=if n>0{(free/n as f32).floor().min(8.0)}else{0.0};
    free-=extra*n as f32;let mut along=p.padding*p.scale+(free*p.scale*0.5).floor();
    painter.push_clip(r.x+2.0,r.y+1.0,(r.w-4.0).max(1.0),(r.h-2.0).max(1.0));
    for slot in p.slots {
        let (x,y)=if p.side{(r.x+(r.w-slot.width*p.scale)*0.5,r.y+along)}else{(r.x+along,r.y+(r.h-slot.height*p.scale)*0.5)};
        let span=if p.side{slot.height}else{slot.width}*p.scale;
        if along+span>(if p.side{r.h}else{r.w})-p.padding*p.scale+0.5{break;}
        painter.with_scale_at(x,y,p.scale,|painter| {
            let primary=pal.text_primary.with_alpha(alpha);let track=pal.ring_track.with_alpha(pal.ring_track.a*alpha);
            let text_style=TextStyle::Sized{dip:11.5,semibold:false,align:TextAlign::Left};
            match slot.item {
                Item::MusicCover => {
                    let a = &data.audio;
                    if let Some(bgra) = a.cover_bgra.as_deref().filter(|b| {
                        a.cover_w > 0 && a.cover_h > 0 && b.len() >= a.cover_w as usize * a.cover_h as usize * 4
                    }) {
                        painter.draw_bgra_bitmap(0.0, 2.0, 20.0, 20.0, 4.0, a.cover_w, a.cover_h, bgra, alpha);
                    } else {
                        painter.fill_round_rect(0.0, 2.0, 20.0, 20.0, 4.0, pal.cover_placeholder.with_alpha(pal.cover_placeholder.a * alpha));
                        painter.draw_icon(IconKind::MusicNote, 5.6, 7.6, 8.8, pal.text_muted.with_alpha(alpha));
                    }
                },
                Item::Music=>{let text=music_title(data,cfg).unwrap_or("");let width=painter.measure_text_width(text,text_style);
                    // Same 24 DIP/s back-and-forth marquee as the original, only on overflow.
                    let travel=(width-slot.width).max(0.0);let t=data.audio.media.display_age().max(0.0);
                    let offset=if travel>0.0&&cfg.animations_enabled{let leg=travel/24.0;let t=t%(leg*2.0+4.0);if t<2.0{0.0}else if t<2.0+leg{(t-2.0)*24.0}else if t<4.0+leg{travel}else{travel-(t-4.0-leg)*24.0}}else{0.0};
                    let centered=((slot.width-width)*0.5).max(0.0);
                    painter.push_clip(0.0,1.0,slot.width,22.0);painter.draw_text(text,centered-offset,1.0,width.max(slot.width)+1.0,22.0,text_style,primary);painter.pop_clip();},
                Item::Quota(index)=>if let Some(q)=q.get(index){
                    let qa = if q.stale { alpha * 0.55 } else { alpha };
                    match &q.kind {
                        QuotaKind::Ring { name, shares, letters } => {
                            let d=slot.width;let count=shares.len().min(if d==12.0{1}else{3});let stroke=if count>2{1.5}else{2.0};let ring_gap=if count>2{1.0}else{2.0};
                            for (i,share) in shares.iter().take(if d==12.0{1}else{3}).enumerate(){
                                if let Some(v) = share {
                                    if v.is_nan() { continue; }
                                }
                                let radius=(d-stroke)*0.5-i as f32*(stroke+ring_gap);
                                painter.draw_ring(d*0.5,12.0,radius,stroke,share.unwrap_or(0.0).clamp(0.0,1.0),track,q.color.with_alpha(qa));
                            }
                            if *letters{painter.draw_text(&name.chars().find(|c|c.is_alphanumeric()).map(|c|c.to_uppercase().to_string()).unwrap_or_default(),0.0,0.0,d,24.0,TextStyle::Sized{dip:7.0,semibold:true,align:TextAlign::Center},pal.text_secondary.with_alpha(qa));}
                        }
                        QuotaKind::Figures { text } => {
                            painter.draw_text_literal(text, 0.0, 0.0, slot.width, 24.0, TextStyle::Sized{dip:11.5,semibold:true,align:TextAlign::Center}, q.color.with_alpha(qa));
                        }
                    }
                },
                Item::Monitor(item)=>if let Some(v)=monitor_views.iter().find(|v|v.item==item){crate::compact_monitor::draw(painter,v,&data.monitor,cfg,ui,pal,colors,alpha);},
                Item::Battery(index)=>if let Some(bat)=batteries.get(index){crate::compact_devices::draw(painter,bat,cfg,pal,colors,p.scale,alpha);},
                Item::Clock=>{let time=if cfg.compact_clock_seconds&&!data.clock_hhmmss.is_empty(){&data.clock_hhmmss}else{&data.clock_hhmm};
                    let face=glint_render::measured_clock_face(cfg.basic.clock_style,cfg.basic.clock_24hour,cfg.compact_clock_seconds,time,&data.clock_date,&cfg.ui_font);
                    painter.draw_clock(&face,0.0,0.0,1.0,&cfg.clock_colors(data.audio.cover_tint()),alpha,&cfg.ui_font);},
                Item::Transfer=>{
                    let cyan=glint_core::Color4::from_hex(0x38BDF8,alpha);
                    let sky=glint_core::Color4::from_hex(0x7DD3FC,alpha);
                    painter.fill_circle(8.0,12.0,6.5,cyan.with_alpha(0.24*alpha));
                    painter.fill_circle(8.0,12.0,3.8,cyan.with_alpha(0.96*alpha));
                    painter.draw_text(&data.hub.transfer_label,20.0,0.0,(slot.width-68.0).max(1.0),24.0,text_style,primary);
                    painter.draw_text(&format!("{:.0}%",data.hub.transfer_progress.unwrap_or(0.0)*100.0),slot.width-46.0,0.0,46.0,24.0,TextStyle::Sized{dip:12.0,semibold:true,align:TextAlign::Right},sky);},
            }
        });along+=span+(slot.gap+if slot.flexible_gap{extra}else{0.0})*p.scale;
    }
    painter.pop_clip();
}
#[cfg(test)] mod tests {
    use super::*;
    fn incoming()->glint_core::IncomingTransferOffer {glint_core::IncomingTransferOffer{
        peer_fingerprint:"test-only".into(),peer_alias:"iPhone 16 Pro".into(),mobile:true,
        summary:"BrimDeck_Design.zip".into(),is_text:false,file_count:1,total_bytes:44879053,
    }}
    #[test]fn offer_replaces_telemetry_without_fake_progress_and_keeps_both_actions(){
        let mut cfg=GlintConfig::default();cfg.compact_show_transfer=true;
        cfg.compact_auto_width=false;cfg.collapsed_width_dip=100.0;
        let mut data=AppSnapshot::default();data.hub.incoming_offer=Some(incoming());
        assert!(data.hub.transfer_progress.is_none());
        let p=plan(&data,&cfg);assert!(p.length>=480.0);assert!(p.slots.is_empty());
        let r=crate::RectDip::new(25.0,13.0,p.length,p.depth);
        let (reject,accept)=offer_buttons(r,&cfg);
        for (b,action) in [(reject,crate::UiAction::RefuseLocalSendOffer),(accept,crate::UiAction::AcceptLocalSendOffer)]{
            assert!(r.contains(b.x+b.w*0.5,b.y+b.h*0.5));
            assert_eq!(offer_action(r,&data,&cfg,b.x+b.w*0.5,b.y+b.h*0.5),Some(action));
        }
        assert_eq!(offer_action(r,&data,&cfg,r.x+30.0,r.y+5.0),None);
        assert!(offer_summary(data.hub.incoming_offer.as_ref().unwrap()).ends_with("42.8 MB"));
        cfg.compact_show_transfer=false;assert!(!offer_visible(&data,&cfg));
        cfg.compact_show_transfer=true;cfg.select_compact_style(CompactStyle::Line);assert!(!offer_visible(&data,&cfg));
    }
    #[test]fn offer_geometry_on_each_edge_matches_shell_hits(){
        for edge in [ScreenEdge::Top,ScreenEdge::Bottom,ScreenEdge::Left,ScreenEdge::Right]{
            let mut cfg=GlintConfig::default();cfg.compact_show_transfer=true;
            cfg.select_compact_style(if matches!(edge,ScreenEdge::Left|ScreenEdge::Right){CompactStyle::Notch}else{CompactStyle::Capsule});
            let mut pref=cfg.collapsed_pref();pref.edge=edge;
            if let Some(old)=cfg.basic.collapsed.iter_mut().find(|old|old.style==pref.style){*old=pref.clone();}
            cfg.load_collapsed_pref(pref);cfg.compact_show_transfer=true;
            let mut data=AppSnapshot::default();data.hub.incoming_offer=Some(incoming());
            let p=plan(&data,&cfg);
            let mut state=glint_core::IslandState::new(glint_core::ThemeKind::Dark,false,false);
            state.set_edge_frame(edge,1920.0,1080.0);state.apply_compact_style(cfg.compact_style,p.length);
            state.set_compact_depth(p.depth);state.set_expanded(false);state.settle_geometry();
            let r=crate::compute_layout(&state,0).island;let ui=crate::UiViewState::default();
            let (reject,accept)=offer_buttons(r,&cfg);
            for (b,a) in [(reject,crate::UiAction::RefuseLocalSendOffer),(accept,crate::UiAction::AcceptLocalSendOffer)]{
                let x=b.x+b.w*0.5;let y=b.y+b.h*0.5;
                assert!(crate::hit_test_point(&state,&data,&cfg,x,y),"{edge:?}");
                assert_eq!(crate::hit_test_click(&state,&data,&cfg,&ui,x,y).0,a,"{edge:?}");
            }
        }
    }
    #[test]fn device_slots_use_measured_widest_figure_and_fixed_internal_spacing(){
        let mut cfg=GlintConfig::default();cfg.compact_show_music=false;cfg.compact_show_quota=false;
        cfg.compact_show_clock=false;cfg.compact_show_cpu=false;cfg.compact_show_gpu=false;cfg.compact_show_mem=false;
        cfg.compact_show_net=false;cfg.set_compact_part(CompactPart::Devices,true);cfg.device_show_figures=true;
        let mut data=AppSnapshot::default();data.controls.batteries=vec![
            glint_core::DeviceBattery{name:"Mouse".into(),kind_label:"鼠标".into(),percent:9,charging:false},
            glint_core::DeviceBattery{name:"Keyboard".into(),kind_label:"键盘".into(),percent:100,charging:true}];
        let p=plan(&data,&cfg);let slots:Vec<_>=p.slots.iter().filter(|s|matches!(s.item,Item::Battery(_))).collect();
        assert_eq!(slots.len(),2);assert_eq!(slots[0].gap,8.0);assert!(!slots[0].flexible_gap);
        let width=crate::compact_devices::metrics(&cfg,p.scale).width;assert_eq!(slots[0].width,width);
        data.controls.batteries[0].percent=100;data.controls.batteries[1].percent=0;assert_eq!(plan(&data,&cfg).length,p.length);
        cfg.compact_auto_width=false;cfg.collapsed_width_dip=800.0;let p=plan(&data,&cfg);
        assert!(p.slots.iter().filter(|s|matches!(s.item,Item::Battery(_))).all(|s|!s.flexible_gap));
        cfg.device_show_figures=false;let p=plan(&data,&cfg);assert_eq!(p.slots[0].gap,6.0);assert_eq!(p.slots[0].width,20.0);
    }
    #[test]fn cover_stays_first_and_legacy_equalizer_never_reserves_room(){
        let mut cfg=GlintConfig::default();cfg.compact_show_music=true;cfg.music_compact_text=1;cfg.compact_show_clock=true;cfg.audio_wave_enabled=true;
        cfg.save_active_collapsed();let pref=cfg.basic.collapsed.iter_mut().find(|p|p.style==cfg.compact_style).unwrap();
        pref.parts.sort_by_key(|p|if p.part==CompactPart::Clock{0}else{1});
        let data=AppSnapshot{audio:glint_core::AudioSnapshot{has_session:true,playing:true,title:"Song".into(),..Default::default()},..Default::default()};
        let before=plan(&data,&cfg);assert_eq!(before.slots[0].item,Item::MusicCover);
        cfg.audio_wave_enabled=false;assert_eq!(plan(&data,&cfg).length,before.length);
        cfg.music_pause_hide=1;let mut paused=data;paused.audio.playing=false;let p=plan(&paused,&cfg);
        assert!(p.slots.iter().any(|s|s.item==Item::MusicCover));assert!(!p.slots.iter().any(|s|s.item==Item::Music));
    }
    #[test] fn line_keeps_its_own_size_even_if_content_is_enabled() {
        let mut cfg=GlintConfig::default();cfg.select_compact_style(CompactStyle::Line);cfg.compact_auto_width=true;
        assert_eq!((plan(&AppSnapshot::default(),&cfg).length,plan(&AppSnapshot::default(),&cfg).depth),(56.0,4.0));
    }
    #[test] fn parts_are_painted_in_saved_order_and_side_content_stays_upright() {
        let mut cfg=GlintConfig::default();cfg.compact_show_clock=true;cfg.compact_show_cpu=true;
        cfg.save_active_collapsed();let pref=cfg.basic.collapsed.iter_mut().find(|p|p.style==cfg.compact_style).unwrap();
        pref.parts.sort_by_key(|p|if p.part==CompactPart::Clock{0}else{1});pref.edge=ScreenEdge::Left;
        let p=plan(&AppSnapshot::default(),&cfg);
        assert_eq!(p.slots[0].item,Item::Clock);assert!(p.side);assert!(p.depth>=clock_width(&cfg));
        assert!(p.length<=300.0); // a column, not a horizontal text row rotated 90 degrees
    }
    #[test] fn manual_large_sizes_are_not_clamped_to_the_old_demo_width() {
        let mut cfg=GlintConfig::default();cfg.compact_auto_width=false;cfg.collapsed_width_dip=3000.0;
        assert_eq!(plan(&AppSnapshot::default(),&cfg).length,3000.0);
    }
    #[test] fn short_monitor_rows_drop_whole_items_in_the_reference_priority_order(){
        let mut cfg=GlintConfig::default();cfg.compact_monitor_preset(true);cfg.compact_show_quota=false;cfg.compact_show_music=false;cfg.audio_wave_enabled=false;
        cfg.compact_auto_width=false;cfg.collapsed_width_dip=126.0;
        let p=plan(&AppSnapshot::default(),&cfg);
        assert!(p.slots.iter().all(|s|matches!(s.item,Item::Monitor(glint_core::CompactMonitorItem::Cpu))));
        assert_eq!(p.length,126.0);assert!(p.slots.iter().map(|s|s.width).sum::<f32>()<=126.0-p.padding*2.0);
    }
    #[test] fn collapsed_quota_appearance_renders_figures_for_dsh_and_omits_hidden() {
        use glint_core::usage_spec::{AppQuotaAppearance, ProviderSnapshot, UsageAppEntry, UsageMetric, UsageMetricKind, UsageProviderId};
        let mut cfg = GlintConfig::default();
        cfg.usage_settings.apps = vec![
            {
                let mut e = UsageAppEntry::new(1, UsageProviderId::Claude);
                e.quota_appearance = AppQuotaAppearance::Rings;
                e
            },
            {
                let mut e = UsageAppEntry::new(2, UsageProviderId::Dsh);
                e.quota_appearance = AppQuotaAppearance::Figures;
                e
            },
            {
                let mut e = UsageAppEntry::new(3, UsageProviderId::Codex);
                e.quota_appearance = AppQuotaAppearance::Hidden;
                e
            },
        ];
        let mut claude = ProviderSnapshot::new(UsageProviderId::Claude);
        claude.live_quota = true;
        claude.metrics = vec![UsageMetric {
            id: "5h".into(),
            kind: UsageMetricKind::Percent,
            label: "5 小时".into(),
            percent: Some(40.0),
            ..Default::default()
        }];
        let mut dsh = ProviderSnapshot::new(UsageProviderId::Dsh);
        dsh.live_quota = true;
        dsh.metrics = vec![UsageMetric {
            id: "total:CNY".into(),
            kind: UsageMetricKind::Balance,
            label: "账户余额".into(),
            amount: Some(86.45),
            currency: "CNY".into(),
            ..Default::default()
        }];
        let mut codex = ProviderSnapshot::new(UsageProviderId::Codex);
        codex.live_quota = true;
        codex.metrics = vec![UsageMetric {
            id: "5h".into(),
            kind: UsageMetricKind::Percent,
            label: "5 小时".into(),
            percent: Some(20.0),
            ..Default::default()
        }];
        let mut data = AppSnapshot::default();
        data.usage.providers_v2 = vec![claude, dsh, codex];

        let qs = quotas(&data, &cfg);
        assert_eq!(qs.len(), 2, "Hidden Codex must be omitted; Claude ring + DSH figure remain");
        assert!(matches!(qs[0].kind, QuotaKind::Ring { .. }));
        match &qs[1].kind {
            QuotaKind::Figures { text } => assert_eq!(text, "¥86.45"),
            _ => panic!("DSH configured as Figures must render as figures text, not a ring"),
        }
        assert!(qs[1].width > 20.0, "Figure slot should reserve text width rather than ring diameter");
    }
}
