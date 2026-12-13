//! Shared local data-location/time helpers. Agent collection lives in glint-platform.
use std::{fs,path::PathBuf,time::{SystemTime,UNIX_EPOCH}};
pub fn user_home_dir()->Option<PathBuf>{std::env::var_os("USERPROFILE").or_else(||std::env::var_os("HOME")).map(PathBuf::from)}
pub fn now_epoch_sec()->u64{SystemTime::now().duration_since(UNIX_EPOCH).map(|d|d.as_secs()).unwrap_or(0)}
pub fn mtime_epoch_sec(m:&fs::Metadata)->u64{m.modified().ok().and_then(|t|t.duration_since(UNIX_EPOCH).ok()).map(|d|d.as_secs()).unwrap_or(0)}