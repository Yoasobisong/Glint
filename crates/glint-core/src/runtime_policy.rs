//! Deterministic policy shared by the native host and fixture-only tests.
use crate::{GlintConfig, ScreenEdge};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RectI { pub left:i32, pub top:i32, pub right:i32, pub bottom:i32 }
impl RectI {
    pub fn width(self)->i32 {(self.right-self.left).max(1)}
    pub fn height(self)->i32 {(self.bottom-self.top).max(1)}
    pub fn overlaps(self, other:Self)->bool {
        self.left<other.right && self.right>other.left && self.top<other.bottom && self.bottom>other.top
    }
}

/// Native hit testing uses the same DIP shapes as the UI, not the enclosing HWND box.
/// In particular the transparent gaps between collapsed Agent circles stay clickable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputRegion {
    Rect { x:f32,y:f32,w:f32,h:f32 },
    Rounded { x:f32,y:f32,w:f32,h:f32,top:f32,bottom:f32 },
    Circle { x:f32,y:f32,r:f32 },
    Ellipse { x:f32,y:f32,rx:f32,ry:f32 },
}
impl InputRegion {
    pub fn contains(self,px:f32,py:f32)->bool {
        match self {
            Self::Circle{x,y,r} => (px-x).powi(2)+(py-y).powi(2)<=r*r,
            Self::Ellipse{x,y,rx,ry} => rx>0.0&&ry>0.0&&((px-x)/rx).powi(2)+((py-y)/ry).powi(2)<=1.0,
            Self::Rect{x,y,w,h} => px>=x&&px<=x+w&&py>=y&&py<=y+h,
            Self::Rounded{x,y,w,h,top,bottom} => {
                if px<x||px>x+w||py<y||py>y+h{return false;}
                let r=if py<y+h*0.5{top}else{bottom}.max(0.0).min(w*0.5).min(h*0.5);
                let cx=if px<x+r{x+r}else if px>x+w-r{x+w-r}else{return true;};
                let cy=if py<y+r{y+r}else if py>y+h-r{y+h-r}else{return true;};
                (px-cx).powi(2)+(py-cy).powi(2)<=r*r
            }
        }
    }
}

/// The canvas may extend offscreen. Only the visible island is fitted, and fitting never
/// writes the user's stored offset or scale back into their settings.
#[allow(clippy::too_many_arguments)]
pub fn place_canvas(screen:RectI,work:RectI,edge:ScreenEdge,taskbar:bool,system_scale:f32,
    content_scale:f32,canvas:(f32,f32),surface:(f32,f32,f32,f32),offset:f32,distance:f32)->(i32,i32) {
    let s=content_scale.max(0.5);let dpi=system_scale.max(0.5);
    let (l,t,w,h)=surface;
    let left=(l*s).floor() as i32;let top=(t*s).floor() as i32;
    let right=((l+w)*s).ceil() as i32;let bottom=((t+h)*s).ceil() as i32;
    let saved=(offset*dpi).round() as i32;let gap=(distance*dpi).round() as i32;
    let across=matches!(edge,ScreenEdge::Left|ScreenEdge::Right);
    let line=match edge {
        ScreenEdge::Top=>if taskbar{work.top}else{screen.top},
        ScreenEdge::Bottom=>if taskbar{work.bottom}else{screen.bottom},
        ScreenEdge::Left=>if taskbar{work.left}else{screen.left},
        ScreenEdge::Right=>if taskbar{work.right}else{screen.right},
    };
    let fit=|v:i32,lo:i32,hi:i32| if hi>=lo {v.clamp(lo,hi)}else{lo};
    if across {
        let along=screen.top+(screen.height()-(canvas.1*s).round() as i32)/2+saved;
        let y=fit(along,screen.top-top,screen.bottom-bottom);
        let x=if edge==ScreenEdge::Left {line+gap-left}else{line-gap-right};
        (fit(x,screen.left-left,screen.right-right),y)
    }else {
        let along=screen.left+(screen.width()-(canvas.0*s).round() as i32)/2+saved;
        let x=fit(along,screen.left-left,screen.right-right);
        let y=if edge==ScreenEdge::Top {line+gap-top}else{line-gap-bottom};
        (x,fit(y,screen.top-top,screen.bottom-bottom))
    }
}

#[derive(Debug,Clone,Copy,PartialEq,Eq,Default)]
pub enum WindowContext { #[default] Desktop, Maximized, Borderless, Exclusive, Occupied }
pub fn classify_window(covers:bool,caption:bool,maximized:bool,exclusive:bool)->WindowContext {
    if exclusive {WindowContext::Exclusive}
    else if covers && !caption {WindowContext::Borderless}
    else if maximized {WindowContext::Maximized}
    else {WindowContext::Desktop}
}
pub fn window_behavior(cfg:&GlintConfig,context:WindowContext,name:&str,path:&str)->u8 {
    let own=cfg.basic.fullscreen_rules.iter().find(|r|r.matches(name,path));
    match context {
        WindowContext::Maximized=>own.and_then(|r|r.maximized).unwrap_or(cfg.on_maximized),
        WindowContext::Borderless=>own.and_then(|r|r.borderless).unwrap_or(cfg.on_borderless_fs),
        WindowContext::Exclusive=>own.and_then(|r|r.exclusive).unwrap_or(cfg.on_exclusive_fs),
        WindowContext::Occupied=>cfg.on_overlap,WindowContext::Desktop=>0,
    }.min(2)
}

/// Millisecond clock supplied by the caller, so no sleeps or native desktop are needed in tests.
#[derive(Debug,Default)]
pub struct IdleMemoryPlan { idle_since:Option<u64>, last_trim:Option<u64> }
impl IdleMemoryPlan {
    pub fn step(&mut self,now:u64,active:bool,mode:u8)->bool {
        if active {self.idle_since=None;self.last_trim=None;return false;}
        let idle=*self.idle_since.get_or_insert(now);
        let (delay,interval)=match mode {0=>(45_000,120_000),1=>(180_000,300_000),_=>return false};
        if now.saturating_sub(idle)<delay || self.last_trim.is_some_and(|last|now.saturating_sub(last)<interval) {return false;}
        self.last_trim=Some(now);true
    }
}

#[cfg(test)] mod tests {
    use super::*;
    fn screen()->RectI {RectI {left:0,top:0,right:1920,bottom:1080}}
    #[test] fn top_taskbar_anchor_leaves_the_surface_reachable() {
        let work=RectI {top:48,..screen()};
        let args=((1280.0,440.0),(542.0,2.0,196.0,32.0));
        let p=place_canvas(screen(),work,ScreenEdge::Top,true,1.0,1.0,args.0,args.1,0.0,5.0);
        assert_eq!(p.1+2,53); // Work-area edge + the stored 5 DIP, not hidden below Explorer.
        let p=place_canvas(screen(),work,ScreenEdge::Top,false,1.0,1.0,args.0,args.1,0.0,0.0);
        assert_eq!(p.1+2,0); // Screen-edge mode deliberately overlaps the taskbar; z-order repairs it.
    }
    #[test] fn offsets_are_not_multiplied_by_user_scale_or_clamped_in_storage() {
        let p=place_canvas(screen(),screen(),ScreenEdge::Top,false,1.5,3.0,(1280.0,440.0),(600.0,0.0,80.0,32.0),10.0,0.0);
        assert_eq!(p.0+600*3,855); // 960 - 120 + 15, not +30.
        let q=place_canvas(screen(),screen(),ScreenEdge::Top,false,1.0,1.0,(1280.0,440.0),(520.0,0.0,240.0,32.0),4000.0,0.0);
        assert_eq!(q.0+520+240,1920);
    }
    #[test] fn all_edges_keep_visible_surface_inside_the_monitor() {
        for edge in [ScreenEdge::Top,ScreenEdge::Bottom,ScreenEdge::Left,ScreenEdge::Right] {
            let (x,y)=place_canvas(screen(),screen(),edge,false,1.0,1.0,(1280.0,440.0),(520.0,100.0,240.0,200.0),0.0,4.0);
            assert!(x+520>=0 && x+760<=1920 && y+100>=0 && y+300<=1080);
        }
    }
    #[test] fn memory_modes_match_reference_idle_and_repeat_times() {
        for (mode,delay,interval) in [(0,45_000,120_000),(1,180_000,300_000)] {
            let mut plan=IdleMemoryPlan::default();assert!(!plan.step(0,false,mode));
            assert!(!plan.step(delay-1,false,mode));assert!(plan.step(delay,false,mode));
            assert!(!plan.step(delay+interval-1,false,mode));assert!(plan.step(delay+interval,false,mode));
            assert!(!plan.step(delay+interval+1,true,mode));
        }
        let mut plan=IdleMemoryPlan::default();assert!(!plan.step(0,false,2));assert!(!plan.step(999_999,false,2));
    }
    #[test] fn app_rule_overrides_only_its_configured_context() {
        let mut c=GlintConfig::default();c.basic.fullscreen_rules.push(crate::AppRule{name:"game".into(),borderless:Some(0),..Default::default()});
        assert_eq!(window_behavior(&c,WindowContext::Borderless,"GAME.exe",""),0);
        assert_eq!(window_behavior(&c,WindowContext::Maximized,"GAME.exe",""),1);
        assert_eq!(classify_window(true,false,true,false),WindowContext::Borderless);
    }
    #[test] fn exact_shapes_do_not_capture_transparent_corners_or_circle_gaps() {
        let regions=[InputRegion::Rounded{x:0.0,y:0.0,w:100.0,h:32.0,top:16.0,bottom:16.0},
            InputRegion::Circle{x:125.0,y:16.0,r:16.5},InputRegion::Circle{x:166.0,y:16.0,r:16.5}];
        assert!(!regions.iter().any(|r|r.contains(0.0,0.0)));
        assert!(!regions.iter().any(|r|r.contains(145.5,16.0)));
        assert!(regions.iter().any(|r|r.contains(125.0,16.0)));
        assert!(regions.iter().any(|r|r.contains(50.0,0.0)));
    }
    #[test] fn stretched_bubble_input_matches_ellipse_not_its_bounding_box() {
        let r=InputRegion::Ellipse{x:100.0,y:40.0,rx:30.0,ry:15.0};
        assert!(r.contains(100.0,40.0)&&r.contains(129.0,40.0)&&r.contains(100.0,54.0));
        assert!(!r.contains(129.0,54.0)&&!r.contains(100.0,56.0));
        assert!(!InputRegion::Ellipse{x:0.0,y:0.0,rx:0.0,ry:15.0}.contains(0.0,0.0));
    }
}
