use super::cache::trim_cache;
use super::*;
use std::time::{Duration, SystemTime};

fn file(dir: &Path, name: &str, len: usize, age_secs: u64) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, vec![0u8; len]).unwrap();
    let f = std::fs::File::options().write(true).open(&p).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(age_secs))
        .unwrap();
    p
}

#[test]
fn cache_trim_drops_least_recently_used_and_legacy_files() {
    let dir = std::env::temp_dir().join(format!("nlp-cache-trim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let oldest = file(&dir, "a.prx", 100, 400);
    let old = file(&dir, "b.prx", 100, 300);
    let used = file(&dir, "c.prx", 100, 500);
    let new = file(&dir, "d.prx", 100, 10);
    let editor = file(&dir, "a.ed", 1000, 1000);
    let legacy = file(&dir, "e.json", 100, 10);
    let thumb = file(&dir, "f.thumb", 100, 10);
    let stale_tmp = file(&dir, "g.prx.tmp", 100, 7200);
    let fresh_tmp = file(&dir, "h.prx.tmp", 100, 10);

    // A cache hit marks the oldest file as just used (it is not a valid
    // proxy, so touch it the way `read_cache_hit` does).
    std::fs::File::options()
        .write(true)
        .open(&used)
        .unwrap()
        .set_modified(SystemTime::now())
        .unwrap();

    trim_cache(Some(&dir), "prx", 250);
    assert!(!oldest.exists() && !old.exists());
    assert!(used.exists() && new.exists());
    assert!(editor.exists(), "other kinds are trimmed by their own cap");
    assert!(!legacy.exists() && !thumb.exists() && !stale_tmp.exists());
    assert!(fresh_tmp.exists(), "a write in progress is left alone");
    let _ = std::fs::remove_dir_all(&dir);
}
