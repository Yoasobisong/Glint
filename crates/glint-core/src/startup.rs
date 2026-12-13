//! BrimDeck DotMotion boot: one 16-DIP dot, fade-in, two equal jumps, then swell.
use crate::physics::soft_out;
pub const DOT_SIZE:f32=16.0;
pub const HEADROOM:f32=15.6;
pub const BOOT_SECONDS:f32=1.155;
#[derive(Debug,Clone,Copy)]
pub struct DotPose {pub lift:f32,pub scale_x:f32,pub scale_y:f32,pub opacity:f32}
impl Default for DotPose {fn default()->Self{Self{lift:0.0,scale_x:1.0,scale_y:1.0,opacity:1.0}}}
fn squash(u:f32,depth:f32)->DotPose{let height=1.0-depth*(std::f32::consts::PI*u.clamp(0.0,1.0)).sin();DotPose{scale_x:1.0/height.sqrt(),scale_y:height,..Default::default()}}
fn flight(u:f32)->DotPose{let lift=14.0*(std::f32::consts::PI*u.clamp(0.0,1.0)).sin();let stretch=1.0+0.1*(std::f32::consts::PI*u).cos().abs()*(lift/3.0).min(1.0);DotPose{lift,scale_x:1.0/stretch.sqrt(),scale_y:stretch,..Default::default()}}
pub fn dot_pose(seconds:f32)->DotPose {
    let mut t=seconds.max(0.0);
    if t<0.260{let u=t/0.260;let scale=0.72+0.28*soft_out(u);return DotPose{scale_x:scale,scale_y:scale,opacity:u*u*(3.0-2.0*u),..Default::default()};}
    t-=0.260;
    if t<0.060{return squash(t/0.060,0.14);}t-=0.060;
    if t<0.360{return flight(t/0.360);}t-=0.360;
    if t<0.060{return squash(t/0.060,0.22);}t-=0.060;
    if t<0.360{return flight(t/0.360);}t-=0.360;
    if t<0.055{return squash(t/0.055,0.18);}
    DotPose::default()
}
#[derive(Debug,Clone,Copy)]
pub struct StartupFrame {pub dot:Option<DotPose>,pub swell:f32,pub content:f32,pub opacity:f32,pub moving:bool}
pub fn frame(seconds:f32,duration:f32)->StartupFrame {
    if seconds<BOOT_SECONDS {let pose=dot_pose(seconds);return StartupFrame{dot:Some(pose),swell:0.0,content:0.0,opacity:pose.opacity,moving:true};}
    let u=((seconds-BOOT_SECONDS)/duration.max(0.001)).clamp(0.0,1.0);
    StartupFrame{dot:None,swell:soft_out(u),content:soft_out(((u-0.5)/0.5).clamp(0.0,1.0)),opacity:1.0,moving:u<1.0}
}
#[derive(Debug,Default)]
pub struct Startup {elapsed:Option<f32>,finished:bool}
impl Startup {
    pub fn active(&self)->bool{!self.finished}
    pub fn tick(&mut self,dt:f32,motion:bool,expanded:bool,hidden:bool,duration:f32)->StartupFrame {
        if !motion||expanded||hidden{self.finished=true;}
        if self.finished{return frame(BOOT_SECONDS+duration.max(0.001)+0.001,duration);}
        let elapsed=self.elapsed.get_or_insert(-1.0);
        if *elapsed<0.0{*elapsed=0.0;}else{*elapsed+=dt.clamp(0.0,0.05);}
        let pose=frame(*elapsed,duration);self.finished=!pose.moving;pose
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn both_jumps_reach_fourteen_and_finish_at_rest(){for t in [0.500,0.920]{assert!((dot_pose(t).lift-14.0).abs()<0.001);}let p=dot_pose(BOOT_SECONDS);assert!(p.lift.abs()<0.001);assert!((p.scale_y-1.0).abs()<0.001);assert_eq!(frame(BOOT_SECONDS,0.2).content,0.0);assert!(!frame(BOOT_SECONDS+0.201,0.2).moving);}
    #[test]fn idle_wake_does_not_eat_the_boot_and_hide_never_replays(){let mut s=Startup::default();let p=s.tick(8.0,true,false,false,0.2);assert_eq!(p.opacity,0.0);assert!(s.active());s.tick(0.01,true,false,true,0.2);assert!(!s.active());assert!(!s.tick(0.01,true,false,false,0.2).moving);}
}
