use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
fn temp() -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let p = std::env::temp_dir().join(format!(
        "glint_shelf_{}_{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}
fn image(id: u64, pinned: bool) -> StoredClip {
    let mut dib = vec![0u8; 48];
    dib[..4].copy_from_slice(&40u32.to_le_bytes());
    dib[4..8].copy_from_slice(&2i32.to_le_bytes());
    dib[8..12].copy_from_slice(&1i32.to_le_bytes());
    dib[12..14].copy_from_slice(&1u16.to_le_bytes());
    dib[14..16].copy_from_slice(&32u16.to_le_bytes());
    dib[40..48].copy_from_slice(&[id as u8, 20, 30, 255, 40, 50, 60, 255]);
    let (_, _, w, h, thumb) = dib_thumbnail(&dib).unwrap();
    StoredClip {
        entry: ClipEntry {
            id,
            kind: ClipKind::Image,
            pinned,
            is_image: true,
            image_w: w,
            image_h: h,
            image_bgra: Some(thumb),
            ..Default::default()
        },
        image_file: Some(image_name(&dib)),
        raw_dib: Some(Arc::new(dib)),
    }
}
#[test]
fn saved_images_restore_original_data_and_favorites_without_clipboard_access() {
    let p = temp();
    let file = p.join("shelf.json");
    let mut history = ClipboardHistory::default();
    history.stored.push(image(1, true));
    history.sync_cache();
    let original = history.stored[0].raw_dib.clone().unwrap();
    history.save_to_disk(&file, &[]);
    assert!(history.flush_saves(Duration::from_secs(3)));
    let mut restored = ClipboardHistory::default();
    restored.load_from_disk(&file);
    assert_eq!(restored.stored.len(), 1);
    assert!(restored.stored[0].entry.pinned);
    assert_eq!(
        restored.stored[0].raw_dib.as_deref(),
        Some(original.as_ref())
    );
    drop(history);
    drop(restored);
    std::fs::remove_dir_all(p).unwrap();
}
#[test]
fn permanent_items_do_not_use_the_eight_image_or_history_limit() {
    let mut history = ClipboardHistory::default();
    for id in 0..12 {
        history.stored.push(image(id, true));
    }
    for id in 12..24 {
        history.stored.push(image(id, false));
    }
    history.trim_history(10);
    assert_eq!(history.stored.iter().filter(|s| s.entry.pinned).count(), 12);
    assert_eq!(history.stored.len(), 20);
    history.push_text_entry("new text".into(), String::new(), "10:00", 10);
    assert_eq!(history.stored.iter().filter(|s| s.entry.pinned).count(), 12);
}
#[test]
fn transient_failed_reads_do_not_acknowledge_the_sequence() {
    let mut history = ClipboardHistory::default();
    history.last_seq = 7;
    history.acknowledge_sequence(8, false, true);
    assert_eq!(history.last_seq, 7);
    history.acknowledge_sequence(8, true, true);
    assert_eq!(history.last_seq, 8);
    history.acknowledge_sequence(9, false, false);
    assert_eq!(history.last_seq, 9);
}
#[test]
fn failed_image_write_preserves_existing_manifest_and_reports_error() {
    let p = temp();
    let file = p.join("shelf.json");
    let mut history = ClipboardHistory::default();
    history.push_text_entry("keep me".into(), String::new(), "10:00", 10);
    history.save_to_disk(&file, &[]);
    assert!(history.flush_saves(Duration::from_secs(3)));
    let old = std::fs::read(&file).unwrap();
    std::fs::write(image_folder(&file), "block asset directory").unwrap();
    history.stored.push(image(1, true));
    history.save_to_disk(&file, &[]);
    assert!(!history.flush_saves(Duration::from_secs(3)));
    assert_eq!(std::fs::read(&file).unwrap(), old);
    assert!(history.take_save_error().is_some());
    // Consuming the toast must not turn an unsuccessful disk save into success.
    assert!(!history.flush_saves(Duration::from_millis(10)));
    assert!(!valid_image_name("../image-secret.dib"));
    drop(history);
    std::fs::remove_dir_all(p).unwrap();
}
