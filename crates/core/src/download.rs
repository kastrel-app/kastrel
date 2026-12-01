//! Download package versions into the cache (`cache/<Owner-Name>/<x.y.z>/`).
use crate::deps::Combo;
use crate::paths::Paths;
use crate::thunderstore::{add_cdn_param, agent};
use crate::{fsutil, Error, Result};
use std::io::{Read, Write};
use std::time::Duration;

pub fn is_cached(paths: &Paths, folder: &str, c: &Combo) -> bool {
    let dir = paths.package_cache(folder, &c.package.full_name, &c.version.version_number);
    std::fs::read_dir(dir).map(|mut d| d.next().is_some()).unwrap_or(false)
}

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub current: String,
    pub downloaded: u64,
    pub total: u64,
    pub extracting: bool,
}

impl DownloadProgress {
    pub fn percent(&self) -> f32 {
        if self.total == 0 { 100.0 } else { (self.downloaded as f32 / self.total as f32 * 100.0).min(100.0) }
    }
}

/// Download (and extract) every combo that is not cached yet.
pub fn download_all(
    paths: &Paths,
    folder: &str,
    combos: &[Combo],
    ignore_cache: bool,
    cancel: &std::sync::atomic::AtomicBool,
    progress: &dyn Fn(DownloadProgress),
) -> Result<()> {
    let todo: Vec<&Combo> = combos.iter().filter(|c| ignore_cache || !is_cached(paths, folder, c)).collect();
    let total: u64 = todo.iter().map(|c| c.version.file_size).sum();
    let mut done: u64 = 0;
    for c in todo {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Error::new("Download cancelled", "The download was cancelled."));
        }
        let name = c.package.name.clone();
        let base = done;
        let url = add_cdn_param(&c.package.download_url(&c.version));
        let resp = agent()
            .get(&url)
            .timeout(Duration::from_secs(600))
            .call()
            .map_err(|e| {
                let e: Error = e.into();
                Error::new(format!("Failed to download {}", c.dependency_string()), e.message)
                    .with_solution("Check your internet connection or switch the CDN in the settings, then retry.")
            })?;
        let cache_mod = paths.cache_dir(folder).join(&c.package.full_name);
        std::fs::create_dir_all(&cache_mod)?;
        let zip_path = cache_mod.join(format!("{}.zip", c.version.version_number));
        {
            let mut reader = resp.into_reader();
            let mut f = std::fs::File::create(&zip_path)?;
            let mut buf = vec![0u8; 64 * 1024];
            let mut got: u64 = 0;
            let mut last_report = std::time::Instant::now();
            loop {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    drop(f);
                    let _ = std::fs::remove_file(&zip_path);
                    return Err(Error::new("Download cancelled", "The download was cancelled."));
                }
                let n = reader.read(&mut buf).map_err(|e| Error::new("Download failed", e.to_string()))?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n])?;
                got += n as u64;
                if last_report.elapsed() > Duration::from_millis(50) {
                    last_report = std::time::Instant::now();
                    progress(DownloadProgress {
                        current: name.clone(),
                        downloaded: base + got.min(c.version.file_size.max(got)),
                        total: total.max(base + got),
                        extracting: false,
                    });
                }
            }
            done = base + got.max(c.version.file_size);
        }
        progress(DownloadProgress { current: name.clone(), downloaded: done, total: total.max(done), extracting: true });
        let dest = cache_mod.join(&c.version.version_number);
        if let Err(e) = fsutil::extract_zip(&zip_path, &dest) {
            let _ = std::fs::remove_dir_all(&dest);
            let _ = std::fs::remove_file(&zip_path);
            return Err(Error::new(format!("Failed to extract {}", c.dependency_string()), e.message));
        }
        let _ = std::fs::remove_file(&zip_path);
        let marker = paths.online_marker(folder, &c.dependency_string());
        if let Some(p) = marker.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let _ = std::fs::write(marker, "");
    }
    progress(DownloadProgress { current: String::new(), downloaded: total, total, extracting: false });
    Ok(())
}

#[cfg(test)]
#[path = "tests/download.rs"]
mod tests;
