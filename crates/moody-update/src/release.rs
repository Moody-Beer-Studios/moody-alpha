//! What GitHub says of Moody's releases, and which file of a release this computer takes.

use crate::version::Version;
use serde_json::Value;

/// Where Moody's releases are published.
pub const REPO: &str = "Moody-Beer-Studios/moody";

/// A published release that has this computer's file and its signature.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    /// Its notes, as the release page has them (the version's part of CHANGELOG.md).
    pub notes: String,
    /// The file this computer installs, and its address.
    pub asset: String,
    pub url: String,
    /// The address of `<asset>.sig`.
    pub sig_url: String,
    /// The release's page, for a copy that cannot install it itself.
    pub page: String,
}

/// The name of the file a release has for this computer, built by the release workflow
/// (`packaging/*/package.sh`).
pub fn asset_name(version: &Version) -> Option<String> {
    if cfg!(target_os = "macos") {
        Some(format!("Moody-{version}-macos-universal.app.tar.gz"))
    } else if cfg!(windows) {
        cfg!(target_arch = "x86_64").then(|| format!("Moody-{version}-windows-x64-setup.exe"))
    } else if cfg!(target_os = "linux") {
        let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
        Some(format!("moody-{version}-linux-{arch}.tar.gz"))
    } else {
        None
    }
}

/// The newest release in GitHub's list (`GET /repos/{REPO}/releases`) that is newer than
/// `running`, not a draft, not `skip`, and has this computer's file with its signature.
pub fn newest(list: &Value, running: &Version, skip: Option<&Version>) -> Option<Release> {
    list.as_array()?
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let version = Version::parse(r["tag_name"].as_str()?)?;
            if version <= *running || Some(&version) == skip {
                return None;
            }
            let asset = asset_name(&version)?;
            let assets = r["assets"].as_array()?;
            let url = |name: &str| {
                assets.iter().find(|a| a["name"].as_str() == Some(name))?["browser_download_url"].as_str().map(str::to_owned)
            };
            Some(Release {
                url: url(&asset)?,
                sig_url: url(&format!("{asset}.sig"))?,
                asset,
                notes: r["body"].as_str().unwrap_or_default().to_owned(),
                page: r["html_url"].as_str().unwrap_or_default().to_owned(),
                version,
            })
        })
        .max_by(|a, b| a.version.cmp(&b.version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str, draft: bool, with_sig: bool) -> Value {
        let version = Version::parse(tag).unwrap();
        let asset = asset_name(&version).unwrap();
        let mut assets = vec![json!({"name": asset, "browser_download_url": format!("https://x/{asset}")})];
        if with_sig {
            assets.push(json!({"name": format!("{asset}.sig"), "browser_download_url": format!("https://x/{asset}.sig")}));
        }
        json!({"tag_name": tag, "draft": draft, "body": format!("notes of {tag}"), "html_url": format!("https://x/{tag}"), "assets": assets})
    }

    fn running() -> Version {
        Version::parse("0.1.0-alpha.1").unwrap()
    }

    #[test]
    fn the_newest_newer_release_is_taken() {
        let list = json!([
            release("v0.1.0-alpha.2", false, true),
            release("v0.1.0-alpha.3", false, true),
            release("v0.1.0-alpha.1", false, true)
        ]);
        let found = newest(&list, &running(), None).unwrap();
        assert_eq!(found.version.to_string(), "0.1.0-alpha.3");
        assert_eq!(found.notes, "notes of v0.1.0-alpha.3");
        assert!(found.sig_url.ends_with(".sig"));
    }

    #[test]
    fn drafts_unsigned_releases_and_the_skipped_version_are_passed_over() {
        let skip = Version::parse("0.1.0-alpha.4").unwrap();
        let list = json!([
            release("v0.1.0-alpha.2", false, true),
            release("v0.1.0-alpha.3", false, false),
            release("v0.1.0-alpha.4", false, true),
            release("v0.1.0-alpha.5", true, true),
        ]);
        assert_eq!(newest(&list, &running(), Some(&skip)).unwrap().version.to_string(), "0.1.0-alpha.2");
    }

    #[test]
    fn nothing_newer_is_none() {
        let list = json!([release("v0.1.0-alpha.1", false, true)]);
        assert_eq!(newest(&list, &running(), None), None);
        assert_eq!(newest(&json!({"message": "rate limited"}), &running(), None), None);
    }
}
