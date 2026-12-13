//! NetEase automatic synced lyrics, adapted from BrimDeck.Core LyricsService (Apache-2.0).
//! SMTC provides the track and clock, not lyrics. Lookup runs off the UI/audio sampling thread.
use super::SmtcInfo;
use glint_core::music::{LyricLine,parse_lrc};
use serde_json::Value;
use std::{collections::VecDeque,sync::{Arc,Mutex,mpsc,atomic::{AtomicBool,Ordering}},time::{Duration,Instant}};

const MAX_BYTES:usize=2*1024*1024;
#[derive(Debug,Clone,PartialEq,Eq)]
struct Track { source:String,title:String,artist:String,album:String,millis:u64 }
impl Track {
    fn of(s:&SmtcInfo)->Option<Self>{
        let source=s.source_aumid.to_ascii_lowercase();
        if !s.has_session||s.title.trim().is_empty()||s.artist.trim().is_empty()
            ||!(source.contains("cloudmusic")||source.contains("netease")||s.source_app.contains("网易云")){return None;}
        Some(Self{source,title:s.title.trim().chars().take(500).collect(),artist:s.artist.trim().chars().take(500).collect(),
            album:s.media.album.chars().take(500).collect(),millis:if s.media.duration_sec.is_finite(){(s.media.duration_sec.max(0.0)*1000.0) as u64}else{0}})
    }
}
type ResultSlot=Arc<Mutex<Option<(Track,Vec<LyricLine>,f64)>>>;
pub(super) struct LyricLookup {
    request:mpsc::SyncSender<Track>,result:ResultSlot,stop:Arc<AtomicBool>,
    wanted:Arc<Mutex<Option<Track>>>,last:Option<Track>,attempted:Instant,
}
impl LyricLookup {
    pub fn new()->Self{
        let (tx,rx)=mpsc::sync_channel::<Track>(1);let result:ResultSlot=Arc::new(Mutex::new(None));
        let stop=Arc::new(AtomicBool::new(false));let wanted=Arc::new(Mutex::new(None));
        let (slot,end,current)=(result.clone(),stop.clone(),wanted.clone());
        std::thread::spawn(move||{
            let mut cache:VecDeque<(Track,Vec<LyricLine>,f64)>=VecDeque::new();
            while !end.load(Ordering::Acquire){
                let mut track=match rx.recv_timeout(Duration::from_secs(1)){Ok(t)=>t,Err(mpsc::RecvTimeoutError::Timeout)=>continue,Err(_)=>break};
                while let Ok(t)=rx.try_recv(){track=t;}
                let valid=||!end.load(Ordering::Acquire)&&current.lock().is_ok_and(|g|g.as_ref()==Some(&track));
                if !valid(){continue;}
                let (lines,dur)=if let Some(i)=cache.iter().position(|(t,_,_)|*t==track){
                    let hit=cache.remove(i).unwrap();let out=(hit.1.clone(),hit.2);cache.push_back(hit);out
                }else{
                    let (lines,dur)=find(&track,&valid,get_json);
                    if !lines.is_empty(){cache.push_back((track.clone(),lines.clone(),dur));while cache.len()>80{cache.pop_front();}}
                    (lines,dur)
                };
                if valid(){if let Ok(mut g)=slot.lock(){*g=Some((track,lines,dur));}}
            }
        });
        Self{request:tx,result,stop,wanted,last:None,attempted:Instant::now()-Duration::from_secs(30)}
    }
    pub fn update(&mut self,s:&mut SmtcInfo,enabled:bool){
        let track=if enabled&&s.media.lyrics.is_empty(){Track::of(s)}else{None};
        if let Ok(mut wanted)=self.wanted.lock(){*wanted=track.clone();}
        let Some(track)=track else{self.last=None;return;};
        if let Ok(g)=self.result.lock(){if let Some((key,lines,dur))=g.as_ref(){if *key==track&&!lines.is_empty(){
            s.media.lyrics=lines.clone();
            if s.media.duration_sec<=0.0&&*dur>0.0{s.media.duration_sec=*dur;}
            return;
        }}}
        if self.last.as_ref()!=Some(&track)||self.attempted.elapsed()>=Duration::from_secs(30){
            if self.request.try_send(track.clone()).is_ok(){self.last=Some(track);self.attempted=Instant::now();}
        }
    }
}
impl Drop for LyricLookup{fn drop(&mut self){self.stop.store(true,Ordering::Release);}}

fn escape(text:&str)->String{
    let mut out=String::new();for b in text.bytes(){if b.is_ascii_alphanumeric()||b"-._~".contains(&b){out.push(b as char);}else{out.push_str(&format!("%{b:02X}"));}}out
}
fn normalize(text:&str)->String{text.chars().filter(|c|c.is_alphanumeric()).flat_map(char::to_lowercase).collect()}
fn matches(track:&Track,title:&str,artist:&str,seconds:f64)->bool{
    normalize(&track.title)==normalize(title)
        &&track.artist.split(['/', '、', ',', '，', '&', ';', '；']).filter(|a|!a.trim().is_empty())
            .all(|a|normalize(artist).contains(&normalize(a)))
        &&(track.millis==0||seconds.is_finite()&&(seconds-track.millis as f64/1000.0).abs()<=2.0)
}
fn text<'a>(v:&'a Value,key:&str)->&'a str{v.get(key).and_then(Value::as_str).unwrap_or("")}
fn get_json(url:&str)->Option<Value>{
    let headers=if url.starts_with("https://music.163.com/"){vec![("Referer","https://music.163.com/")]}else{vec![]};
    // Request one extra byte: an oversized response must not become a valid truncated JSON result.
    let r=crate::usage::http::http_request("GET",url,&headers,None,8000,false,MAX_BYTES+1).ok()?;
    if r.status!=200||r.body.len()>MAX_BYTES{return None;}
    serde_json::from_slice(r.body.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(&r.body)).ok()
}
fn find(track:&Track,valid:&impl Fn()->bool,get:impl Fn(&str)->Option<Value>)->(Vec<LyricLine>,f64){
    if !valid(){return (vec![],0.0);}
    let search=format!("https://music.163.com/api/search/get/web?type=1&limit=8&s={}",escape(&format!("{} {}",track.title,track.artist)));
    if let Some(root)=get(&search){if let Some(songs)=root.pointer("/result/songs").and_then(Value::as_array){
        for song in songs.iter().take(8){
            if !valid(){return (vec![],0.0);}
            let artists=song.get("artists").or_else(||song.get("ar")).and_then(Value::as_array)
                .map(|a|a.iter().take(30).map(|v|text(v,"name")).collect::<Vec<_>>().join(" / ")).unwrap_or_default();
            let seconds=song.get("duration").or_else(||song.get("dt")).and_then(Value::as_f64).unwrap_or(0.0)/1000.0;
            if !matches(track,text(song,"name"),&artists,seconds){continue;}
            let id=song.get("id").map(|v|v.as_str().map(str::to_owned).unwrap_or_else(||v.to_string())).unwrap_or_default();
            if id.is_empty()||id.len()>16||!id.bytes().all(|b|b.is_ascii_digit()){continue;}
            let url=format!("https://music.163.com/api/song/lyric?id={id}&lv=-1&kv=-1&tv=-1");
            if let Some(reply)=get(&url){let lines=parse_lrc(reply.pointer("/lrc/lyric").and_then(Value::as_str).unwrap_or(""));if !lines.is_empty(){return (lines,if seconds.is_finite()&&seconds>0.0{seconds}else{0.0});}}
        }
    }}
    if !valid(){return (vec![],0.0);}
    // Same exact title/artist/duration checks as the reference's LRCLIB fallback.
    let query=format!("track_name={}&artist_name={}",escape(&track.title),escape(&track.artist));
    let url=format!("https://lrclib.net/api/get?{query}&album_name={}&duration={:.3}",escape(&track.album),track.millis as f64/1000.0);
    let parse=|v:&Value|{
        let dur=v.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
        if matches(track,text(v,"trackName"),text(v,"artistName"),dur){(parse_lrc(text(v,"syncedLyrics")),if dur.is_finite()&&dur>0.0{dur}else{0.0})}else{(vec![],0.0)}
    };
    if let Some(reply)=get(&url){let (lines,dur)=parse(&reply);if !lines.is_empty(){return (lines,dur);}}
    if !valid(){return (vec![],0.0);}
    if let Some(Value::Array(rows))=get(&format!("https://lrclib.net/api/search?{query}")){
        for row in rows.iter().take(100){let (lines,dur)=parse(row);if !lines.is_empty(){return (lines,dur);}}
    }
    (vec![],0.0)
}

#[cfg(test)]mod tests{
    use super::*;
    fn track()->Track{Track{source:"cloudmusic.exe".into(),title:"晴天".into(),artist:"周杰伦".into(),album:"叶惠美".into(),millis:269000}}
    #[test]
    #[ignore = "Explicit network fixture check; ordinary tests stay offline"]
    fn network_netease_fixture() {
        let (lines,_)=find(&track(),&||true,get_json);
        println!("Fetched {} synchronized lines for the public fixture",lines.len());
        assert!(!lines.is_empty(),"No synchronized lyrics returned by the live providers");
    }
    #[test]fn lookup_uses_original_full_lyric_versions_and_rejects_wrong_recordings(){
        let seen=std::cell::RefCell::new(Vec::<String>::new());
        let (lines,dur)=find(&track(),&||true,|url|{
            seen.borrow_mut().push(url.into());
            if url.contains("/search/"){Some(serde_json::json!({"result":{"songs":[
                {"id":1,"name":"晴天","artists":[{"name":"Other artist"}],"duration":269000},
                {"id":2,"name":"晴天","artists":[{"name":"周杰伦"}],"duration":289000},
                {"id":3,"name":"晴天","artists":[{"name":"周杰伦"}],"duration":269000}]}}))}
            else if url.contains("id=3&lv=-1&kv=-1&tv=-1"){Some(serde_json::json!({"lrc":{"lyric":"[00:01.00]故事的小黄花\n[00:04.00]从出生那年就飘着"}}))}else{panic!("Unexpected lookup: {url}")}
        });
        assert_eq!(lines.len(),2);assert_eq!(lines[0].time_ms,1000);assert_eq!(dur,269.0);assert_eq!(seen.borrow().len(),2);
    }
    #[test]fn unavailable_netease_falls_back_only_to_exact_synced_lyrics(){
        let (lines,dur)=find(&track(),&||true,|url|if url.contains("lrclib.net/api/get?"){Some(serde_json::json!({"trackName":"晴天","artistName":"周杰伦","duration":269,"syncedLyrics":"[00:10.00]真实歌词"}))}else{None});
        assert_eq!(lines[0].text,"真实歌词");assert_eq!(dur,269.0);
        assert!(find(&track(),&||false,|_|panic!("Cancelled track must not fetch")).0.is_empty());
    }
    #[test]fn escaping_and_source_gate_keep_metadata_and_source_correct(){
        assert_eq!(escape("a &中"),"a%20%26%E4%B8%AD");
        let mut s=SmtcInfo{has_session:true,title:"Song".into(),artist:"Artist".into(),source_aumid:"cloudmusic.exe".into(),..Default::default()};
        assert!(Track::of(&s).is_some());s.source_aumid="QQMusic.exe".into();assert!(Track::of(&s).is_none());
    }
    #[test]fn stale_result_cannot_reappear_on_the_next_song(){
        let (tx,_rx)=mpsc::sync_channel(1);let t=track();
        let mut lookup=LyricLookup{request:tx,result:Arc::new(Mutex::new(Some((t,parse_lrc("[00:00]Old lyrics"),269.0)))),stop:Arc::new(AtomicBool::new(false)),wanted:Arc::new(Mutex::new(None)),last:None,attempted:Instant::now()};
        let mut s=SmtcInfo{has_session:true,title:"Next".into(),artist:"周杰伦".into(),source_aumid:"cloudmusic.exe".into(),..Default::default()};
        lookup.update(&mut s,true);assert!(s.media.lyrics.is_empty());
        lookup.update(&mut s,false);assert!(lookup.wanted.lock().unwrap().is_none());
    }
}
