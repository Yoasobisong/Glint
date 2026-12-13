//! Dialogs are invoked only by explicit clicks in Settings; no shell is used for file operations.
use windows::Win32::UI::Controls::Dialogs::{GetOpenFileNameW,GetSaveFileNameW,OPENFILENAMEW,
    OFN_EXPLORER,OFN_FILEMUSTEXIST,OFN_PATHMUSTEXIST,OFN_OVERWRITEPROMPT,OFN_NOCHANGEDIR};
use windows::core::PCWSTR;
pub fn choose_json_file(owner:windows::Win32::Foundation::HWND,locale:&str,save:bool)->Option<std::path::PathBuf> {
    let mut file=vec![0u16;32768];let initial:Vec<u16>="glint-theme.json\0".encode_utf16().collect();
    if save {file[..initial.len()].copy_from_slice(&initial);}
    let filter:Vec<u16>=if locale=="en-US"{"Theme files (*.json; *.jsonc)\0*.json;*.jsonc\0All files (*.*)\0*.*\0\0"}
        else{"主题文件 (*.json; *.jsonc)\0*.json;*.jsonc\0所有文件 (*.*)\0*.*\0\0"}.encode_utf16().collect();
    let title:Vec<u16>=glint_core::locale::label(if save{"导出当前主题"}else{"从文件导入主题"},locale).encode_utf16().chain(Some(0)).collect();
    let extension:Vec<u16>="json\0".encode_utf16().collect();
    let mut dialog=OPENFILENAMEW {lStructSize:std::mem::size_of::<OPENFILENAMEW>() as u32,hwndOwner:owner,lpstrTitle:PCWSTR(title.as_ptr()),
        lpstrFilter:PCWSTR(filter.as_ptr()),lpstrFile:windows::core::PWSTR(file.as_mut_ptr()),nMaxFile:file.len() as u32,
        lpstrDefExt:PCWSTR(extension.as_ptr()),Flags:OFN_EXPLORER|OFN_PATHMUSTEXIST|OFN_NOCHANGEDIR|
            if save{OFN_OVERWRITEPROMPT}else{OFN_FILEMUSTEXIST},..Default::default()};
    let selected=unsafe{if save{GetSaveFileNameW(&mut dialog)}else{GetOpenFileNameW(&mut dialog)}};
    if !selected.as_bool(){return None;}let len=file.iter().position(|c|*c==0)?;
    Some(std::path::PathBuf::from(String::from_utf16_lossy(&file[..len])))
}
pub fn choose_application(owner:windows::Win32::Foundation::HWND)->Option<std::path::PathBuf> {
    let mut file=vec![0u16;32768];let filter:Vec<u16>="Windows applications (*.exe)\0*.exe\0\0".encode_utf16().collect();
    let mut dialog=OPENFILENAMEW{lStructSize:std::mem::size_of::<OPENFILENAMEW>() as u32,hwndOwner:owner,
        lpstrFilter:PCWSTR(filter.as_ptr()),lpstrFile:windows::core::PWSTR(file.as_mut_ptr()),nMaxFile:file.len() as u32,
        Flags:OFN_EXPLORER|OFN_FILEMUSTEXIST|OFN_PATHMUSTEXIST|OFN_NOCHANGEDIR,..Default::default()};
    if !unsafe{GetOpenFileNameW(&mut dialog)}.as_bool(){return None;}
    let len=file.iter().position(|c|*c==0)?;Some(std::path::PathBuf::from(String::from_utf16_lossy(&file[..len])))
}
pub fn choose_folder(owner:windows::Win32::Foundation::HWND,title:&str)->Option<std::path::PathBuf> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
    use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().unwrap_or_default();
        let _ = dialog.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR);
        let title_w: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        let _ = dialog.SetTitle(PCWSTR(title_w.as_ptr()));
        dialog.Show(owner).ok()?;
        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = pwstr.to_string().ok().map(std::path::PathBuf::from);
        CoTaskMemFree(Some(pwstr.0 as *const _));
        path
    }
}
pub fn parse_theme_document(text:&str)->Result<glint_core::PanelThemeDocument,String> {
    if text.len()>256*1024 {return Err("主题文件超过 256 KB".into());}
    // Two passes: comments must be removed before looking past a trailing comma.
    // Keep line breaks so a parse error still points to the original line.
    let chars:Vec<char>=text.trim_start_matches('\u{feff}').chars().collect();let mut clean=String::new();let mut quoted=false;let mut escaped=false;let mut i=0;
    while i<chars.len(){let c=chars[i];
        if quoted {clean.push(c);if escaped{escaped=false;}else if c=='\\'{escaped=true;}else if c=='"'{quoted=false;}i+=1;continue;}
        if c=='"'{quoted=true;clean.push(c);i+=1;continue;}
        if c=='/'&&chars.get(i+1)==Some(&'/'){i+=2;clean.push_str("  ");while i<chars.len()&&chars[i]!='\n'{clean.push(' ');i+=1;}continue;}
        if c=='/'&&chars.get(i+1)==Some(&'*') {i+=2;clean.push_str("  ");
            while i+1<chars.len()&&!(chars[i]=='*'&&chars[i+1]=='/') {clean.push(if chars[i]=='\n'{'\n'}else{' '});i+=1;}
            if i+1>=chars.len(){return Err("主题文件的块注释没有结束".into());}i+=2;clean.push_str("  ");continue;}
        clean.push(c);i+=1;
    }
    let chars:Vec<char>=clean.chars().collect();let mut json=String::new();quoted=false;escaped=false;
    for (i,c) in chars.iter().copied().enumerate() {
        if quoted {json.push(c);if escaped{escaped=false;}else if c=='\\'{escaped=true;}else if c=='"'{quoted=false;}continue;}
        if c=='"'{quoted=true;json.push(c);continue;}
        if c==','&&matches!(chars[i+1..].iter().find(|c|!c.is_whitespace()),Some('}'|']')) {json.push(' ');}else{json.push(c);}
    }
    let document:glint_core::PanelThemeDocument=serde_json::from_str(&json).map_err(|e|e.to_string())?;
    document.validate()?;Ok(document)
}

#[derive(Default)]
pub struct ThemeFolder {
    stamp:Vec<(std::path::PathBuf,u64,std::time::SystemTime)>,
    last_good:std::collections::BTreeMap<std::path::PathBuf,glint_core::PanelThemeDocument>,
    pub errors:Vec<String>,
}
pub fn normalize_theme_id(text:&str)->String {
    text.trim().to_ascii_lowercase().chars().filter(|c|c.is_ascii_alphanumeric()||matches!(c,'-'|'_')).take(80).collect()
}
pub fn write_theme(path:&std::path::Path,doc:&glint_core::PanelThemeDocument)->Result<(),String> {
    if let Some(error)=&doc.file_error{return Err(format!("请先修正主题文件：{error}"));}
    doc.validate()?;
    let folder=path.parent().ok_or("主题文件路径无效")?;
    std::fs::create_dir_all(folder).map_err(|e|e.to_string())?;
    let temp=folder.join(format!(".glint-theme-{}-{}.tmp",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
    let mut export=doc.clone();export.cached_file=None;
    let bytes=serde_json::to_vec_pretty(&export).map_err(|e|e.to_string())?;
    if bytes.len()>256*1024{return Err("主题文件超过 256 KB".into());}
    std::fs::write(&temp,bytes).map_err(|e|e.to_string())?;
    // MoveFileEx replaces only this explicitly selected theme; no shell or tree deletion.
    use windows::Win32::Storage::FileSystem::{MoveFileExW,MOVEFILE_REPLACE_EXISTING,MOVEFILE_WRITE_THROUGH};
    let wide=|p:&std::path::Path|p.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let (a,b)=(wide(&temp),wide(path));
    let result=unsafe{MoveFileExW(PCWSTR(a.as_ptr()),PCWSTR(b.as_ptr()),MOVEFILE_REPLACE_EXISTING|MOVEFILE_WRITE_THROUGH)}.map_err(|e|e.to_string());
    if result.is_err(){let _=std::fs::remove_file(temp);}result
}
pub fn delete_theme(path:&std::path::Path)->Result<(),String> {
    // Only a single file from the app's explicit themes directory may be removed.
    // Canonicalization also rejects a file symlink pointing outside it.
    let folder=glint_core::GlintConfig::data_dir().join("themes").canonicalize().map_err(|e|e.to_string())?;
    let target=path.canonicalize().map_err(|e|e.to_string())?;
    if target.parent()!=Some(folder.as_path())||!target.extension().is_some_and(|e|e.eq_ignore_ascii_case("json")||e.eq_ignore_ascii_case("jsonc")) {
        return Err("该文件不在 Glint 的主题文件夹中".into());
    }
    std::fs::remove_file(target).map_err(|e|e.to_string())
}
impl ThemeFolder {
    pub fn refresh(&mut self,cfg:&mut glint_core::GlintConfig,force:bool)->bool {
        self.refresh_at(&glint_core::GlintConfig::data_dir().join("themes"),cfg,force)
    }
    /// Pure file fixture entry point; it never inspects or captures a desktop.
    pub fn refresh_at(&mut self,folder:&std::path::Path,cfg:&mut glint_core::GlintConfig,force:bool)->bool {
        let mut stamp=Vec::new();
        if let Ok(entries)=std::fs::read_dir(folder){for entry in entries.flatten(){let path=entry.path();
            if !path.extension().is_some_and(|e|e.eq_ignore_ascii_case("json")||e.eq_ignore_ascii_case("jsonc")){continue;}
            if let Ok(m)=entry.metadata() && m.is_file(){stamp.push((path,m.len(),m.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH)));}
        }}
        stamp.sort_by(|a,b|a.0.cmp(&b.0));
        let changed=force||stamp!=self.stamp;
        let old_ids:Vec<_>=self.last_good.values().map(|d|d.id.clone()).collect();
        let previous_errors=self.errors.clone();
        let before=serde_json::to_value(&cfg.basic.own_themes).unwrap_or_default();
        let before_errors:Vec<_>=cfg.basic.own_themes.iter().map(|d|(d.id.clone(),d.file_error.clone())).collect();
        if changed {
            let previous_library:Vec<_>=cfg.basic.own_themes.iter().chain(self.last_good.values()).cloned().collect();
            let previous=self.last_good.clone();self.last_good.clear();self.errors.clear();
            let mut seen=std::collections::HashSet::new();
            for (path,size,_) in &stamp {
                let result=if *size>256*1024{Err("主题文件超过 256 KB".into())}else{std::fs::read_to_string(path).map_err(|e|e.to_string()).and_then(|s|parse_theme_document(&s))};
                let result=result.and_then(|mut doc|{
                    let id=normalize_theme_id(&doc.id);doc.id=if id.is_empty(){normalize_theme_id(&path.file_stem().unwrap_or_default().to_string_lossy())}else{id};
                    if doc.id.is_empty()||matches!(doc.id.as_str(),"dark"|"light"|"glass"){Err("请为自定义主题使用独立 ID".into())}
                    else if seen.contains(&doc.id){Err("主题 ID 重复".into())}else{Ok(doc)}
                });
                let candidate=match result {
                    Ok(doc)=>Some(doc),
                    Err(error)=>{
                        let filename=path.file_name().and_then(|s|s.to_str());
                        let fallback=normalize_theme_id(&path.file_stem().unwrap_or_default().to_string_lossy());
                        let mut kept=previous.get(path).cloned().or_else(||cfg.basic.own_themes.iter().find(|d|
                            d.cached_file.as_deref()==filename||(d.cached_file.is_none()&&d.id==fallback)).cloned());
                        let suffix=if kept.is_some(){"（保留上次正确版本；修正文件前不可编辑）"}else{""};
                        self.errors.push(format!("{}：{error}{suffix}",path.display()));
                        if let Some(doc)=kept.as_mut(){doc.file_error=Some(error);}kept
                    }
                };
                if let Some(mut doc)=candidate && seen.insert(doc.id.clone()) {
                    doc.source_path=Some(path.clone());doc.cached_file=path.file_name().map(|n|n.to_string_lossy().into_owned());self.last_good.insert(path.clone(),doc);
                }
            }
            let candidates:Vec<_>=self.last_good.values().cloned().collect();
            for (path,doc) in self.last_good.clone(){if let Err(error)=doc.resolve_with(&candidates){self.errors.push(format!("{}：{error}",path.display()));
                if let Some(previous)=previous_library.iter().find(|d|d.id==doc.id).and_then(|d|d.resolve_with(&previous_library).ok()){let mut previous=previous;
                    previous.source_path=Some(path.clone());previous.cached_file=path.file_name().map(|n|n.to_string_lossy().into_owned());previous.file_error=Some(error);self.last_good.insert(path,previous);}
                else{self.last_good.remove(&path);}}}
            let mut ids=std::collections::HashSet::new();self.last_good.retain(|_,doc|ids.insert(doc.id.clone()));
            self.stamp=stamp;
        }
        cfg.basic.own_themes.retain(|d|d.cached_file.is_none()&&!old_ids.contains(&d.id)&&!self.last_good.values().any(|n|n.id==d.id));
        cfg.basic.own_themes.extend(self.last_good.values().cloned());
        before!=serde_json::to_value(&cfg.basic.own_themes).unwrap_or_default()||before_errors!=cfg.basic.own_themes.iter().map(|d|(d.id.clone(),d.file_error.clone())).collect::<Vec<_>>()||previous_errors!=self.errors
    }
}
#[cfg(test)]mod tests{
    use super::*;
    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new()->Self {
            static SERIAL:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
            let path=std::env::temp_dir().join(format!("glint-theme-test-{}-{}-{}",std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),SERIAL.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
            std::fs::create_dir(&path).unwrap();Self(path.canonicalize().unwrap())
        }
        fn file(&self,name:&str)->std::path::PathBuf {assert!(!name.contains(['/', '\\']));self.0.join(name)}
        fn write(&self,name:&str,text:&str){std::fs::write(self.file(name),text).unwrap();}
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            // Flat fixture directory only. Never use recursive cleanup on a computed path.
            let temp=std::env::temp_dir().canonicalize().unwrap();assert!(self.0.starts_with(temp));
            assert!(self.0.file_name().unwrap().to_string_lossy().starts_with("glint-theme-test-"));
            for entry in std::fs::read_dir(&self.0).unwrap().flatten(){let path=entry.path();if path.is_file(){let _=std::fs::remove_file(path);}}
            let _=std::fs::remove_dir(&self.0);
        }
    }
    fn theme(id:&str,base:&str)->String {serde_json::json!({"formatVersion":1,"id":id,"name":id,"extends":base,"colors":{"accent":"#34C9A2"}}).to_string()}
    #[test]fn bad_file_survives_restart_by_filename_not_by_theme_id_and_cannot_overwrite() {
        let f=Fixture::new();f.write("my-saved-file.json",&theme("mint","glass"));let mut cfg=glint_core::GlintConfig::default();let mut folder=ThemeFolder::default();
        assert!(folder.refresh_at(&f.0,&mut cfg,true));let valid=serde_json::to_string(&cfg).unwrap();assert!(!folder.refresh_at(&f.0,&mut cfg,false));
        f.write("my-saved-file.json","{broken");cfg=serde_json::from_str(&valid).unwrap();let mut restarted=ThemeFolder::default();
        assert!(restarted.refresh_at(&f.0,&mut cfg,true));assert_eq!(cfg.basic.own_themes.len(),1);let doc=&cfg.basic.own_themes[0];
        assert_eq!(doc.id,"mint");assert!(doc.file_error.is_some());assert_eq!(doc.cached_file.as_deref(),Some("my-saved-file.json"));
        assert!(write_theme(&f.file("my-saved-file.json"),doc).is_err());assert_eq!(std::fs::read_to_string(f.file("my-saved-file.json")).unwrap(),"{broken");
        f.write("my-saved-file.json",&theme("mint","glass"));assert!(restarted.refresh_at(&f.0,&mut cfg,true));assert!(cfg.basic.own_themes[0].file_error.is_none());
    }
    #[test]fn deleted_cached_theme_is_not_resurrected_by_config_or_restart() {
        let f=Fixture::new();f.write("different-name.json",&theme("mint","dark"));let mut cfg=glint_core::GlintConfig::default();let mut folder=ThemeFolder::default();
        folder.refresh_at(&f.0,&mut cfg,true);std::fs::remove_file(f.file("different-name.json")).unwrap();assert!(folder.refresh_at(&f.0,&mut cfg,true));assert!(cfg.basic.own_themes.is_empty());
        let mut restarted=ThemeFolder::default();restarted.refresh_at(&f.0,&mut cfg,true);assert!(cfg.basic.own_themes.is_empty());
    }
    #[test]fn deleting_a_parent_keeps_the_child_last_good_palette_but_disables_editing() {
        let f=Fixture::new();f.write("parent.json",&theme("parent","glass"));f.write("child.json",&theme("child","parent"));
        let mut cfg=glint_core::GlintConfig::default();let mut folder=ThemeFolder::default();folder.refresh_at(&f.0,&mut cfg,true);
        cfg.basic.panel_theme_id="child".into();let before=cfg.current_theme_document().palette();std::fs::remove_file(f.file("parent.json")).unwrap();
        assert!(folder.refresh_at(&f.0,&mut cfg,true));assert_eq!(cfg.basic.own_themes.len(),1);let child=&cfg.basic.own_themes[0];
        assert_eq!(child.id,"child");assert!(child.file_error.is_some());assert_eq!(cfg.current_theme_document().palette(),before);
        let mut restarted=ThemeFolder::default();cfg=serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();restarted.refresh_at(&f.0,&mut cfg,true);
        assert_eq!(cfg.current_theme_document().palette(),before);assert!(cfg.current_theme_document().file_error.is_some());
    }
    #[test]fn duplicate_ids_are_deterministic_and_invalid_new_files_have_no_fake_last_good() {
        let f=Fixture::new();f.write("a.json",&theme("mint","dark"));f.write("b.json",&theme("mint","light"));f.write("new.json","no json");
        let mut cfg=glint_core::GlintConfig::default();let mut folder=ThemeFolder::default();folder.refresh_at(&f.0,&mut cfg,true);
        assert_eq!(cfg.basic.own_themes.len(),1);assert_eq!(cfg.basic.own_themes[0].cached_file.as_deref(),Some("a.json"));
        assert!(folder.errors.iter().any(|e|e.contains("ID 重复")));assert!(folder.errors.iter().any(|e|e.contains("new.json")&&!e.contains("保留上次")));
    }
    #[test]fn export_never_leaks_runtime_file_metadata_and_missing_themes_are_not_editable() {
        let f=Fixture::new();let mut doc=parse_theme_document(&theme("mint","glass")).unwrap();doc.cached_file=Some("old.json".into());doc.source_path=Some(f.file("old.json"));
        write_theme(&f.file("export.json"),&doc).unwrap();let value:serde_json::Value=serde_json::from_str(&std::fs::read_to_string(f.file("export.json")).unwrap()).unwrap();
        assert!(value.get("_file").is_none());assert!(value.get("sourcePath").is_none());assert!(value.get("fileError").is_none());
        let mut cfg=glint_core::GlintConfig::default();cfg.basic.panel_theme_id="missing".into();let fallback=cfg.current_theme_document();
        assert_eq!(fallback.id,"missing");assert!(fallback.file_error.is_some());
    }
    #[test]fn jsonc_preserves_urls_and_reports_bad_colors(){let text=r##"{ // theme
        "formatVersion":1,"name":"fixture","homepage":"https://example.org/a//b","colors":{"accent":"#00AACC",},}"##;
        let doc=super::parse_theme_document(text).unwrap();assert_eq!(doc.homepage,"https://example.org/a//b");
        assert!(super::parse_theme_document(&text.replace("#00AACC","bad")).is_err());
    }
    #[test]fn comments_after_trailing_commas_and_bom_are_supported() {
        let text="\u{feff}{\"formatVersion\":1,\"name\":\"fixture\",\"colors\":{\"clock\":\"#FFFFFF\",/* comment */},// final\n}";
        assert!(super::parse_theme_document(text).is_ok());
        assert!(super::parse_theme_document("{ /* unterminated").is_err());
        let doc=super::parse_theme_document(r#"{"formatVersion":1,"name":"https://a/b","description":"escaped \\\" quote // yes","colors":{},}"#).unwrap();
        assert!(doc.description.contains("// yes"));
    }
}
