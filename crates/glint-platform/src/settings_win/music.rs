//! BrimDeck music settings, without any equalizer controls.
use super::*;
#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum Flag { CompactCover, InstrumentalTitle, LyricWidth, TitleWidth, TrackNotice,
    ExpandedCover, Lyrics, LyricCoverColor, Indicator, ConnectNotice, NeteaseFullControl }
#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum Choice { Text, Pause, Layout, Source, Ignore, Drag(u8) }
#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum Action { Toggle(Flag), Choose(Choice,usize), Offset(i32), RemoveIgnore(usize),
    BrowseIgnore, LyricsFolder, ClearLyricsFolder, RestartNetease }
fn action(a:Action)->SettingAction {SettingAction::Music(a)}
fn toggle<'a>(label:&'a str,on:bool,flag:Flag)->GroupRow<'a> {GroupRow::toggle(label,"",on,action(Action::Toggle(flag)))}
pub(super) fn choices(id:Choice,cfg:&GlintConfig,ui:&basics::UiState)->Vec<(String,SettingAction)> {
    let labels:Vec<String>=match id {
        Choice::Text=>["无","歌名","歌词"].into_iter().map(String::from).collect(),
        Choice::Pause=>["不隐藏","文字","封面","全部"].into_iter().map(String::from).collect(),
        Choice::Layout=>if cfg.music_show_cover{vec!["堆叠".into(),"分栏".into()]}else{vec!["居左".into(),"居中".into(),"分栏".into()]},
        Choice::Source=>std::iter::once("自动选择".into()).chain(ui.music_sources.iter().map(|s|s.name.clone())).collect(),
        Choice::Ignore=>ui.music_sources.iter().filter(|s|!cfg.music.ignores(&s.id)).map(|s|s.name.clone()).chain(std::iter::once("浏览应用程序…".into())).collect(),
        Choice::Drag(_)=>glint_core::music::GESTURES.iter().map(|s|s.to_string()).collect(),
    };
    labels.into_iter().enumerate().map(|(i,s)|(s,action(Action::Choose(id,i)))).collect()
}
fn label(id:Choice,cfg:&GlintConfig,ui:&basics::UiState)->String {
    let i=match id {Choice::Text=>cfg.music_compact_text as usize,Choice::Pause=>cfg.music_pause_hide as usize,
        Choice::Layout=>if cfg.music_show_cover{usize::from(cfg.music_layout_split)}else if cfg.music_layout_split{2}else{usize::from(cfg.music.centered)},
        Choice::Source=>return if cfg.music.preferred_source.is_empty(){"自动选择".into()}else{ui.music_sources.iter().find(|s|s.id==cfg.music.preferred_source).map(|s|s.name.clone()).unwrap_or_else(||"等待所选播放器".into())},
        Choice::Ignore=>return "添加应用…".into(),
        Choice::Drag(i)=>(match i{0=>cfg.drag_left_act,1=>cfg.drag_right_act,2=>cfg.drag_up_act,3=>cfg.drag_down_act,4=>cfg.music.swipe_left,_=>cfg.music.swipe_right}) as usize};
    choices(id,cfg,ui).get(i).map(|s|s.0.clone()).unwrap_or_default()
}
pub(super) fn chosen_choice_index(id:Choice,cfg:&GlintConfig,ui:&basics::UiState)->usize {
    let selected=label(id,cfg,ui);choices(id,cfg,ui).iter().position(|p|p.0==selected).unwrap_or(0)
}
fn choice<'a>(title:&'a str,value:&'a str,id:Choice)->GroupRow<'a>{GroupRow::choice(title,value,ChoiceId::Music(id),230.0)}
pub(super) fn render<Section,Group>(cfg:&GlintConfig,ui:&basics::UiState,tab:usize,y:&mut f32,hits:&mut Vec<HitZone>,sliders:&mut Vec<SliderHit>,section:Section,group:Group)
where Section:Fn(&mut f32,&str),Group:Fn(&mut f32,&mut Vec<HitZone>,&mut Vec<SliderHit>,&[GroupRow<'_>]) {
    if tab==17 {
        section(y,"鼠标拖动");
        for (i,title) in ["向左拖动","向右拖动","向上拖动","向下拖动"].into_iter().enumerate(){
            let value=label(Choice::Drag(i as u8),cfg,ui);group(y,hits,sliders,&[choice(title,&value,Choice::Drag(i as u8))]);*y-=28.0;
        }*y+=28.0;section(y,"触控板");
        for (i,title) in ["双指左滑","双指右滑"].into_iter().enumerate(){let value=label(Choice::Drag(i as u8+4),cfg,ui);group(y,hits,sliders,&[choice(title,&value,Choice::Drag(i as u8+4))]);*y-=28.0;}*y+=28.0;return;
    }
    if tab==16 {
        section(y,"播放来源");let source=label(Choice::Source,cfg,ui);
        group(y,hits,sliders,&[choice("显示的播放器",&source,Choice::Source).help("自动选择正在播放的音乐；固定来源后，不会因另一个播放器开始播放而自动切换。"),choice("忽略的应用","添加应用…",Choice::Ignore)]);
        for (i,name) in cfg.music.ignored_apps.iter().enumerate(){group(y,hits,sliders,&[GroupRow::button(name,"","移除",action(Action::RemoveIgnore(i)),false)]);*y-=28.0;}*y+=28.0;
        section(y,"网易云音乐");group(y,hits,sliders,&[
            GroupRow::value("系统媒体控制","在网易云音乐“设置 › 系统”中打开“开启 SMTC”"),
            toggle("启用网易云完整控制",cfg.music.netease_full_control,Flag::NeteaseFullControl)
                .help("通过本地调试端口（127.0.0.1:19222）同步真实播放进度、倍速、拖拽定位和播放模式；无需修改网易云文件。"),
            GroupRow::button("以完整控制模式重启网易云","自动关闭并以调试端口重新启动网易云音乐","重启网易云",action(Action::RestartNetease),false),
        ]);
        section(y,"酷狗音乐");group(y,hits,sliders,&[GroupRow::value("系统媒体控制","勾选“支持系统播放控件，如锁屏界面”"),GroupRow::value("完整控制","此版本尚未接入，不会显示无效开关")]);
        section(y,"Apple Music");group(y,hits,sliders,&[GroupRow::value("播放控制","使用系统媒体控制；专用完整控制尚未接入")]);
        section(y,"QQ 音乐");group(y,hits,sliders,&[GroupRow::value("播放控制","无需任何设置，自动读取播放器自己的媒体接口").help("支持曲目信息、播放/暂停、上一首、下一首、播放进度与播放器提供的当前歌词；退出后自动断开。")]);return;
    }
    section(y,"通用");group(y,hits,sliders,&[GroupRow::toggle("显示独立音乐页","控制台音乐卡片不受此开关影响",cfg.music_page_enabled,SettingAction::ToggleMusicPage)]);
    section(y,"音乐页尺寸");let (width,height)=cfg.page_size_pref(PageKind::Music);let (minw,minh)=cfg.page_minimum(PageKind::Music);
    group(y,hits,sliders,&[basics::numeric("宽度",width,minw,1200.0,10.0,"DIP",basics::Number::PageWidth(PageKind::Music)),basics::numeric("高度",height,minh,400.0,10.0,"DIP",basics::Number::PageHeight(PageKind::Music))]);*y-=28.0;
    let selected=(0..3).find(|i|cfg.page_quick_size(PageKind::Music,*i)==(width,height)).unwrap_or(usize::MAX);
    group(y,hits,sliders,&[GroupRow::segments("快捷尺寸","",&[("紧凑",SettingAction::Basic(basics::Action::QuickSize(PageKind::Music,0))),("标准",SettingAction::Basic(basics::Action::QuickSize(PageKind::Music,1))),("宽敞",SettingAction::Basic(basics::Action::QuickSize(PageKind::Music,2)))],selected)]);
    render_compact(cfg,ui,y,hits,sliders,&section,&group);
    section(y,"展开时");let layout=label(Choice::Layout,cfg,ui);
    let mut expanded=vec![toggle("显示封面",cfg.music_show_cover,Flag::ExpandedCover),toggle("显示歌词",cfg.music.show_lyrics,Flag::Lyrics),
        GroupRow::colors("当前歌词颜色","",colors::ColorSource::Target(basics::ColorTarget::MusicLyric)).disclosure(SettingAction::Basic(basics::Action::UndoColor(basics::ColorTarget::MusicLyric))),
        toggle("歌词颜色跟随封面",cfg.music.lyric_cover_color,Flag::LyricCoverColor),
        GroupRow::slider("歌词偏移","正值更晚出现，负值更早；收起和展开共用",cfg.lyrics_offset_ms as f32,-2000.0,2000.0,50.0,"毫秒",SliderId::MusicOffset)];
    if cfg.music_show_cover||cfg.music.show_lyrics{expanded.push(choice("页面布局",&layout,Choice::Layout));}
    group(y,hits,sliders,&expanded);
    section(y,"歌词来源");group(y,hits,sliders,&[GroupRow::value("自动歌词","网易云按当前歌名、歌手和时长自动获取同步歌词；QQ 使用播放器接口"),GroupRow::button("本地 LRC 歌词目录",if cfg.music.lyrics_directory.is_empty(){"可选；无需设置即可自动获取网易云歌词"}else{&cfg.music.lyrics_directory},"选择目录…",action(Action::LyricsFolder),false).help("本地歌词优先：读取“歌手 - 歌名.lrc”或“歌名.lrc”；没有本地歌词时自动查询当前歌曲，不需要打开独立音乐页。"),GroupRow::button("清除本地歌词目录","","清除",action(Action::ClearLyricsFolder),false)]);
}
pub(super) fn render_compact<Section,Group>(cfg:&GlintConfig,ui:&basics::UiState,y:&mut f32,hits:&mut Vec<HitZone>,sliders:&mut Vec<SliderHit>,section:Section,group:Group)
where Section:Fn(&mut f32,&str),Group:Fn(&mut f32,&mut Vec<HitZone>,&mut Vec<SliderHit>,&[GroupRow<'_>]) {
    section(y,"收起时");let text=label(Choice::Text,cfg,ui);let pause=label(Choice::Pause,cfg,ui);
    group(y,hits,sliders,&[choice("中间文字",&text,Choice::Text)]);*y-=28.0;
    if cfg.music_compact_text==2 {group(y,hits,sliders,&[toggle("纯音乐时显示歌名",cfg.music_pure_show_title,Flag::InstrumentalTitle).help("无歌词时使用歌名作为回退；不会生成虚构歌词。"),toggle("歌词区域随歌词长度变化",cfg.music.lyric_auto_width,Flag::LyricWidth).help("需要为刘海或胶囊开启“自适应宽度”。")]);*y-=28.0;}
    if cfg.music_compact_text==1 {group(y,hits,sliders,&[toggle("歌名区域随歌名长度变化",cfg.music.title_auto_width,Flag::TitleWidth).help("需要为刘海或胶囊开启“自适应宽度”。")]);*y-=28.0;}
    group(y,hits,sliders,&[choice("暂停时隐藏",&pause,Choice::Pause),toggle("切歌时短暂显示歌名",cfg.music.track_notice,Flag::TrackNotice),toggle("显示封面",cfg.music.compact_cover,Flag::CompactCover),toggle("指示条显示播放进度",cfg.music.indicator_progress,Flag::Indicator)]);
}
pub(super) fn apply(st:&mut SettingsState,a:Action)->bool {
    match a {
        Action::Toggle(flag)=>{let c=&mut st.config;let v=match flag{
            Flag::CompactCover=>&mut c.music.compact_cover,Flag::InstrumentalTitle=>&mut c.music_pure_show_title,
            Flag::LyricWidth=>&mut c.music.lyric_auto_width,Flag::TitleWidth=>&mut c.music.title_auto_width,
            Flag::TrackNotice=>&mut c.music.track_notice,Flag::ExpandedCover=>&mut c.music_show_cover,
            Flag::Lyrics=>&mut c.music.show_lyrics,
            Flag::LyricCoverColor=>&mut c.music.lyric_cover_color,
            Flag::Indicator=>&mut c.music.indicator_progress,Flag::ConnectNotice=>&mut c.device_connect_notice,
            Flag::NeteaseFullControl=>&mut c.music.netease_full_control};*v=!*v;},
        Action::RestartNetease=>{
            st.config.music.netease_full_control = true;
            std::thread::spawn(|| { let _ = crate::audio::restart_netease_with_debug_port(); });
        },
        Action::Offset(v)=>st.config.lyrics_offset_ms=v.clamp(-2000,2000),
        Action::RemoveIgnore(i)=>{if i>=st.config.music.ignored_apps.len(){return false;}st.config.music.ignored_apps.remove(i);},
        Action::ClearLyricsFolder=>st.config.music.lyrics_directory.clear(),
        Action::BrowseIgnore=>{let Some(path)=crate::settings_files::choose_application(st.hwnd)else{return false;};
            if let Some(name)=path.file_name(){st.config.music.ignored_apps.push(name.to_string_lossy().into());}},
        Action::LyricsFolder=>{let Some(path)=choose_folder(st.hwnd)else{return false;};st.config.music.lyrics_directory=path.to_string_lossy().into();},
        Action::Choose(id,i)=>match id {
            Choice::Text=>st.config.music_compact_text=i.min(2) as u8,Choice::Pause=>st.config.music_pause_hide=i.min(3) as u8,
            Choice::Layout=>{let c=&mut st.config;if c.music_show_cover{c.music_layout_split=i==1;c.music.centered=false;}else{c.music_layout_split=i==2;c.music.centered=i==1;}},
            Choice::Source=>{st.config.music.preferred_source=if i==0{String::new()}else{let Some(source)=st.basic_ui.music_sources.get(i-1)else{return false;};source.id.clone()};},
            Choice::Ignore=>{let source=st.basic_ui.music_sources.iter().filter(|s|!st.config.music.ignores(&s.id)).nth(i).cloned();
                if let Some(s)=source{st.config.music.ignored_apps.push(s.id);}else{return apply(st,Action::BrowseIgnore);}},
            Choice::Drag(d)=>{let v=i.min(7) as u8;match d{0=>st.config.drag_left_act=v,1=>st.config.drag_right_act=v,2=>st.config.drag_up_act=v,3=>st.config.drag_down_act=v,4=>st.config.music.swipe_left=v,_=>st.config.music.swipe_right=v}},
        },
    }st.config.normalize_limits();true
}
fn choose_folder(owner:HWND)->Option<std::path::PathBuf> {
    use windows::Win32::System::Com::{CoCreateInstance,CLSCTX_INPROC_SERVER,CoTaskMemFree};
    use windows::Win32::UI::Shell::{FileOpenDialog,IFileOpenDialog,FOS_PICKFOLDERS,FOS_FORCEFILESYSTEM,SIGDN_FILESYSPATH};
    unsafe {let d:IFileOpenDialog=CoCreateInstance(&FileOpenDialog,None,CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(d.GetOptions().ok()?|FOS_PICKFOLDERS|FOS_FORCEFILESYSTEM).ok()?;d.Show(owner).ok()?;
        let result=d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;let path=result.to_string().ok();CoTaskMemFree(Some(result.0.cast()));path.map(std::path::PathBuf::from)}
}
#[cfg(test)]mod tests {
    use super::*;
    #[test]fn music_options_match_reference_and_contain_no_equalizer(){let c=GlintConfig::default();let ui=basics::UiState::default();assert_eq!(choices(Choice::Text,&c,&ui).len(),3);assert_eq!(choices(Choice::Pause,&c,&ui).len(),4);assert_eq!(choices(Choice::Drag(0),&c,&ui).len(),8);}
    #[test]fn source_and_ignore_menus_use_stable_session_ids(){let c=GlintConfig::default();let mut ui=basics::UiState::default();ui.music_sources=vec![glint_core::music::MediaSource{id:"Example.exe".into(),name:"Example".into(),playing:true}];assert_eq!(choices(Choice::Source,&c,&ui).len(),2);assert_eq!(choices(Choice::Ignore,&c,&ui).len(),2);}
}
