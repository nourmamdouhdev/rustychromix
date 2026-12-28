//! Looks for a newer version. It only tells the user; nothing is installed by itself.

use crate::{nav, shields};
use serde::Deserialize;
use std::{io, time::Duration};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Address of the download site, set when a release is built. Without it there is no check.
const SITE: Option<&str> = option_env!("RUSTYCHROMIX_SITE");
const PAUSE: Duration = Duration::from_secs(24 * 60 * 60);

/// Contents of `latest.json` on the download site.
#[derive(Deserialize)]
pub struct Release {
    pub version: String,
    /// The page to download it from.
    pub url: String,
}

/// Runs on its own thread; calls `found` once there is a newer version.
pub fn watch(found: impl FnOnce(Release)) {
    let Some(site) = SITE.filter(|site| !site.is_empty()) else { return };
    let address = format!("{}/latest.json", site.trim_end_matches('/'));
    loop {
        match latest(&address) {
            Ok(release) if is_newer(&release.version, VERSION) && nav::is_web(&release.url) => return found(release),
            Ok(_) => {}
            Err(error) => eprintln!("cannot check for updates: {error}"),
        }
        std::thread::sleep(PAUSE);
    }
}

fn latest(address: &str) -> io::Result<Release> {
    // "file" lets a release be tried out before it is uploaded.
    let output = shields::curl("=https,file").args(["--max-time", "30", "--max-filesize", "65536"]).arg(address).output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!("curl failed with {}", output.status)));
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |text: &str| -> Option<Vec<u32>> { text.split('.').map(|part| part.parse().ok()).collect() };
    matches!((parse(candidate), parse(current)), (Some(candidate), Some(current)) if candidate > current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("0.10.0", "0.9.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.9.0", "0.9.0"));
        assert!(!is_newer("0.8.9", "0.9.0"));
        assert!(!is_newer("latest", "0.9.0"));
    }
}
