use glint_core::{
    AppSnapshot, Color4, GlintConfig, IslandState, PageKind, ThemePalette,
};
use glint_render::{DropletOrbUniform, IconKind, TextStyle, UiPainter};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, ID2D1Factory1};

use crate::state::{RectDip, SliderDrag, SliderKind, UiAction, UiViewState};
use crate::gestures::ResizeEdge;
use glint_core::{ScreenEdge,runtime_policy::InputRegion};
use crate::views;

fn effective_orb_count(state: &IslandState, data: &AppSnapshot, config: &GlintConfig) -> usize {
    if !config.agent_show_orbs {
        return 0;
    }
    if state.expanded && !config.agent_expanded_vertical_orbs {
        return 0;
    }
    data.agents.dock_count().min(3)
}

fn orb_diameter(state: &IslandState) -> f32 {
    let (w, h) = state.collapsed_base_size_dip();
    w.min(h).max(2.0)
}
fn orb_stack_top(height:f32,count:f32)->f32 {
    let stack=count*52.0+(count-1.0).max(0.0)*12.0;
    ((height-stack)*0.36).clamp(16.0,(height-stack-16.0).max(16.0))
}
struct DockVisual<'a> {
    session: &'a glint_core::AgentSession,
    pose: crate::bubble_motion::BubblePose, alpha: f32, interactive: bool,
}
impl std::ops::Deref for DockVisual<'_> {
    type Target=crate::bubble_motion::BubblePose;
    fn deref(&self)->&Self::Target{&self.pose}
}
fn dock_visuals<'a>(state:&IslandState,data:&'a AppSnapshot,cfg:&GlintConfig,ui:&'a UiViewState)->Vec<DockVisual<'a>> {
    let count = if ui.agent_dock.synced { ui.agent_dock.count() } else { effective_orb_count(state,data,cfg) };
    let island = compute_layout(state, 0).island;
    let geos = compute_orb_geometries(island, state.expand_progress(), count,
        state.edge==ScreenEdge::Right, orb_diameter(state));
    if !ui.agent_dock.synced {
        return data.agents.dock_sessions().take(count).enumerate().map(|(i,session)| {
            let (cx,cy,radius)=geos[i]; DockVisual{session,pose:crate::bubble_motion::BubblePose::resting(cx,cy,radius),alpha:1.0,interactive:true}
        }).collect();
    }
    let left_side = state.edge == ScreenEdge::Right;
    let edge_x = if left_side { island.x } else { island.x + island.w };
    let exp = state.expand_progress().clamp(0.0, 1.0);
    let shift = (orb_stack_top(island.h, ui.agent_dock.stack_count.value())
        - orb_stack_top(island.h, count as f32))
        * exp * exp * (3.0 - 2.0 * exp);

    let mut visuals: Vec<_> = ui.agent_dock.orbs.iter().map(|o| {
        let slot = o.slot.value().clamp(0.0, 2.0);
        let lo = slot.floor() as usize;
        let hi = slot.ceil() as usize;
        let mix = |a: f32, b: f32| a + (b - a) * (slot - lo as f32);
        let alpha = o.visibility.value().clamp(0.0, 1.0);
        let base_r = mix(geos[lo].2, geos[hi].2);
        let press = o.press.value().clamp(0.0, 1.0);
        let target_x = mix(geos[lo].0, geos[hi].0);
        let target_y = mix(geos[lo].1, geos[hi].1) + press * 1.2 + shift;
        let r = base_r * (1.0 - 0.09 * press);

        let mut pose = if !o.interactive && state.animations_enabled {
            let exit_p = if o.exit_duration > 0.001 {
                (o.exit_elapsed / o.exit_duration).clamp(0.0, 1.0)
            } else {
                1.0
            };
            crate::bubble_motion::absorb_bubble(target_x, target_y, r, edge_x, exit_p, left_side)
        } else {
            let birth = if state.animations_enabled && o.birth_duration > 0.001 {
                (o.birth_elapsed / o.birth_duration).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let mut p = crate::bubble_motion::blow_bubble(
                target_x, target_y, r, edge_x, birth, slot, left_side,
            );
            // Smooth domino velocity stretch for existing orbs sliding outward (1 -> 2 -> 3).
            if birth >= 0.99 {
                crate::bubble_motion::apply_slot_slide_stretch(
                    &mut p,
                    (o.slot.target() - o.slot.value()).abs(),
                );
            }
            p
        };
        // Expanded tall panels keep a calm straight side wall while orbs still drip smoothly out.
        let wall_damp = 1.0 - exp;
        pose.island_delta *= wall_damp;
        pose.island_breath *= wall_damp;

        let vis_alpha = if !o.interactive && state.animations_enabled {
            1.0_f32.min(alpha.max(pose.overlay_alpha))
        } else {
            alpha.max(if pose.blend_k > 0.04 { 0.85 } else { 0.0 })
        };
        DockVisual {
            session: &o.session,
            pose,
            alpha: vis_alpha,
            interactive: o.interactive && alpha > 0.05 && pose.radius > 1.0,
        }
    }).collect();
    let mut poses: Vec<_> = visuals.iter().map(|o| o.pose).collect();
    crate::bubble_motion::couple_bubbles(&mut poses);
    for (o, p) in visuals.iter_mut().zip(poses) {
        o.pose = p;
    }
    visuals
}

fn aggregate_island_deform(visuals: &[DockVisual<'_>]) -> crate::bubble_motion::IslandDeform {
    let mut best = crate::bubble_motion::IslandDeform::default();
    for v in visuals {
        if v.pose.island_delta.abs() > best.dock_delta_dip.abs() {
            best.dock_delta_dip = v.pose.island_delta;
        }
        if v.pose.island_breath.abs() > best.height_breath_dip.abs() {
            best.height_breath_dip = v.pose.island_breath;
        }
        best.rim_glow = best.rim_glow.max(v.pose.rim_glow);
    }
    best
}

fn deformed_island_rect(
    base: RectDip,
    state: &IslandState,
    deform: crate::bubble_motion::IslandDeform,
) -> RectDip {
    if deform.dock_delta_dip.abs() < 0.01 && deform.height_breath_dip.abs() < 0.01 {
        return base;
    }
    let left_side = state.edge == ScreenEdge::Right;
    let delta = deform.dock_delta_dip;
    let breath = deform.height_breath_dip;
    let (x, w) = if left_side {
        (base.x - delta, (base.w + delta).max(12.0))
    } else {
        (base.x, (base.w + delta).max(12.0))
    };
    let h = (base.h - breath).max(12.0);
    let y = if state.notch_mode && state.edge == ScreenEdge::Top {
        base.y
    } else if state.notch_mode && state.edge == ScreenEdge::Bottom {
        base.y + (base.h - h)
    } else {
        base.y + (base.h - h) * 0.5
    };
    RectDip::new(x, y, w, h)
}

#[derive(Clone, Copy)]
pub struct DockGlassState {
    pub island_rect: RectDip,
    pub island_deforming: bool,
    pub orbs: [DropletOrbUniform; 3],
    pub orb_liquid: [[f32; 4]; 3],
    /// GPU LocalSend liquid conduit: `[phase 0..4, progress 0..1, alpha 0..1, sheen 0..1]`.
    pub transfer: [f32; 4],
}

/// Synchronized GPU shader state for the live island capsule + C2-SDF tethered Agent orbs.
/// Shares the exact same `dock_visuals` pose math as D2D `draw_island_ui`.
pub fn compute_dock_glass_state(
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    ui: &UiViewState,
    base_island: RectDip,
    scale: f32,
) -> DockGlassState {
    let visuals = dock_visuals(state, data, config, ui);
    let deform = aggregate_island_deform(&visuals);
    let island_rect = deformed_island_rect(base_island, state, deform);
    let island_deforming =
        deform.dock_delta_dip.abs() >= 0.01 || deform.height_breath_dip.abs() >= 0.01;

    let mut orbs = [DropletOrbUniform::default(); 3];
    let mut orb_liquid = [[1.0_f32, 1.0, 0.0, 0.0]; 3];
    let mut slot_out = 0usize;
    for v in &visuals {
        if slot_out >= 3 {
            break;
        }
        let send_gpu = (state.theme.is_glass() || v.pose.blend_k > 0.04)
            && v.pose.radius > 0.8
            && v.alpha > 0.005;
        if send_gpu {
            let c = views::agents::fluid_color(v.session, config);
            orbs[slot_out] = DropletOrbUniform {
                cx_px: v.pose.cx * scale,
                cy_px: v.pose.cy * scale,
                radius_px: v.pose.radius * scale,
                alpha: v.alpha,
                r: c.r,
                g: c.g,
                b: c.b,
                pulse: 0.0,
            };
            orb_liquid[slot_out] = [
                v.pose.sx,
                v.pose.sy,
                if v.pose.blend_k > 0.04 { v.pose.blend_k * scale } else { 0.0 },
                v.pose.rim_glow,
            ];
            slot_out += 1;
        }
    }

    let transfer = match visible_transfer(state, data, config) {
        Some(tr) => {
            let phase = match tr.phase {
                glint_core::TransferPhase::Idle => 0.0,
                glint_core::TransferPhase::Waiting => 1.0,
                glint_core::TransferPhase::Running => 2.0,
                glint_core::TransferPhase::Done => 3.0,
                glint_core::TransferPhase::Failed => 4.0,
            };
            let alpha = if state.expanded {
                state.expanded_alpha()
            } else {
                1.0
            };
            [phase, tr.fraction.clamp(0.0, 1.0), alpha, 0.0]
        }
        None => [0.0; 4],
    };

    DockGlassState {
        island_rect,
        island_deforming,
        orbs,
        orb_liquid,
        transfer,
    }
}

pub fn orb_at_point(state:&IslandState,data:&AppSnapshot,cfg:&GlintConfig,ui:&UiViewState,x:f32,y:f32)->Option<String> {
    dock_visuals(state,data,cfg,ui).into_iter().rev().find(|o|o.interactive &&
        o.contains(x,y,3.0)).map(|o|o.session.visual_key())
}
pub fn compute_layout_with_ui(state:&IslandState,data:&AppSnapshot,cfg:&GlintConfig,ui:&UiViewState)->IslandLayout {
    let mut layout=compute_layout(state,0);
    let visuals = dock_visuals(state,data,cfg,ui);
    let deform = aggregate_island_deform(&visuals);
    if deform.dock_delta_dip.abs() >= 0.01 {
        let def = deformed_island_rect(layout.island, state, deform);
        let b = layout.hit_bounds;
        let left = b.x.min(def.x - 4.0);
        let top = b.y.min(def.y - 2.0);
        let right = (b.x + b.w).max(def.x + def.w + 4.0);
        let bottom = (b.y + b.h).max(def.y + def.h + 2.0);
        layout.hit_bounds = RectDip::new(left, top, right - left, bottom - top);
    }
    for o in visuals {
        let b=layout.hit_bounds;let left=b.x.min(o.cx-o.radius*o.sx-6.0);let top=b.y.min(o.cy-o.radius*o.sy-6.0);
        let right=(b.x+b.w).max(o.cx+o.radius*o.sx+6.0);let bottom=(b.y+b.h).max(o.cy+o.radius*o.sy+6.0);
        layout.hit_bounds=RectDip::new(left,top,right-left,bottom-top);
    }
    layout
}
pub fn input_regions_with_ui(state:&IslandState,data:&AppSnapshot,cfg:&GlintConfig,ui:&UiViewState)->Vec<InputRegion> {
    let mut regions=input_regions_count(state,cfg,0);let island=compute_layout(state,0).island;
    for o in dock_visuals(state,data,cfg,ui).into_iter().filter(|o|o.interactive) {
        regions.push(InputRegion::Ellipse{x:o.cx,y:o.cy,rx:o.radius*o.sx+3.0,ry:o.radius*o.sy+3.0});
        // Bridge the small empty gap too; crossing to the growing panel must not trigger collapse.
        let (left,right)=if o.cx<island.x{(o.cx+o.radius-2.0,island.x+2.0)}
            else{(island.x+island.w-2.0,o.cx-o.radius+2.0)};
        if state.expanded&&right>left{regions.push(InputRegion::Rect{x:left,y:o.cy-o.radius,w:right-left,h:o.radius*2.0});}
    }
    regions
}
pub fn hit_test_point_with_ui(state:&IslandState,data:&AppSnapshot,cfg:&GlintConfig,ui:&UiViewState,x:f32,y:f32)->bool {
    input_regions_with_ui(state,data,cfg,ui).iter().any(|r|r.contains(x,y))
}

#[derive(Clone,Copy)]
struct TransferFluidVisual {phase:glint_core::TransferPhase,fraction:f32,incoming:bool}
fn visible_transfer(state:&IslandState,data:&AppSnapshot,config:&GlintConfig)->Option<TransferFluidVisual> {
    let visible=if state.expanded {state.current_page==PageKind::Hub} else {config.compact_show_transfer&&!state.line_mode};
    if !visible {return None;}
    // A real incoming offer is a waiting state; do not create or accept a transfer.
    if data.hub.incoming_offer.is_some() {
        return Some(TransferFluidVisual{phase:glint_core::TransferPhase::Waiting,fraction:0.0,incoming:true});
    }
    data.hub.active_transfer.as_ref().filter(|tr|tr.phase!=glint_core::TransferPhase::Idle)
        .map(|tr|TransferFluidVisual{phase:tr.phase,fraction:tr.fraction,incoming:tr.incoming})
}
/// The scheduler and painter must agree; suppressed waves must not keep redrawing.
pub fn music_wave_visible(state:&IslandState,data:&AppSnapshot,config:&GlintConfig,ui:&UiViewState)->bool {
    !ui.device_notice.active()&&!state.line_mode&&config.audio_wave_enabled
        &&state.animations_enabled&&state.wave.is_visible()&&visible_transfer(state,data,config).is_none()
}

#[cfg(test)] mod wave_resource_tests {
    use super::*;
    #[test] fn scheduling_matches_paint_for_disabled_line_and_transfer_waves(){
        let mut state=IslandState::new(glint_core::ThemeKind::Dark,false,false);
        let mut cfg=GlintConfig::default();let mut data=AppSnapshot::default();let ui=UiViewState::default();
        state.set_live_audio(true,[0.5;6]);state.tick_panel(0.05);cfg.audio_wave_enabled=true;
        assert!(music_wave_visible(&state,&data,&cfg,&ui));
        cfg.audio_wave_enabled=false;assert!(!music_wave_visible(&state,&data,&cfg,&ui));cfg.audio_wave_enabled=true;
        state.line_mode=true;assert!(!music_wave_visible(&state,&data,&cfg,&ui));state.line_mode=false;
        data.hub.incoming_offer=Some(glint_core::IncomingTransferOffer{peer_fingerprint:"fixture".into(),peer_alias:"phone".into(),
            mobile:true,summary:"file".into(),is_text:false,file_count:1,total_bytes:1});
        cfg.compact_show_transfer=true;assert!(!music_wave_visible(&state,&data,&cfg,&ui));
        cfg.compact_show_transfer=false;assert!(music_wave_visible(&state,&data,&cfg,&ui));
        state.animations_enabled=false;assert!(!music_wave_visible(&state,&data,&cfg,&ui));
    }
}
/// Visual-only activity; it never triggers panel layout motion or telemetry reads.
pub fn fluid_motion_visible(state:&IslandState,data:&AppSnapshot,config:&GlintConfig,ui:&UiViewState)->bool {
    if !state.animations_enabled {return false;}
    let dock=effective_orb_count(state,data,config)>0&&data.agents.dock_sessions()
        .take(effective_orb_count(state,data,config)).any(|s|glint_render::agent_fluid_phase(s.phase).is_some());
    let cards=if state.expanded&&state.current_page==PageKind::Agents {
        let plan=views::agents::AgentPagePlan::new(settled_page_body(state,PageKind::Agents),&data.agents,ui,config);
        plan.cells.iter().filter(|cell|cell.rect.y<plan.body.y+plan.body.h&&cell.rect.y+cell.rect.h>plan.body.y)
            .filter_map(|cell|cell.task).any(|i|glint_render::agent_fluid_phase(plan.rows[i].session.phase).is_some())
    }else{false};
    let transfer=visible_transfer(state,data,config).is_some_and(|tr|glint_render::transfer_fluid_animated(tr.phase));
    dock||cards||transfer
}

/// Size follows the chosen style, including independent line geometry and ordered clock slots.
pub fn compact_width_hint(data: &AppSnapshot, config: &GlintConfig) -> f32 {
    crate::compact::plan(data,config).length
}

pub fn compact_content_extent(state:&IslandState,data:&AppSnapshot,config:&GlintConfig)->(f32,f32) {
    if state.line_mode {return (state.collapsed_width_dip,state.collapsed_height_dip);}
    let p=crate::compact::plan(data,config);(p.length,p.depth)
}
pub fn compact_config_extent(data:&AppSnapshot,config:&GlintConfig)->(f32,f32) {
    let p=crate::compact::plan(data,config);(p.length,p.depth)
}

pub fn panel_resize_grip(state: &IslandState, config: &GlintConfig) -> Option<RectDip> {
    if config.lock_size
        || !state.expanded
        || state.expand_progress() < 0.98
        || state.transition.is_some()
    {
        return None;
    }
    let r = compute_layout(state, 0).island;
    Some(RectDip::new(r.x + r.w - 28.0, r.y + r.h - 28.0, 22.0, 22.0))
}

fn panel_grips_enabled(state:&IslandState,cfg:&GlintConfig)->bool {
    !cfg.lock_size&&state.expanded&&state.expand_progress()>=0.98&&state.transition.is_none()
        &&(!cfg.click_through||cfg.click_through_panel)
}
fn compact_grips_enabled(state:&IslandState,cfg:&GlintConfig)->bool {
    !state.expanded&&state.expand_progress()<0.02&&cfg.double_click_grip!=2&&!cfg.click_through
}
fn in_frame(r:RectDip,dock:ScreenEdge,x:f32,y:f32)->(RectDip,f32,f32) {
    let px=x-r.x;let py=y-r.y;
    match dock {
        ScreenEdge::Top=>(RectDip::new(0.0,0.0,r.w,r.h),px,py),
        ScreenEdge::Bottom=>(RectDip::new(0.0,0.0,r.w,r.h),px,r.h-py),
        ScreenEdge::Left=>(RectDip::new(0.0,0.0,r.h,r.w),py,px),
        ScreenEdge::Right=>(RectDip::new(0.0,0.0,r.h,r.w),py,r.w-px),
    }
}
fn from_frame(r:RectDip,dock:ScreenEdge,f:RectDip)->RectDip {
    match dock {
        ScreenEdge::Top=>RectDip::new(r.x+f.x,r.y+f.y,f.w,f.h),
        ScreenEdge::Bottom=>RectDip::new(r.x+f.x,r.y+r.h-f.y-f.h,f.w,f.h),
        ScreenEdge::Left=>RectDip::new(r.x+f.y,r.y+f.x,f.h,f.w),
        ScreenEdge::Right=>RectDip::new(r.x+r.w-f.y-f.h,r.y+f.x,f.h,f.w),
    }
}
/// Same 10 DIP inside / 12 outside / 24 corner as BrimDeck.ResizeGrips.
pub fn panel_resize_edge(state:&IslandState,cfg:&GlintConfig,x:f32,y:f32)->ResizeEdge {
    if !panel_grips_enabled(state,cfg){return ResizeEdge::NONE;}
    let (r,x,y)=in_frame(compute_layout(state,0).island,state.edge,x,y);
    if y<38.0||x< -12.0||x>r.w+12.0||y>r.h+12.0{return ResizeEdge::NONE;}
    let inner=10.0_f32.min(r.w/4.0);let corner=24.0_f32.min(r.w/3.0);
    let left=x<=inner;let right=x>=r.w-inner;let bottom=y>=r.h-inner;
    if y>=r.h-corner {
        if x<=corner&&(left||bottom){return ResizeEdge::BOTTOM_LEFT;}
        if x>=r.w-corner&&(right||bottom){return ResizeEdge::BOTTOM_RIGHT;}
    }
    if left&&bottom{ResizeEdge::BOTTOM_LEFT}else if right&&bottom{ResizeEdge::BOTTOM_RIGHT}
    else if left{ResizeEdge::LEFT}else if right{ResizeEdge::RIGHT}else if bottom{ResizeEdge::BOTTOM}else{ResizeEdge::NONE}
}
fn compact_grip_rects(state:&IslandState)->[RectDip;2] {
    let r=compute_layout(state,0).island;let (f,_,_)=in_frame(r,state.edge,r.x,r.y);
    let inner=14.0_f32.min(f.w/5.0);let above=if state.line_mode{6.0}else{3.0};let below=if state.line_mode{10.0}else{5.0};
    [from_frame(r,state.edge,RectDip::new(-14.0,-above,14.0+inner,f.h+above+below)),
        from_frame(r,state.edge,RectDip::new(f.w-inner,-above,14.0+inner,f.h+above+below))]
}
pub fn collapsed_resize_edge(state:&IslandState,cfg:&GlintConfig,x:f32,y:f32)->ResizeEdge {
    if !compact_grips_enabled(state,cfg){return ResizeEdge::NONE;}
    let r=compact_grip_rects(state);
    if r[0].contains(x,y){ResizeEdge::LEFT}else if r[1].contains(x,y){ResizeEdge::RIGHT}else{ResizeEdge::NONE}
}
pub fn input_regions(state:&IslandState,data:&AppSnapshot,cfg:&GlintConfig)->Vec<InputRegion> {
    input_regions_count(state,cfg,effective_orb_count(state,data,cfg))
}
fn input_regions_count(state:&IslandState,cfg:&GlintConfig,count:usize)->Vec<InputRegion> {
    let l=compute_layout(state,count);let r=l.island;
    let pad=if state.expanded{8.0}else{0.0};
    let mut regions=vec![InputRegion::Rounded{x:r.x-pad,y:r.y-pad,w:r.w+pad*2.0,h:r.h+pad*2.0,
        top:l.radius_top+pad,bottom:l.radius_bot+pad}];
    if compact_grips_enabled(state,cfg){for g in compact_grip_rects(state){regions.push(InputRegion::Rect{x:g.x,y:g.y,w:g.w,h:g.h});}}
    if panel_grips_enabled(state,cfg){let (f,_,_)=in_frame(r,state.edge,r.x,r.y);
        for g in [RectDip::new(-12.0,38.0,22.0,(f.h-26.0).max(0.0)),
            RectDip::new(f.w-10.0,38.0,22.0,(f.h-26.0).max(0.0)),RectDip::new(-12.0,f.h-10.0,f.w+24.0,22.0)] {
            let g=from_frame(r,state.edge,g);regions.push(InputRegion::Rect{x:g.x,y:g.y,w:g.w,h:g.h});
        }
    }
    for (x,y,r) in compute_orb_geometries(l.island,state.expand_progress(),count,state.edge==ScreenEdge::Right, orb_diameter(state)).into_iter().take(count){
        regions.push(InputRegion::Circle{x,y,r:r+3.0});
        if state.expanded {
            let (left,right)=if x<l.island.x{(x+r-2.0,l.island.x+2.0)}else{(l.island.x+l.island.w-2.0,x-r+2.0)};
            if right>left{regions.push(InputRegion::Rect{x:left,y:y-r,w:right-left,h:r*2.0});}
        }
    }
    regions
}

#[derive(Debug, Clone, Copy)]
pub struct IslandLayout {
    pub island: RectDip,
    pub radius_top: f32,
    pub radius_bot: f32,
    pub shoulder: f32,
    pub toolbar_h: f32,
    pub switch_box: RectDip,
    pub tab_w: f32,
    pub tab_h: f32,
    pub tab_gap: f32,
    pub sync_btn: RectDip,
    pub hub_localsend_btn: RectDip,
    pub hub_search_btn: RectDip,
    pub settings_btn: RectDip,
    pub body: RectDip,
    pub hit_bounds: RectDip,
}

fn page_icon(page: PageKind) -> IconKind {
    match page {
        PageKind::Controls => IconKind::Controls,
        PageKind::Monitor => IconKind::Monitor,
        PageKind::Hub => IconKind::Hub,
        PageKind::Usage => IconKind::Usage,
        PageKind::Agents => IconKind::Agents,
        PageKind::Assistant => IconKind::Assistant,
        PageKind::Music => IconKind::Music,
    }
}

/// Computes live positions `(cx, cy, radius)` for up to 3 independent circular Agent orbs:
/// - Collapsed (`exp = 0`): diameter matches the compact surface, with an 8 DIP gap.
/// - Expanded (`exp = 1`): vertical stack beside the expanded dock (`ExpandedSide = 52.0`, `ExpandedGap = 12.0`)
/// NEVER merged into a stadium/racetrack shape!
fn compute_orb_geometries(island: RectDip, exp: f32, count: usize, left_side:bool, diameter:f32) -> [(f32, f32, f32); 3] {
    let mut out = [(0.0_f32, 0.0_f32, 0.0_f32); 3];
    let n = count.min(3);
    if n == 0 {
        return out;
    }
    let e = exp.clamp(0.0, 1.0);
    let smooth_e = e * e * (3.0 - 2.0 * e);

    // Expanded vertical stack metrics (matching BrimDeck AgentDock.cs)
    let exp_side = 52.0_f32;
    let exp_gap = 12.0_f32;
    let top_offset = orb_stack_top(island.h,n as f32);

    for (i, slot) in out.iter_mut().take(n).enumerate() {
        let col_r = diameter * 0.5;
        let step = diameter + 8.0;
        let col_cx = if left_side {island.x - 8.0 - col_r - i as f32*step}else{island.x + island.w + 8.0 + col_r + i as f32*step};
        let col_cy = island.y + island.h * 0.5;

        let exp_cx = if left_side {island.x-12.0-exp_side*0.5}else{island.x+island.w+12.0+exp_side*0.5};
        let exp_cy = island.y + top_offset + exp_side * 0.5 + i as f32 * (exp_side + exp_gap);
        let exp_r = 25.0_f32;

        *slot = (
            col_cx + (exp_cx - col_cx) * smooth_e,
            col_cy + (exp_cy - col_cy) * smooth_e,
            col_r + (exp_r - col_r) * smooth_e,
        );
    }
    out
}

pub fn control_tile_rect(
    state: &IslandState,
    config: &GlintConfig,
    kind: glint_core::ControlTileKind,
) -> Option<RectDip> {
    let body = compute_layout(state, 0).body;
    let (grid, placements) = glint_core::ControlGrid::for_room(body.w, body.h, &config.control_tiles);
    let p = placements.iter().find(|p| p.kind == kind)?;
    let (bx, by, bw, bh) = grid.bounds(p);
    Some(RectDip::new(body.x + bx, body.y + by, bw, bh))
}

pub fn compute_layout(state: &IslandState, active_agent_orbs: usize) -> IslandLayout {
    let m = state.metrics();
    let island = surface_rect(state,m.width_dip,m.height_dip);

    let toolbar_h = 38.0;
    let tab_w = 31.0;
    let tab_h = 26.0;
    let tab_gap = 2.0;
    let pages = state.visible_pages().len() as f32;
    let switch_w = pages * tab_w + (pages - 1.0).max(0.0) * tab_gap + 4.0;
    let side_inset = if state.notch_mode { 22.0 } else { 20.0 };
    let switch_box = RectDip::new(island.x + side_inset, island.y + 6.0, switch_w, 30.0);

    let btn_y = island.y + 8.0;
    let settings_btn = RectDip::new(island.x + island.w - side_inset - 26.0, btn_y, 26.0, 24.0);
    let sync_btn = RectDip::new(settings_btn.x - 6.0 - 26.0, btn_y, 26.0, 24.0);
    // Permanent Transfer Hub search pill (shelf-redesign-v1: width = clamp(w * 0.30, 150, 280), height = 22)
    let max_search_right = settings_btn.x - 8.0;
    let min_search_left = (switch_box.x + switch_box.w + 8.0).max(island.x + island.w * 0.5 + 24.0);
    let avail_search_w = (max_search_right - min_search_left).max(96.0);
    let search_w = glint_core::ShelfTier::search_width(island.w).min(avail_search_w);
    let hub_search_btn = RectDip::new(max_search_right - search_w, island.y + 9.0, search_w, 22.0);
    let hub_localsend_btn = RectDip::new(0.0, 0.0, 0.0, 0.0);

    let body = page_body(island, state.current_page);

    let orb_count = active_agent_orbs.min(3);
    let mut hit_left=island.x;
    let mut hit_top=island.y;
    let mut hit_right = island.x + island.w;
    let mut hit_bottom = island.y + island.h;
    if orb_count > 0 {
        let geos = compute_orb_geometries(island, state.expand_progress(), orb_count,state.edge==glint_core::ScreenEdge::Right, orb_diameter(state));
        for (cx, cy, r) in geos.iter().take(orb_count) {
            hit_left=hit_left.min(cx-r-4.0);
            hit_top=hit_top.min(cy-r-4.0);
            hit_right = hit_right.max(cx + r + 4.0);
            hit_bottom = hit_bottom.max(cy + r + 4.0);
        }
    }
    let hit_bounds = RectDip::new(
        hit_left,
        hit_top,
        hit_right - hit_left,
        hit_bottom - hit_top,
    );

    IslandLayout {
        island,
        radius_top: m.radius_top_dip,
        radius_bot: m.radius_bottom_dip,
        shoulder: m.shoulder_dip,
        toolbar_h,
        switch_box,
        tab_w,
        tab_h,
        tab_gap,
        sync_btn,
        hub_localsend_btn,
        hub_search_btn,
        settings_btn,
        body,
        hit_bounds,
    }
}

fn surface_rect(state:&IslandState,width:f32,height:f32)->RectDip {
    use glint_core::ScreenEdge;
    let shift=state.expanded_offset_dip*state.expand_progress();
    let gap=if state.notch_mode {0.0}else{2.0};
    let (x,y)=match state.edge {
        ScreenEdge::Top=>((state.canvas_width_dip-width)*0.5+shift,gap),
        ScreenEdge::Bottom=>((state.canvas_width_dip-width)*0.5+shift,state.canvas_height_dip-height-gap),
        ScreenEdge::Left=>(gap,(state.canvas_height_dip-height)*0.5+shift),
        ScreenEdge::Right=>(state.canvas_width_dip-width-gap,(state.canvas_height_dip-height)*0.5+shift),
    };
    RectDip::new(x,y,width,height)
}
pub(crate) fn settled_page_body(state: &IslandState, page: PageKind) -> RectDip {
    let (width, height) = state.page_size(page);
    let r = surface_rect(state, width, height);
    page_body(r,page)
}

pub(crate) fn page_body(island:RectDip,page:PageKind)->RectDip {
    if page==PageKind::Monitor {
        let bottom=if island.h<170.0{10.0}else{16.0};
        // The dock ends at 36 DIP. Leave 8 DIP of breathing room beneath it.
        RectDip::new(island.x+20.0,island.y+44.0,(island.w-40.0).max(0.0),(island.h-44.0-bottom).max(0.0))
    }else if page==PageKind::Hub {
        RectDip::new(island.x+22.0,island.y+40.0,(island.w-44.0).max(40.0),(island.h-52.0).max(20.0))
    }else {
        RectDip::new(island.x+14.0,island.y+42.0,(island.w-28.0).max(40.0),(island.h-56.0).max(20.0))
    }
}

fn settled_expanded_layout(state: &IslandState) -> IslandLayout {
    let (width, height) = state.page_size(state.current_page);
    let island = surface_rect(state, width, height);
    let toolbar_h = 38.0;
    let tab_w = 31.0;
    let tab_h = 26.0;
    let tab_gap = 2.0;
    let pages = state.visible_pages().len() as f32;
    let switch_w = pages * tab_w + (pages - 1.0).max(0.0) * tab_gap + 4.0;
    let side_inset = if state.notch_mode { 22.0 } else { 20.0 };
    let switch_box = RectDip::new(island.x + side_inset, island.y + 6.0, switch_w, 30.0);
    let btn_y = island.y + 8.0;
    let settings_btn = RectDip::new(island.x + island.w - side_inset - 26.0, btn_y, 26.0, 24.0);
    let sync_btn = RectDip::new(settings_btn.x - 6.0 - 26.0, btn_y, 26.0, 24.0);
    // Permanent Transfer Hub search pill (shelf-redesign-v1: width = clamp(w * 0.30, 150, 280), height = 22)
    let max_search_right = settings_btn.x - 8.0;
    let min_search_left = (switch_box.x + switch_box.w + 8.0).max(island.x + island.w * 0.5 + 24.0);
    let avail_search_w = (max_search_right - min_search_left).max(96.0);
    let search_w = glint_core::ShelfTier::search_width(island.w).min(avail_search_w);
    let hub_search_btn = RectDip::new(max_search_right - search_w, island.y + 9.0, search_w, 22.0);
    let hub_localsend_btn = RectDip::new(0.0, 0.0, 0.0, 0.0);
    let body = page_body(island, state.current_page);
    IslandLayout {
        island,
        radius_top: if state.notch_mode { 0.0 } else { IslandState::EXPANDED_RADIUS },
        radius_bot: IslandState::EXPANDED_RADIUS,
        shoulder: if state.notch_mode { 16.0 } else { 0.0 },
        toolbar_h,
        switch_box,
        tab_w,
        tab_h,
        tab_gap,
        sync_btn,
        hub_localsend_btn,
        hub_search_btn,
        settings_btn,
        body,
        hit_bounds: island,
    }
}

/// Union of the live island bounds and the settled morph destination so the Win32 HWND crop
/// stays constant across every animation frame (zero per-frame `SetWindowPos` jitter).
pub fn target_crop_bounds(state: &IslandState, data: &AppSnapshot, config: &GlintConfig) -> RectDip {
    let orb_count = effective_orb_count(state, data, config);
    let live = compute_layout(state, orb_count).hit_bounds;
    let (tw, th) = state.target_size_dip();
    let target_island = surface_rect(state, tw, th);
    let mut left = live.x.min(target_island.x);
    let mut top = live.y.min(target_island.y);
    let mut right = (live.x + live.w).max(target_island.x + target_island.w);
    let mut bottom = (live.y + live.h).max(target_island.y + target_island.h);
    if orb_count > 0 {
        let target_exp = if state.expanded { 1.0 } else { 0.0 };
        let geos = compute_orb_geometries(
            target_island,
            target_exp,
            orb_count,
            state.edge == glint_core::ScreenEdge::Right,
            orb_diameter(state),
        );
        for (cx, cy, r) in geos.iter().take(orb_count) {
            left = left.min(cx - r - 4.0);
            top = top.min(cy - r - 4.0);
            right = right.max(cx + r + 4.0);
            bottom = bottom.max(cy + r + 4.0);
        }
    }
    RectDip::new(left, top, right - left, bottom - top)
}

/// Builds GPU spherical droplet uniforms for up to 3 independent floating Agent orbs
/// in BOTH collapsed (horizontal row) AND expanded (vertical stack) states!
pub fn compute_orb_uniforms(
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    scale: f32,
    time_sec: f32,
) -> [DropletOrbUniform; 3] {
    // Preserve shared geometry for callers/hit-testing, but suppress GPU glass.
    let mut out=[DropletOrbUniform::default();3];
    let count=effective_orb_count(state,data,config);
    let geos=compute_orb_geometries(compute_layout(state,count).island,state.expand_progress(),count,
        state.edge==ScreenEdge::Right, orb_diameter(state));
    for (i,s) in data.agents.dock_sessions().take(count).enumerate() {
        let (x,y,r)=geos[i];let c=config.agent_status_color(s);
        out[i]=DropletOrbUniform{cx_px:x*scale,cy_px:y*scale,radius_px:r*scale,
            alpha:0.0,r:c.r,g:c.g,b:c.b,pulse:0.0};
    }
    let _=time_sec;
    out
}

pub fn hit_test_point(
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    x: f32,
    y: f32,
) -> bool {
    input_regions(state,data,config).iter().any(|r|r.contains(x,y))
}

/// Routes mouse wheel intelligently: scrolls lists when hovering a list, switches pages otherwise.
pub fn handle_wheel(
    state: &mut IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    ui: &mut UiViewState,
    delta_steps: i32,
) {
    if scroll_content(state,data,config,ui,delta_steps){return;}
    state.step_page_wheel(delta_steps as isize);
}
pub fn scroll_content(state:&IslandState,data:&AppSnapshot,config:&GlintConfig,ui:&mut UiViewState,delta_steps:i32)->bool {
    if state.expanded {
        let layout = compute_layout(state, effective_orb_count(state, data, config));
        if let Some((hx, hy)) = ui.hovered_pt {
            if state.current_page == PageKind::Controls
                && views::controls::scroll_devices(
                    layout.body,
                    &data.controls,
                    config,
                    ui,
                    hx,
                    hy,
                    delta_steps,
                )
            {
                return true;
            }
            if state.current_page == PageKind::Monitor
                && views::monitor::scroll(layout.body,config,&data.monitor,ui,hx,hy,delta_steps as i32)
            {
                return true;
            }
            if state.current_page == PageKind::Agents && views::agents::scroll(layout.body,&data.agents,config,ui,hx,hy,delta_steps) { return true; }
            if state.current_page == PageKind::Usage
                && views::usage::scroll_details(layout.body, &data.usage, config, ui, delta_steps)
            {
                return true;
            }
            if state.current_page == PageKind::Hub {
                if views::hub::clip_list_rect(layout.body, &data.hub, ui).contains(hx, hy) {
                    let count = views::hub::shown_clip_indices(&data.hub, ui).len();
                    let max_scroll = count.saturating_sub(3);
                    ui.clip_scroll = (ui.clip_scroll as isize + delta_steps as isize)
                        .clamp(0, max_scroll as isize) as usize;
                    return true;
                }
                if views::hub::file_list_rect(layout.body, &data.hub, ui).contains(hx, hy) {
                    let count = views::hub::shown_file_indices(&data.hub, ui).len();
                    let max_scroll = count.saturating_sub(2);
                    ui.file_scroll = (ui.file_scroll as isize + delta_steps as isize)
                        .clamp(0, max_scroll as isize) as usize;
                    return true;
                }
            }
        }
    }
    false
}

pub fn begin_slider_drag(
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    x: f32,
    y: f32,
) -> Option<SliderDrag> {
    if !state.expanded
        || state.expand_progress() < 0.98
        || state.transition.is_some()
        || state.current_page != PageKind::Controls
    {
        return None;
    }
    let layout = compute_layout(state, 0);
    if !layout.body.contains(x, y) {
        return None;
    }
    views::controls::begin_slider_drag(layout.body, config, &data.controls, x, y)
}

pub fn hit_test_drag(
    state: &IslandState,
    _config: &GlintConfig,
    ui: &mut UiViewState,
    _x: f32,
    y: f32,
) -> Option<UiAction> {
    if !state.expanded || state.current_page != PageKind::Controls {
        return None;
    }
    let drag = ui.dragging_slider.as_mut()?;
    views::controls::update_slider_drag(drag, y)
}

pub fn hub_tray_target_width(state: &IslandState, data: &AppSnapshot) -> f32 {
    let body = settled_page_body(state, PageKind::Hub);
    views::hub::tray_target_width(body, &data.hub)
}

pub fn begin_hub_drag(
    state: &IslandState,
    data: &AppSnapshot,
    ui: &UiViewState,
    x: f32,
    y: f32,
) -> Option<crate::state::HubDrag> {
    if !state.expanded
        || state.expand_progress() < 0.98
        || state.transition.is_some()
        || state.current_page != PageKind::Hub
    {
        return None;
    }
    let layout = compute_layout(state, 0);
    if !layout.body.contains(x, y) {
        return None;
    }
    views::hub::begin_drag(layout.body, &data.hub, ui, x, y)
}

pub fn hit_hub_drop_target(
    state: &IslandState,
    data: &AppSnapshot,
    ui: &UiViewState,
    x: f32,
    y: f32,
) -> Option<views::hub::HubDropTarget> {
    if !state.expanded || state.current_page != PageKind::Hub {
        return None;
    }
    let layout = compute_layout(state, 0);
    views::hub::hit_drop_target(layout.body, &data.hub, ui, x, y)
}

pub fn double_click_hub_file(
    state: &IslandState,
    data: &AppSnapshot,
    ui: &UiViewState,
    x: f32,
    y: f32,
) -> Option<usize> {
    if !state.expanded || state.expand_progress() < 0.98 || state.current_page != PageKind::Hub {
        return None;
    }
    let layout = compute_layout(state, 0);
    views::hub::double_click_file(layout.body, &data.hub, ui, x, y)
}

pub fn hit_test_click(
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    ui: &UiViewState,
    x: f32,
    y: f32,
) -> (UiAction, Option<SliderKind>) {
    hit_test_click_with_mods(state, data, config, ui, x, y, false)
}

pub fn hit_test_click_with_mods(
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    ui: &UiViewState,
    x: f32,
    y: f32,
    ctrl_down: bool,
) -> (UiAction, Option<SliderKind>) {
    let active_orbs = effective_orb_count(state, data, config);
    let layout = compute_layout(state, active_orbs);

    if orb_at_point(state,data,config,ui,x,y).is_some() { return (UiAction::BounceAgentOrb, None); }

    if !layout.island.contains(x, y) {
        return (UiAction::None, None);
    }

    if !state.expanded {
        if state.expand_progress()<0.02 && !state.is_morphing() {
            if let Some(action)=crate::compact::offer_action(layout.island,data,config,x,y){return (action,None);}
        }
        let u = ((x - layout.island.x) / layout.island.w.max(1.0)).clamp(0.0, 1.0);
        let v = ((y - layout.island.y) / layout.island.h.max(1.0)).clamp(0.0, 1.0);
        return (UiAction::ExpandFromPill { u, v }, None);
    }

    // Page switch capsule buttons
    for (idx, &page) in state.visible_pages().iter().enumerate() {
        let tx = layout.switch_box.x + 2.0 + idx as f32 * (layout.tab_w + layout.tab_gap);
        let tr = RectDip::new(tx, layout.switch_box.y + 2.0, layout.tab_w, layout.tab_h);
        if tr.contains(x, y) {
            return (UiAction::SwitchPage(page), None);
        }
    }

    // Context-aware right toolbar buttons (exact BrimDeck MainWindow.xaml)
    if state.current_page==PageKind::Music&&state.transition.is_none()&&state.expand_progress()>=0.98 {
        let g=views::music::geometry(layout.body,config);
        if g.source.contains(x,y)&&!data.audio.media.sources.is_empty(){return (UiAction::OpenMediaSources,None);}
    }
    if layout.settings_btn.contains(x, y) {
        return (UiAction::OpenSettings, None);
    }
    if state.current_page == PageKind::Usage && layout.sync_btn.contains(x, y) {
        return (UiAction::RefreshAll, None);
    }
    if state.current_page == PageKind::Hub {
        if layout.hub_search_btn.contains(x, y) {
            if !ui.hub_query.is_empty()
                && x >= layout.hub_search_btn.x + layout.hub_search_btn.w - 22.0
            {
                return (UiAction::ClearHubSearch, None);
            }
            return (UiAction::FocusHubSearch, None);
        }
    }

    // Content is clipped to the growing dock, not squeezed into tiny intermediate tiles.
    // Until it settles, a click must not toggle a control hidden by the transition.
    if state.expand_progress() >= 0.98 && state.transition.is_none() && layout.body.contains(x, y) {
        match state.current_page {
            PageKind::Controls => {
                let (act, slider) = views::controls::hit_test_with_audio(layout.body, config,&data.audio, x, y);
                if act != UiAction::None || slider.is_some() {
                    return (act, slider);
                }
            }
            PageKind::Monitor => {
                let act = views::monitor::hit_test(
                    layout.body,
                    x,
                    y,
                    &data.monitor,
                    config,
                    ui,
                );
                if act != UiAction::None {
                    return (act, None);
                }
            }
            PageKind::Hub => {
                let act = views::hub::hit_test(
                    layout.body,
                    x,
                    y,
                    &data.hub,
                    config.clipboard_layout,
                    ui,
                    ctrl_down,
                );
                if act != UiAction::None {
                    return (act, None);
                }
            }
            PageKind::Usage => {
                let act = views::usage::hit_test(layout.body, x, y, &data.usage, config, ui);
                if act != UiAction::None {
                    return (act, None);
                }
            }
            PageKind::Agents => {
                let act = views::agents::hit_test(layout.body, x, y, &data.agents, ui, config);
                if act != UiAction::None {
                    return (act, None);
                }
            }
            PageKind::Music => {
                let act = views::music::hit_test(layout.body, &data.audio, config, x, y);
                if act != UiAction::None {
                    return (act, None);
                }
            }
            PageKind::Assistant => {}
        }
    }

    let u = ((x - layout.island.x) / layout.island.w.max(1.0)).clamp(0.0, 1.0);
    let v = ((y - layout.island.y) / layout.island.h.max(1.0)).clamp(0.0, 1.0);
    (UiAction::RippleOnly { u, v }, None)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_island_ui(
    _factory: &ID2D1Factory1,
    d2d: &ID2D1DeviceContext,
    painter: &mut UiPainter<'_>,
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    ui: &UiViewState,
    wave_color: Color4,
    time_sec: f32,
) {
    painter.set_locale(&config.language);
    let time_sec=if state.animations_enabled {time_sec} else {0.0};
    let layout = compute_layout_with_ui(state, data, config, ui);
    let palette = config.panel_palette();
    let is_glass = state.theme.is_glass();
    let is_light = state.theme.is_light();

    // GPU liquid_glass.hlsl renders the v6 LocalSend liquid conduit + physical bottom-edge bulge
    // directly inside the island glass surface; music keeps its own audio wave when no transfer is active.
    if music_wave_visible(state,data,config,ui) {
        let accent=data.audio.cover_tint().unwrap_or(wave_color);
        painter.draw_music_wave(layout.island.x,layout.island.y,layout.island.w,layout.island.h,layout.radius_bot,&state.wave,accent,state.edge);
    }

    // 2. Collapsed pill BrimDeck compact telemetry strip (anchored at collapsed geometry + gentle scale handoff)
    let pill_alpha = state.compact_alpha();
    let visuals = dock_visuals(state, data, config, ui);
    let island_deform = aggregate_island_deform(&visuals);
    let live_island = deformed_island_rect(layout.island, state, island_deform);

    if pill_alpha > 0.01 && !ui.move_armed {
        let (cw, ch) = state.collapsed_base_size_dip();
        let dock_dir = if state.edge == ScreenEdge::Right { -1.0 } else { 1.0 };
        let breath_shift = dock_dir * (island_deform.dock_delta_dip * 0.16).clamp(-1.2, 1.5);
        let pill_rect = RectDip::new(
            layout.island.x + (layout.island.w - cw) * 0.5 + breath_shift,
            match state.edge {
                ScreenEdge::Bottom => live_island.y + live_island.h - ch,
                ScreenEdge::Top => live_island.y,
                ScreenEdge::Left | ScreenEdge::Right => {
                    live_island.y + (live_island.h - ch) * 0.5
                }
            },
            cw,
            ch,
        );
        let needs_layer = state.is_morphing() || pill_alpha < 0.995;
        let clipped = if needs_layer {
            painter.push_island_clip_opacity(
                live_island.x,
                live_island.y,
                live_island.w,
                live_island.h,
                layout.radius_top,
                layout.radius_bot,
                state.edge,
                pill_alpha,
            )
        } else {
            let clip_r = layout.radius_bot.min(live_island.h * 0.5).min(live_island.w * 0.5);
            painter.push_round_clip(
                live_island.x,
                live_island.y,
                live_island.w,
                live_island.h,
                clip_r,
            )
        };
        let inner_alpha = if needs_layer && clipped { 1.0 } else { pill_alpha };
        let scale = state.compact_scale();
        if (scale - 1.0).abs() > 0.002 {
            let cx = pill_rect.x + pill_rect.w * 0.5;
            let cy = pill_rect.y + pill_rect.h * 0.5;
            painter.with_scale_at(cx * (1.0 - scale), cy * (1.0 - scale), scale, |p| {
                draw_collapsed_pill_content(p, pill_rect, state, data, config, ui, &palette, inner_alpha);
            });
        } else {
            draw_collapsed_pill_content(
                painter,
                pill_rect,
                state,
                data,
                config,
                ui,
                &palette,
                inner_alpha,
            );
        }
        if clipped {
            painter.pop_round_clip();
        }
    }
    if pill_alpha>0.01 {
        let r=layout.island;
        if ui.move_armed {
            painter.stroke_round_rect(r.x+1.0,r.y+1.0,r.w-2.0,r.h-2.0,layout.radius_bot,1.5,palette.accent.with_alpha(pill_alpha));
            let cx=r.x+r.w*0.5;let cy=r.y+r.h*0.5;let ink=palette.accent.with_alpha(pill_alpha);
            for (dx,dy) in [(1.0,0.0),(-1.0,0.0),(0.0,1.0),(0.0,-1.0)] {
                painter.draw_line(cx,cy,cx+dx*8.0,cy+dy*8.0,1.6,ink);
                painter.draw_line(cx+dx*8.0,cy+dy*8.0,cx+dx*5.0-dy*3.0,cy+dy*5.0+dx*3.0,1.6,ink);
                painter.draw_line(cx+dx*8.0,cy+dy*8.0,cx+dx*5.0+dy*3.0,cy+dy*5.0-dx*3.0,1.6,ink);
            }
        }else if compact_grips_enabled(state,config) {
            let edge=ui.collapsed_drag.as_ref().and_then(|d|match d.kind{crate::gestures::CollapsedDragKind::Resize(e)=>Some(e),_=>None})
                .unwrap_or_else(||ui.hovered_pt.map_or(ResizeEdge::NONE,|(x,y)|collapsed_resize_edge(state,config,x,y)));
            if edge!=ResizeEdge::NONE{let (f,_,_)=in_frame(r,state.edge,r.x,r.y);
                for (e,x) in [(ResizeEdge::LEFT,5.0),(ResizeEdge::RIGHT,f.w-7.0)] {
                    let g=from_frame(r,state.edge,RectDip::new(x,(f.h-12.0)*0.5,2.0,12.0));
                    painter.fill_round_rect(g.x,g.y,g.w,g.h,1.0,if edge.has(e){palette.accent.with_alpha(pill_alpha)}else{palette.text_muted.with_alpha(0.4*pill_alpha)});
                }
            }
        }
    }

    // 3. Expanded BrimDeck toolbar + page body laid out at crisp 1:1 settled coordinates, clipped to
    //    the live morphing island and faded as ONE atomic layer (no blurry fractional scaling, matching
    //    BrimDeck MainWindow.xaml.cs:1077-1079). Gently dims when a 2nd-layer iOS popup sheet is open.
    let popup_dim = 1.0 - ui.popup_dim.value().clamp(0.0, 1.0) * 0.56;
    let exp_alpha = state.expanded_alpha() * popup_dim;
    if exp_alpha > 0.01 {
        let settled_layout = if state.is_morphing() {
            settled_expanded_layout(state)
        } else {
            layout
        };
        let needs_morph_layer = state.is_morphing() || exp_alpha < 0.995;
        let morph_clip = if needs_morph_layer {
            painter.push_island_clip_opacity(
                layout.island.x,
                layout.island.y,
                layout.island.w,
                layout.island.h,
                layout.radius_top,
                layout.radius_bot,
                state.edge,
                exp_alpha,
            )
        } else {
            false
        };
        let content_alpha = if morph_clip { 1.0 } else { exp_alpha };

        draw_toolbar(painter, &settled_layout, state, data, config, ui, &palette, content_alpha, time_sec, d2d);
        if state.current_page==PageKind::Music&&state.transition.is_none(){views::music::draw_source(painter,settled_layout.body,&data.audio,config,&palette,content_alpha);}

        painter.push_clip(
            settled_layout.body.x - 4.0,
            settled_layout.body.y - 2.0,
            settled_layout.body.w + 8.0,
            settled_layout.body.h + 6.0,
        );
        if let Some(tr) = state.transition {
            let prog = tr.eased_progress();
            let shift = 16.0;
            let from_alpha = (1.0 - prog) * content_alpha;
            let to_alpha = prog * content_alpha;
            if from_alpha > 0.01 {
                let mut r = settled_page_body(state, tr.from);
                r.x -= tr.direction * prog * shift;
                draw_page(
                    painter, tr.from, r, data, config, &palette, ui, wave_color, is_glass,
                    is_light, time_sec, from_alpha,
                );
            }
            if to_alpha > 0.01 {
                let mut r = settled_page_body(state, tr.to);
                r.x += tr.direction * (1.0 - prog) * shift;
                draw_page(
                    painter, tr.to, r, data, config, &palette, ui, wave_color, is_glass, is_light,
                    time_sec, to_alpha,
                );
            }
        } else {
            draw_page(
                painter,
                state.current_page,
                settled_page_body(state, state.current_page),
                data,
                config,
                &palette,
                ui,
                wave_color,
                is_glass,
                is_light,
                time_sec,
                content_alpha,
            );
        }
        painter.pop_clip();

        draw_resize_hints(painter, state, config, ui, &palette, content_alpha);

        // Subtle floating status toast (e.g. "已粘贴" / "已复制恢复命令")
        if let Some(msg) = ui.status_toast.as_deref() {
            let toast_a = if state.animations_enabled {
                (ui.status_toast_sec / 0.35).clamp(0.0, 1.0) * content_alpha
            } else {
                content_alpha
            };
            let tw = (msg.chars().count() as f32 * 11.0 + 26.0).clamp(86.0, 220.0);
            let tx = settled_layout.island.x + (settled_layout.island.w - tw) * 0.5;
            let ty = settled_layout.island.y + settled_layout.island.h - 34.0;
            painter.fill_round_rect(
                tx,
                ty,
                tw,
                24.0,
                12.0,
                palette.accent.with_alpha(0.92 * toast_a),
            );
            painter.draw_text(
                msg,
                tx,
                ty,
                tw,
                24.0,
                TextStyle::CaptionCenter,
                Color4::new(1.0, 1.0, 1.0, toast_a),
            );
        }

        if morph_clip {
            painter.pop_round_clip();
        }
    }

    // GPU liquid_glass.hlsl renders the unified C2-SDF island + concave hourglass liquid bridge;
    // Direct2D composites the swirling phase-specific Agent fluid cleanly inside each orb.
    for o in visuals {
        let fluid_alpha = (o.alpha * o.overlay_alpha).clamp(0.0, 1.0);
        if fluid_alpha <= 0.002 || o.radius <= 0.8 {
            continue;
        }
        let accent = views::agents::fluid_color(o.session, config).with_alpha(fluid_alpha);
        let rim_inset = (o.blend_k * 0.14).min(0.65);
        let draw_r = (o.radius - rim_inset).max(0.8);
        painter.with_stretch_at(o.cx, o.cy, o.sx, o.sy, |p| {
            views::agents::draw_dock_status(
                p,
                RectDip::new(o.cx - draw_r, o.cy - draw_r, draw_r * 2.0, draw_r * 2.0),
                o.session,
                accent,
                is_light,
                is_glass,
                time_sec,
                state.animations_enabled,
            );
            if o.impact > 0.001 {
                p.stroke_circle(
                    o.cx,
                    o.cy,
                    draw_r * (0.40 + 0.22 * (1.0 - o.impact)),
                    draw_r * 0.032,
                    Color4::new(1.0, 1.0, 1.0, o.impact * 0.18 * fluid_alpha),
                );
            }
        });
    }
}

fn draw_resize_hints(p:&mut UiPainter<'_>,state:&IslandState,cfg:&GlintConfig,ui:&UiViewState,pal:&ThemePalette,alpha:f32) {
    if !panel_grips_enabled(state,cfg){return;}
    let r=compute_layout(state,0).island;let (f,_,_)=in_frame(r,state.edge,r.x,r.y);
    let edge=ui.resizing_panel.map(|d|d.edge).unwrap_or_else(||ui.hovered_pt.map_or(ResizeEdge::NONE,|(x,y)|panel_resize_edge(state,cfg,x,y)));
    // Three understated edge rods instead of a permanent, mismatched corner hatch.
    for (e,g) in [(ResizeEdge::LEFT,RectDip::new(3.0,(f.h*0.5).max(50.0),2.0,24.0)),
        (ResizeEdge::RIGHT,RectDip::new(f.w-5.0,(f.h*0.5).max(50.0),2.0,24.0)),
        (ResizeEdge::BOTTOM,RectDip::new(f.w*0.5-14.0,f.h-5.0,28.0,2.0))] {
        let near=ui.hovered_pt.is_some_and(|(x,y)|{let (_,x,y)=in_frame(r,state.edge,x,y);
            y>=38.0&&x>= -12.0&&x<=f.w+12.0&&y<=f.h+12.0&&(x.min(f.w-x).min(f.h-y))<44.0});
        if !near&&!edge.has(e){continue;}
        let g=from_frame(r,state.edge,g);p.fill_round_rect(g.x,g.y,g.w,g.h,1.0,
            if edge.has(e){pal.accent.with_alpha(alpha*0.95)}else{pal.text_muted.with_alpha(alpha*0.35)});
    }
}

fn draw_collapsed_pill_content(painter: &mut UiPainter<'_>, r:RectDip,state:&IslandState,data:&AppSnapshot,config:&GlintConfig,ui:&UiViewState,palette:&ThemePalette,alpha:f32) {
    crate::compact::draw(painter,r,state,data,config,ui,palette,alpha);
}

fn refresh_rotation(old: windows::Foundation::Numerics::Matrix3x2, cx:f32, cy:f32, angle:f32) -> windows::Foundation::Numerics::Matrix3x2 {
    let (sin,cos)=angle.sin_cos();
    let tx=cx-cx*cos+cy*sin;let ty=cy-cx*sin-cy*cos;
    windows::Foundation::Numerics::Matrix3x2 {
        M11:cos*old.M11+sin*old.M21, M12:cos*old.M12+sin*old.M22,
        M21:-sin*old.M11+cos*old.M21, M22:-sin*old.M12+cos*old.M22,
        M31:tx*old.M11+ty*old.M21+old.M31, M32:tx*old.M12+ty*old.M22+old.M32,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_toolbar(
    painter: &mut UiPainter<'_>,
    layout: &IslandLayout,
    state: &IslandState,
    data: &AppSnapshot,
    config: &GlintConfig,
    ui: &UiViewState,
    palette: &ThemePalette,
    alpha: f32,
    time_sec: f32,
    d2d: &ID2D1DeviceContext,
) {
    let sb = layout.switch_box;
    let is_light = state.theme.is_light();

    // A quiet shared track keeps navigation separate from page content.
    painter.fill_round_rect(
        sb.x,
        sb.y,
        sb.w,
        sb.h,
        8.0,
        palette
            .switch_fill
            .with_alpha(palette.switch_fill.a * alpha),
    );
    let cap_pos = state.capsule_position();
    let cap_x = sb.x + 2.0 + cap_pos * (layout.tab_w + layout.tab_gap);
    painter.fill_round_rect(
        cap_x,
        sb.y + 2.0,
        layout.tab_w,
        layout.tab_h,
        8.0,
        if is_light {
            Color4::new(0.0, 0.0, 0.0, 0.09 * alpha)
        } else {
            Color4::new(1.0, 1.0, 1.0, 0.145 * alpha)
        },
    );

    for (idx, &page) in state.visible_pages().iter().enumerate() {
        let tx = sb.x + 2.0 + idx as f32 * (layout.tab_w + layout.tab_gap);
        let tr = RectDip::new(tx, sb.y + 2.0, layout.tab_w, layout.tab_h);
        let is_cur = page == state.current_page;
        let is_hov = ui.hovered_pt.is_some_and(|(x, y)| tr.contains(x, y));
        if is_hov && !is_cur {
            painter.fill_round_rect(
                tx,
                sb.y + 2.0,
                layout.tab_w,
                layout.tab_h,
                8.0,
                Color4::new(1.0, 1.0, 1.0, (if is_light { 0.18 } else { 0.06 }) * alpha),
            );
        }
        let col = if is_cur {
            palette.text_primary
        } else if is_hov {
            palette.text_secondary
        } else if is_light {
            Color4::from_hex(0x646A78, 0.92)
        } else {
            Color4::from_hex(0x949AA8, 0.92)
        };
        painter.draw_icon(
            page_icon(page),
            tx + (layout.tab_w - 18.0) * 0.5,
            sb.y + 2.0 + (layout.tab_h - 18.0) * 0.5,
            18.0,
            col.with_alpha(col.a * alpha),
        );
        if page == PageKind::Agents && data.agents.active_count() > 0 {
            painter.fill_circle(
                tx + layout.tab_w - 5.5,
                sb.y + 6.0,
                2.5,
                palette.accent.with_alpha(alpha),
            );
        }
    }

    // Center: BrimDeck crisp HH:mm clock (hidden in Usage Model Details view, matching UsagePanel.cs)
    if !(state.current_page == PageKind::Usage && ui.usage_model_details_open) && !(state.current_page==PageKind::Agents&&layout.island.w<560.0) {
        painter.draw_text(
            &data.clock_hhmm,
            layout.island.x + layout.island.w * 0.5 - 32.0,
            layout.island.y + 8.0,
            64.0,
            24.0,
            TextStyle::ClockCenter,
            palette.text_secondary.with_alpha(0.84 * alpha),
        );
    }

    // Context-aware right toolbar controls (exact BrimDeck MainWindow.xaml + UsageSynchronization.cs)
    if state.current_page == PageKind::Usage {
        let r = layout.sync_btn;
        let hov = ui.hovered_pt.is_some_and(|(x, y)| r.contains(x, y));
        if hov {
            painter.fill_round_rect(
                r.x,
                r.y,
                r.w,
                r.h,
                7.0,
                palette.card_hover.with_alpha(palette.card_hover.a * alpha),
            );
        }
        let show_countdown = !ui.usage_model_details_open;
        if show_countdown {
            let progress = data.usage.sync_ring_fraction(
                std::time::Instant::now(),
                config.usage_settings.refresh_seconds,
            );
            let ring_color = if data.usage.syncing {
                palette.accent.with_alpha(0.92 * alpha)
            } else if hov {
                palette.text_primary.with_alpha(0.85 * alpha)
            } else {
                palette.text_secondary.with_alpha(0.76 * alpha)
            };
            painter.draw_ring(
                r.x + r.w * 0.5,
                r.y + r.h * 0.5,
                10.2,
                1.25,
                progress,
                palette.track.with_alpha(0.55 * alpha),
                ring_color,
            );
        }
        let col = if hov || data.usage.syncing {
            palette.text_primary
        } else {
            palette.text_secondary
        };
        let mut old = windows::Foundation::Numerics::Matrix3x2::default();
        let turning = data.usage.syncing && state.animations_enabled;
        if turning {
            unsafe {
                d2d.GetTransform(&mut old);
            }
            let angle = time_sec.rem_euclid(1.0) * std::f32::consts::TAU;
            let matrix = refresh_rotation(old, r.x + r.w * 0.5, r.y + r.h * 0.5, angle);
            unsafe {
                d2d.SetTransform(&matrix);
            }
        }
        let icon_size = if show_countdown { 13.0 } else { 15.5 };
        painter.draw_icon(
            IconKind::Refresh,
            r.x + (r.w - icon_size) * 0.5,
            r.y + (r.h - icon_size) * 0.5,
            icon_size,
            col.with_alpha(col.a * alpha),
        );
        if turning {
            unsafe {
                d2d.SetTransform(&old);
            }
        }
    }

    if state.current_page == PageKind::Hub {
        // Permanent rounded search pill (shelf-redesign-v1: LocalSend switch lives in right file tray header)
        let sb = layout.hub_search_btn;
        let sb_hov = ui.hovered_pt.is_some_and(|(x, y)| sb.contains(x, y));
        let fill = if ui.hub_searching {
            if is_light {
                Color4::from_hex(0xD5D5DD, 0.96 * alpha)
            } else {
                Color4::from_hex(0x232327, 0.98 * alpha)
            }
        } else if sb_hov {
            palette.card_hover.with_alpha(palette.card_hover.a * alpha)
        } else if is_light {
            Color4::from_hex(0xE8E8EC, 0.94 * alpha)
        } else {
            Color4::from_hex(0x141416, 0.94 * alpha)
        };
        painter.fill_round_rect(sb.x, sb.y, sb.w, sb.h, 11.0, fill);
        if ui.hub_searching {
            painter.stroke_round_rect(
                sb.x,
                sb.y,
                sb.w,
                sb.h,
                11.0,
                0.9,
                palette.accent.with_alpha(0.70 * alpha),
            );
        }
        painter.draw_icon(
            IconKind::Search,
            sb.x + 8.0,
            sb.y + (sb.h - 11.0) * 0.5,
            11.0,
            if ui.hub_searching {
                palette.text_secondary.with_alpha(alpha)
            } else {
                palette.text_muted.with_alpha(alpha)
            },
        );
        let clear_reserve = if ui.hub_query.is_empty() { 8.0 } else { 22.0 };
        let placeholder = if sb.w < 175.0 {
            "搜索内容、文件…"
        } else {
            "搜索内容、文件、来源、类型"
        };
        let text = if ui.hub_query.is_empty() {
            if ui.hub_searching {
                "|".to_string()
            } else {
                placeholder.to_string()
            }
        } else if ui.hub_searching {
            format!("{}|", ui.hub_query)
        } else {
            ui.hub_query.clone()
        };
        let col = if ui.hub_query.is_empty() && !ui.hub_searching {
            palette.text_muted
        } else {
            palette.text_primary
        };
        painter.draw_text(
            &text,
            sb.x + 23.0,
            sb.y,
            (sb.w - 23.0 - clear_reserve).max(20.0),
            sb.h,
            TextStyle::Micro,
            col.with_alpha(col.a * alpha),
        );
        if !ui.hub_query.is_empty() {
            let xr = RectDip::new(sb.x + sb.w - 20.0, sb.y + 2.0, 18.0, 18.0);
            painter.draw_icon(
                IconKind::Close,
                xr.x + 4.0,
                xr.y + 4.0,
                10.0,
                palette.text_muted.with_alpha(alpha),
            );
        }
    }

    // Settings gear (always rightmost)
    let sr = layout.settings_btn;
    let sr_hov = ui.hovered_pt.is_some_and(|(x, y)| sr.contains(x, y));
    if sr_hov {
        painter.fill_round_rect(
            sr.x,
            sr.y,
            sr.w,
            sr.h,
            7.0,
            palette.card_hover.with_alpha(palette.card_hover.a * alpha),
        );
    }
    let gear_col = if sr_hov {
        palette.text_primary
    } else {
        palette.text_secondary
    };
    painter.draw_icon(
        IconKind::Settings,
        sr.x + (sr.w - 17.5) * 0.5,
        sr.y + (sr.h - 17.5) * 0.5,
        17.5,
        gear_col.with_alpha(gear_col.a * alpha),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_page(
    painter: &mut UiPainter<'_>,
    page: PageKind,
    area: RectDip,
    data: &AppSnapshot,
    config: &GlintConfig,
    palette: &ThemePalette,
    ui: &UiViewState,
    _wave_color: Color4,
    is_glass: bool,
    is_light: bool,
    time_sec: f32,
    alpha: f32,
) {
    match page {
        PageKind::Controls => views::controls::draw(
            painter,
            area,
            &data.controls,
            &data.audio,
            config,
            palette,
            ui,
            is_glass,
            is_light,
            alpha,
        ),
        PageKind::Monitor => views::monitor::draw(
            painter,
            area,
            &data.monitor,
            palette,
            config,
            ui,
            is_glass,
            is_light,
            alpha,
        ),
        PageKind::Hub => views::hub::draw(
            painter,
            area,
            &data.hub,
            palette,
            config.clipboard_layout,
            ui,
            is_glass,
            is_light,
            time_sec,
            alpha,
        ),
        PageKind::Usage => views::usage::draw(painter, area, &data.usage, config, &data.clock_hhmm, palette, ui, alpha),
        PageKind::Agents => views::agents::draw(
            painter,
            area,
            &data.agents,
            palette,
            ui,
            is_glass,
            is_light,
            time_sec,
            alpha,
            config,
        ),
        PageKind::Assistant => views::assistant::draw(painter, area, palette, alpha),
        PageKind::Music => {
            views::music::draw_with_seek(painter, area, &data.audio, config, palette, alpha,ui.music_seek_seconds)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_orbs_match_surface_depth_and_share_draw_hover_and_click_geometry() {
        let cfg=GlintConfig::default();let mut data=AppSnapshot::default();
        data.agents.sessions.push(glint_core::AgentSession{key:"fixture".into(),phase:glint_core::AgentPhase::Thinking,..Default::default()});
        for edge in [ScreenEdge::Top,ScreenEdge::Bottom,ScreenEdge::Left,ScreenEdge::Right] {
            for height in [24.0,36.0,48.0,64.0] {
                let mut state=IslandState::new(glint_core::ThemeKind::Dark,false,false);
                state.set_edge_frame(edge,1920.0,1080.0);state.collapsed_height_dip=height;
                state.set_compact_depth(height);state.set_expanded(false);state.settle_geometry();
                let mut ui=UiViewState::default();ui.agent_dock.sync(&data.agents.sessions,true,false);
                let visuals=dock_visuals(&state,&data,&cfg,&ui);let o=&visuals[0];
                let r=compute_layout(&state,0).island;
                assert!((o.radius*2.0-r.w.min(r.h)).abs()<0.01,"{edge:?} {height}");
                assert!(hit_test_point_with_ui(&state,&data,&cfg,&ui,o.cx,o.cy));
                assert_eq!(hit_test_click(&state,&data,&cfg,&ui,o.cx,o.cy).0,UiAction::BounceAgentOrb);
                state.set_expanded(true);state.settle_geometry();
                let visuals=dock_visuals(&state,&data,&cfg,&ui);let o=&visuals[0];let r=compute_layout(&state,0).island;
                let bridge_x=if o.cx<r.x{r.x-4.0}else{r.x+r.w+4.0};
                assert!(hit_test_point_with_ui(&state,&data,&cfg,&ui,bridge_x,o.cy));
            }
        }
    }
    #[test]
    fn disappearing_orbs_still_draw_but_cannot_open_tasks_and_press_scales_only_the_orb() {
        let state=IslandState::new(glint_core::ThemeKind::Dark,false,false);let cfg=GlintConfig::default();
        let mut data=AppSnapshot::default();data.agents.sessions.push(glint_core::AgentSession{
            key:"fixture".into(),phase:glint_core::AgentPhase::Tool,..Default::default()});
        let mut ui=UiViewState::default();ui.agent_dock.sync(&data.agents.sessions,true,false);
        let before=dock_visuals(&state,&data,&cfg,&ui)[0].radius;
        ui.agent_dock.press(Some(data.agents.sessions[0].visual_key()));ui.agent_dock.sync(&data.agents.sessions,true,false);
        assert!(dock_visuals(&state,&data,&cfg,&ui)[0].radius<before);
        data.agents.sessions.clear();ui.agent_dock.sync(&[],true,true);ui.agent_dock.step(0.05,true);
        let visuals=dock_visuals(&state,&data,&cfg,&ui);let o=&visuals[0];
        assert!(o.alpha>0.0&&!o.interactive);
        assert!(orb_at_point(&state,&data,&cfg,&ui,o.cx,o.cy).is_none());
        assert!(compute_layout_with_ui(&state,&data,&cfg,&ui).hit_bounds.contains(o.cx,o.cy));
    }

    fn open() -> IslandState {
        let mut state = IslandState::new(glint_core::ThemeKind::Dark, false, false);
        state.apply_motion_prefs(false, 260, 0, 60, 36.0);
        state.set_expanded(true);
        state
    }

    #[test]
    fn monitor_page_has_reference_insets_at_the_users_primary_size_only() {
        let r = RectDip::new(30.0, 2.0, 780.0, 310.0);
        let monitor = page_body(r, PageKind::Monitor);
        assert_eq!((monitor.x, monitor.y, monitor.w, monitor.h), (50.0, 46.0, 740.0, 250.0));
        assert_eq!(monitor.y-(r.y+36.0),8.0);
        let controls = page_body(r, PageKind::Controls);
        assert_eq!((controls.x, controls.y, controls.w, controls.h), (44.0, 44.0, 752.0, 254.0));
        let short = page_body(RectDip::new(0.0, 0.0, 480.0, 150.0), PageKind::Monitor);
        assert_eq!((short.w, short.h), (440.0, 96.0));
    }

    #[test]
    fn resize_grip_only_appears_when_unlocked_and_settled() {
        let state = open();
        let mut cfg = GlintConfig::default();
        cfg.lock_size = false;
        assert!(panel_resize_grip(&state, &cfg).is_some());
        cfg.lock_size = true;
        assert!(panel_resize_grip(&state, &cfg).is_none());
    }
    #[test]
    fn all_docks_keep_resize_sides_and_corners_separate_from_the_header() {
        let mut cfg=GlintConfig::default();cfg.lock_size=false;
        for dock in [ScreenEdge::Top,ScreenEdge::Bottom,ScreenEdge::Left,ScreenEdge::Right] {
            let mut state=open();state.set_edge_frame(dock,1920.0,1080.0);state.settle_geometry();
            let r=compute_layout(&state,0).island;let (f,_,_)=in_frame(r,dock,r.x,r.y);
            for (x,y,expected) in [(0.0,f.h/2.0,ResizeEdge::LEFT),(f.w,f.h/2.0,ResizeEdge::RIGHT),
                (f.w/2.0,f.h,ResizeEdge::BOTTOM),(5.0,f.h-5.0,ResizeEdge::BOTTOM_LEFT),(f.w-5.0,f.h-5.0,ResizeEdge::BOTTOM_RIGHT),
                (f.w/2.0,10.0,ResizeEdge::NONE)] {
                let p=from_frame(r,dock,RectDip::new(x,y,0.0,0.0));assert_eq!(panel_resize_edge(&state,&cfg,p.x,p.y),expected,"{dock:?}");
            }
            cfg.lock_size=true;let p=from_frame(r,dock,RectDip::new(0.0,f.h/2.0,0.0,0.0));
            assert_eq!(panel_resize_edge(&state,&cfg,p.x,p.y),ResizeEdge::NONE);cfg.lock_size=false;
        }
    }
    #[test]
    fn compact_endpoints_have_input_regions_and_off_really_removes_them() {
        let mut cfg=GlintConfig::default();let data=AppSnapshot::default();
        let mut state=open();state.set_expanded(false);state.apply_compact_style(glint_core::CompactStyle::Notch,238.0);state.settle_geometry();
        let r=compute_layout(&state,0).island;let x=r.x-8.0;let y=r.y+r.h*0.5;
        assert_eq!(collapsed_resize_edge(&state,&cfg,x,y),ResizeEdge::LEFT);
        assert!(input_regions(&state,&data,&cfg).iter().any(|region|region.contains(x,y)));
        assert_eq!(collapsed_resize_edge(&state,&cfg,r.x+r.w*0.5,y),ResizeEdge::NONE);
        cfg.double_click_grip=2;assert_eq!(collapsed_resize_edge(&state,&cfg,x,y),ResizeEdge::NONE);
        assert!(!input_regions(&state,&data,&cfg).iter().any(|region|region.contains(x,y)));
    }

    #[test]
    fn compact_width_obeys_switches_without_using_live_values() {
        let mut cfg = GlintConfig::default();
        cfg.set_compact_part(glint_core::CompactPart::Monitor,true);
        let mut data = AppSnapshot::default();
        let original = compact_width_hint(&data, &cfg);
        data.monitor.cpu_percent = 99.0;
        data.monitor.net_down_kbps = 9828.0;
        assert_eq!(compact_width_hint(&data, &cfg), original);
        let cpu_width=crate::compact_monitor::views(&data.monitor,&cfg).into_iter()
            .find(|v|v.item==glint_core::CompactMonitorItem::Cpu).unwrap().width;
        cfg.compact_show_cpu = false;
        assert_eq!(
            compact_width_hint(&data, &cfg),
            (original - cpu_width - 6.0).max(72.0)
        );
        cfg.compact_auto_width = false;
        cfg.collapsed_width_dip = 400.0;
        assert_eq!(compact_width_hint(&data, &cfg), 400.0);
    }

    #[test]
    fn transfer_and_music_visibility_are_independent() {
        let mut cfg = GlintConfig::default();
        cfg.compact_show_transfer=false;
        let mut data = AppSnapshot::default();
        let original = compact_width_hint(&data, &cfg);
        data.hub.transfer_progress = Some(0.4);
        assert_eq!(compact_width_hint(&data, &cfg), original);
        cfg.compact_show_transfer = true;
        assert_eq!(compact_width_hint(&data, &cfg), 300.0);
        cfg.compact_show_transfer = false;
        data.audio.has_session = true;
        data.audio.playing = true;
        data.audio.title = "Demo track".into();
        assert!(compact_width_hint(&data, &cfg) > original);
        cfg.compact_show_music = false;
        assert_eq!(compact_width_hint(&data, &cfg), original);
        assert!(!cfg.music_page_enabled);
    }

    #[test]
    fn toolbar_selection_and_settings_have_distinct_hit_regions() {
        let state = open();
        let cfg = GlintConfig::default();
        let data = AppSnapshot::default();
        let ui = UiViewState::default();
        let layout = compute_layout(&state, 0);
        for (i, &page) in state.visible_pages().iter().enumerate() {
            let x = layout.switch_box.x
                + 2.0
                + i as f32 * (layout.tab_w + layout.tab_gap)
                + layout.tab_w * 0.5;
            assert_eq!(
                hit_test_click(&state, &data, &cfg, &ui, x, layout.switch_box.y + 15.0).0,
                UiAction::SwitchPage(page)
            );
        }
        let b = layout.settings_btn;
        assert_eq!(
            hit_test_click(&state, &data, &cfg, &ui, b.x + b.w * 0.5, b.y + b.h * 0.5).0,
            UiAction::OpenSettings
        );
        assert!(!hit_test_point(&state, &data, &cfg, -10.0, -10.0));
        assert!(hit_test_point(
            &state,
            &data,
            &cfg,
            layout.island.x + 20.0,
            layout.island.y + 100.0
        ));
    }

    #[test]
    fn morph_keeps_page_layout_stable_and_does_not_activate_hidden_controls() {
        let mut state = IslandState::new(glint_core::ThemeKind::Dark, false, false);
        let cfg = GlintConfig::default();
        let data = AppSnapshot::default();
        let ui = UiViewState::default();
        let before = settled_page_body(&state, PageKind::Controls);
        state.set_expanded(true);
        state.tick(0.032);
        let after = settled_page_body(&state, PageKind::Controls);
        assert_eq!(
            (before.x, before.y, before.w, before.h),
            (after.x, after.y, after.w, after.h)
        );
        let live = compute_layout(&state, 0).body;
        assert!(matches!(
            hit_test_click(&state, &data, &cfg, &ui, live.x + 10.0, live.y + 15.0).0,
            UiAction::RippleOnly { .. }
        ));
    }
}

#[cfg(test)]
mod usage_refresh_icon_tests {
    use super::*;
    #[test]
    fn refresh_rotation_keeps_its_center_fixed_under_dpi_transform() {
        use windows::Foundation::Numerics::Matrix3x2;
        let old=Matrix3x2{M11:1.5,M12:0.0,M21:0.0,M22:1.5,M31:7.0,M32:11.0};
        let (cx,cy)=(50.0,20.0);
        let next=refresh_rotation(old,cx,cy,std::f32::consts::FRAC_PI_2);
        assert!((cx*next.M11+cy*next.M21+next.M31-(cx*1.5+7.0)).abs()<1e-4);
        assert!((cx*next.M12+cy*next.M22+next.M32-(cy*1.5+11.0)).abs()<1e-4);
        assert!((next.M12-1.5).abs()<1e-4);
    }
    #[test]
    fn fluid_frames_only_follow_visible_live_states() {
        let mut cfg=GlintConfig::default();cfg.agent_show_orbs=false;
        let mut state=IslandState::new(glint_core::ThemeKind::Dark,false,false);
        let mut data=AppSnapshot::default();let mut ui=UiViewState::default();
        data.agents.sessions.push(glint_core::AgentSession{phase:glint_core::AgentPhase::Thinking,
            key:"test".into(),provider:glint_core::AgentProvider::Codex,..Default::default()});
        assert!(!fluid_motion_visible(&state,&data,&cfg,&ui));
        state.switch_page(PageKind::Agents,false);state.set_expanded(true);
        for _ in 0..80 {state.tick(0.016);}
        assert!(fluid_motion_visible(&state,&data,&cfg,&ui));
        ui.agent_filter=crate::AgentFilter::Ended;
        assert!(!fluid_motion_visible(&state,&data,&cfg,&ui));
        ui.agent_filter=crate::AgentFilter::All;ui.agent_hidden_sources.insert(glint_core::AgentProvider::Codex);
        assert!(!fluid_motion_visible(&state,&data,&cfg,&ui));
        ui.agent_hidden_sources.clear();state.animations_enabled=false;
        assert!(!fluid_motion_visible(&state,&data,&cfg,&ui));state.animations_enabled=true;
        data.agents.sessions[0].phase=glint_core::AgentPhase::Done;
        assert!(fluid_motion_visible(&state,&data,&cfg,&ui));
        state.switch_page(PageKind::Monitor,false);
        data.hub.active_transfer=Some(glint_core::ActiveTransferSnapshot{phase:glint_core::TransferPhase::Running,
            fraction:0.32,..Default::default()});
        assert!(!fluid_motion_visible(&state,&data,&cfg,&ui));
        state.switch_page(PageKind::Hub,false);
        assert!(fluid_motion_visible(&state,&data,&cfg,&ui));
        data.hub.active_transfer.as_mut().unwrap().phase=glint_core::TransferPhase::Failed;
        assert!(!fluid_motion_visible(&state,&data,&cfg,&ui));
        state.set_expanded(false);cfg.compact_show_transfer=false;
        data.hub.active_transfer.as_mut().unwrap().phase=glint_core::TransferPhase::Running;
        assert!(!fluid_motion_visible(&state,&data,&cfg,&ui));
    }

    #[test]
    fn incoming_offer_drives_waiting_fluid_without_accepting_or_fake_progress() {
        let cfg=GlintConfig::default();let state=IslandState::new(glint_core::ThemeKind::Dark,false,false);
        let mut data=AppSnapshot::default();
        data.hub.incoming_offer=Some(glint_core::IncomingTransferOffer{
            peer_fingerprint:"offer".into(),peer_alias:"Phone".into(),mobile:true,summary:"file".into(),
            is_text:false,file_count:1,total_bytes:1024,
        });
        let tr=visible_transfer(&state,&data,&cfg).unwrap();
        assert_eq!(tr.phase,glint_core::TransferPhase::Waiting);assert_eq!(tr.fraction,0.0);assert!(tr.incoming);
        assert!(data.hub.active_transfer.is_none());assert!(data.hub.transfer_progress.is_none());
    }

}
