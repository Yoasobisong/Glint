use crate::{IslandLayout,RectDip};
use glint_core::{ScreenEdge,startup::{StartupFrame,DOT_SIZE,HEADROOM}};
/// Keep the jumping dot separate from ordinary island state. Live audio/layout
/// updates cannot accidentally apply its squash to the whole compact row.
pub fn startup_layout(mut normal:IslandLayout,edge:ScreenEdge,frame:StartupFrame)->IslandLayout {
    if !frame.moving{return normal;}
    let target=normal.island;
    let (x,y)=match edge {
        ScreenEdge::Top=>(target.x+(target.w-DOT_SIZE)*0.5,(target.y+(target.h-DOT_SIZE).max(0.0)).max(HEADROOM)),
        ScreenEdge::Bottom=>(target.x+(target.w-DOT_SIZE)*0.5,target.y+(target.h-DOT_SIZE).max(0.0)),
        ScreenEdge::Left=>((target.x+(target.w-DOT_SIZE).max(0.0)).max(HEADROOM),target.y+(target.h-DOT_SIZE)*0.5),
        ScreenEdge::Right=>(target.x+target.w-(target.w-DOT_SIZE).max(HEADROOM)-DOT_SIZE,target.y+(target.h-DOT_SIZE)*0.5),
    };
    let mut dot=RectDip::new(x,y,DOT_SIZE,DOT_SIZE);
    if let Some(p)=frame.dot {
        dot.w*=p.scale_x;dot.h*=p.scale_y;dot.x+=(DOT_SIZE-dot.w)*0.5;dot.y+=DOT_SIZE-dot.h;
        match edge {ScreenEdge::Top|ScreenEdge::Bottom=>dot.y-=p.lift,ScreenEdge::Left=>dot.x-=p.lift,ScreenEdge::Right=>dot.x+=p.lift}
        normal.island=dot;normal.radius_top=dot.w.min(dot.h)*0.5;normal.radius_bot=normal.radius_top;normal.shoulder=0.0;
    }else {
        let mix=|a:f32,b:f32|a+(b-a)*frame.swell;
        normal.island=RectDip::new(mix(x,target.x),mix(y,target.y),mix(DOT_SIZE,target.w),mix(DOT_SIZE,target.h));
        normal.radius_top=mix(8.0,normal.radius_top);normal.radius_bot=mix(8.0,normal.radius_bot);normal.shoulder*=frame.swell;
    }
    normal.hit_bounds=normal.island;normal
}

#[cfg(test)]mod tests {
    use super::*;
    #[test]fn boot_geometry_stays_in_canvas_and_finishes_at_the_ordinary_layout(){
        for edge in [ScreenEdge::Top,ScreenEdge::Bottom,ScreenEdge::Left,ScreenEdge::Right]{
            let mut state=glint_core::IslandState::new(glint_core::ThemeKind::Dark,false,false);state.set_edge_frame(edge,1920.0,1080.0);
            let normal=crate::compute_layout(&state,0);
            for time in [0.0,0.26,0.35,0.5,0.72,0.92,1.155,1.25,1.355]{
                let frame=glint_core::startup::frame(time,0.2);let layout=startup_layout(normal,edge,frame);
                assert!(layout.island.x>=0.0&&layout.island.y>=0.0,"{edge:?} {time}: {:?}",layout.island);
                assert!(layout.island.x+layout.island.w<=state.canvas_width_dip&&layout.island.y+layout.island.h<=state.canvas_height_dip,"{edge:?} {time}: {:?} / {}x{}",layout.island,state.canvas_width_dip,state.canvas_height_dip);
            }
            let final_layout=startup_layout(normal,edge,glint_core::startup::frame(1.356,0.2));
            assert_eq!((final_layout.island.x,final_layout.island.y,final_layout.island.w,final_layout.island.h),(normal.island.x,normal.island.y,normal.island.w,normal.island.h));
        }
    }
}
