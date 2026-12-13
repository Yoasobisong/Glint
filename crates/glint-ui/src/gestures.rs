//! Pointer gestures use physical screen coordinates: cropping/moving the HWND must not
//! feed back into the next delta. Geometry stays in unscaled DIPs, like BrimDeck.
use glint_core::{CollapsedPref, CompactStyle, PageKind, ScreenEdge, runtime_policy::RectI};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResizeEdge(u8);
impl ResizeEdge {
    pub const NONE: Self = Self(0);
    pub const LEFT: Self = Self(1);
    pub const RIGHT: Self = Self(2);
    pub const BOTTOM: Self = Self(4);
    pub const BOTTOM_LEFT: Self = Self(5);
    pub const BOTTOM_RIGHT: Self = Self(6);
    pub fn has(self, edge: Self) -> bool { self.0 & edge.0 != 0 }
    pub fn direction(self, dock: ScreenEdge) -> (f32, f32) {
        let x = if self.has(Self::LEFT) { -1.0 } else if self.has(Self::RIGHT) { 1.0 } else { 0.0 };
        let y = if self.has(Self::BOTTOM) { 1.0 } else { 0.0 };
        match dock { ScreenEdge::Bottom => (x,-y), ScreenEdge::Left => (y,x),
            ScreenEdge::Right => (-y,x), ScreenEdge::Top => (x,y) }
    }
}
pub fn frame_delta(dock: ScreenEdge, dx: f32, dy: f32) -> (f32, f32) {
    match dock { ScreenEdge::Bottom => (dx,-dy), ScreenEdge::Left => (dy,dx),
        ScreenEdge::Right => (dy,-dx), ScreenEdge::Top => (dx,dy) }
}

#[derive(Debug, Clone, Copy)]
pub struct PanelResize {
    pub page: PageKind,
    pub edge: ResizeEdge,
    pub dock: ScreenEdge,
    pub pixels_per_dip: f32,
    pub start_x: f32,
    pub start_y: f32,
    pub original_width: f32,
    pub original_height: f32,
}
impl PanelResize {
    pub fn size_at(self, x: f32, y: f32) -> (f32, f32) {
        let (dx,dy)=frame_delta(self.dock,(x-self.start_x)/self.pixels_per_dip.max(0.5),
            (y-self.start_y)/self.pixels_per_dip.max(0.5));
        let across=matches!(self.dock,ScreenEdge::Left|ScreenEdge::Right);
        let (along,away)=if across {(self.original_height,self.original_width)}else{(self.original_width,self.original_height)};
        let along=along+if self.edge.has(ResizeEdge::RIGHT){2.0*dx}else if self.edge.has(ResizeEdge::LEFT){-2.0*dx}else{0.0};
        let away=away+if self.edge.has(ResizeEdge::BOTTOM){dy}else{0.0};
        self.page.fit_expanded_size(if across{away}else{along},if across{along}else{away})
    }
}

#[derive(Debug, Clone, Copy)]
pub enum CollapsedDragKind { Resize(ResizeEdge), Move }
#[derive(Debug, Clone)]
pub struct CollapsedDrag {
    pub kind: CollapsedDragKind,
    pub original: CollapsedPref,
    pub start: (f32,f32),
    pub surface: RectI,
    pub screen: RectI,
    pub work: RectI,
    pub system_scale: f32,
    pub content_scale: f32,
    pub visible_length: f32,
    pub changed: bool,
}
impl CollapsedDrag {
    pub fn pref_at(&mut self,x:f32,y:f32)->CollapsedPref {
        let mut p=self.original.clone();
        let sx=self.system_scale.max(0.5);let scale=self.content_scale.max(0.5);
        match self.kind {
            CollapsedDragKind::Resize(edge)=>{
                let (dx,_)=frame_delta(p.edge,(x-self.start.0)/scale,(y-self.start.1)/scale);
                let span=if matches!(p.edge,ScreenEdge::Left|ScreenEdge::Right){self.screen.height()}else{self.screen.width()} as f32/scale;
                let (min,max,_,_,_,_)=p.limits();
                let width=(self.visible_length+if edge.has(ResizeEdge::LEFT){-2.0*dx}else{2.0*dx}).round().clamp(min,max.min(span).max(min));
                self.changed|=(width-self.visible_length).abs()>=0.5;
                if self.changed {p.width=width;p.auto_width=false;}
            },
            CollapsedDragKind::Move=>{
                // BrimDeck's lift threshold is four device pixels, not four scaled DIPs.
                if !self.changed&&(x-self.start.0).abs()<4.0&&(y-self.start.1).abs()<4.0{return p;}
                self.changed=true;
                if p.style==CompactStyle::Capsule {
                    let center=(self.surface.left+self.surface.right) as f32*0.5+x-self.start.0;
                    let half=self.surface.width() as f32*0.5;
                    let center=center.clamp(self.screen.left as f32+half,self.screen.right as f32-half);
                    p.offset=(center-(self.screen.left+self.screen.right) as f32*0.5)/sx;
                    let anchor=if p.anchor==glint_core::EdgeAnchor::Taskbar{self.work.top}else{self.screen.top};
                    p.top=((self.surface.top as f32+y-self.start.1-anchor as f32)/sx)
                        .clamp(0.0,((self.screen.bottom-anchor-self.surface.height()) as f32/sx).max(0.0)).min(4000.0);
                }else{
                    let bounds=if p.anchor==glint_core::EdgeAnchor::Taskbar{self.work}else{self.screen};
                    p.edge=nearest_edge(bounds,x,y,p.edge);
                    let across=matches!(p.edge,ScreenEdge::Left|ScreenEdge::Right);
                    let (lo,hi,point)=if across{(self.screen.top,self.screen.bottom,y)}else{(self.screen.left,self.screen.right,x)};
                    let half=(self.visible_length*scale).min((hi-lo) as f32)*0.5;
                    // Keep the grab offset while moving along the same edge, so pressing
                    // an end does not snap the island's centre under the pointer.
                    let grab=if p.edge==self.original.edge {
                        if across{self.start.1-(self.surface.top+self.surface.bottom) as f32*0.5}
                        else{self.start.0-(self.surface.left+self.surface.right) as f32*0.5}
                    }else{0.0};
                    let center=(point-grab).clamp(lo as f32+half,hi as f32-half);
                    p.offset=(center-(lo+hi) as f32*0.5)/sx;
                }
            }
        }
        p.normalize();p
    }
}
fn nearest_edge(r:RectI,x:f32,y:f32,current:ScreenEdge)->ScreenEdge {
    let distance=|e|match e{ScreenEdge::Top=>(y-r.top as f32).abs(),ScreenEdge::Bottom=>(y-r.bottom as f32).abs(),
        ScreenEdge::Left=>(x-r.left as f32).abs(),ScreenEdge::Right=>(x-r.right as f32).abs()};
    [current,ScreenEdge::Top,ScreenEdge::Bottom,ScreenEdge::Left,ScreenEdge::Right].into_iter()
        .min_by(|a,b|distance(*a).total_cmp(&distance(*b))).unwrap_or(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn panel(edge:ResizeEdge,dock:ScreenEdge)->PanelResize {PanelResize{page:PageKind::Controls,edge,dock,pixels_per_dip:2.0,
        start_x:900.0,start_y:300.0,original_width:800.0,original_height:300.0}}
    #[test] fn each_edge_changes_only_its_dimension_and_honors_dpi() {
        assert_eq!(panel(ResizeEdge::RIGHT,ScreenEdge::Top).size_at(920.0,500.0),(820.0,300.0));
        assert_eq!(panel(ResizeEdge::LEFT,ScreenEdge::Top).size_at(880.0,500.0),(820.0,300.0));
        assert_eq!(panel(ResizeEdge::BOTTOM,ScreenEdge::Top).size_at(1500.0,320.0),(800.0,310.0));
        assert_eq!(panel(ResizeEdge::BOTTOM_RIGHT,ScreenEdge::Top).size_at(920.0,320.0),(820.0,310.0));
        assert_eq!(panel(ResizeEdge::BOTTOM,ScreenEdge::Bottom).size_at(900.0,280.0),(800.0,310.0));
        assert_eq!(panel(ResizeEdge::BOTTOM,ScreenEdge::Left).size_at(920.0,300.0),(810.0,300.0));
        assert_eq!(panel(ResizeEdge::RIGHT,ScreenEdge::Right).size_at(900.0,320.0),(800.0,320.0));
    }
    fn compact(kind:CollapsedDragKind)->CollapsedDrag {CollapsedDrag{kind,original:CollapsedPref::for_style(CompactStyle::Capsule),start:(1058.0,69.0),
        surface:RectI{left:862,top:53,right:1058,bottom:85},screen:RectI{left:0,top:0,right:1920,bottom:1080},work:RectI{left:0,top:48,right:1920,bottom:1080},
        system_scale:1.0,content_scale:1.0,visible_length:196.0,changed:false}}
    #[test] fn compact_resize_uses_initial_screen_point_and_preserves_other_fields() {
        let mut d=compact(CollapsedDragKind::Resize(ResizeEdge::RIGHT));
        assert_eq!(d.pref_at(1058.0,69.0),d.original);
        let p=d.pref_at(1068.0,69.0);assert_eq!(p.width,216.0);assert!(!p.auto_width);assert_eq!(p.top,5.0);assert_eq!(p.parts,d.original.parts);
        assert_eq!(d.pref_at(1088.0,69.0).width,256.0);
    }
    #[test] fn move_threshold_taskbar_distance_and_grab_offset_match_reference() {
        let mut d=compact(CollapsedDragKind::Move);assert_eq!(d.pref_at(1061.0,72.0),d.original);assert!(!d.changed);
        let p=d.pref_at(1068.0,79.0);assert_eq!(p.offset,10.0);assert_eq!(p.top,15.0);
        d.original=CollapsedPref::for_style(CompactStyle::Notch);
        let p=d.pref_at(1900.0,550.0);assert_eq!(p.edge,ScreenEdge::Right);assert_eq!(p.offset,10.0);
        let p=d.pref_at(900.0,1080.0);assert_eq!(p.edge,ScreenEdge::Bottom);
    }
    #[test] fn resize_limits_are_current_display_limits_not_saved_width() {
        let mut d=compact(CollapsedDragKind::Resize(ResizeEdge::LEFT));d.content_scale=2.0;d.screen.right=800;
        assert_eq!(d.pref_at(-5000.0,69.0).width,400.0);
        assert_eq!(d.pref_at(5000.0,69.0).width,48.0);
    }
}
