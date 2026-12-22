use super::{
    http::{Http, Source},
    signature::{Manifest, filename},
    *,
};
use semver::Version;
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    published_at: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: Option<u64>,
    digest: Option<String>,
    state: String,
}
// Knowing a version is not authorization to install it. Only a verified
// manifest can produce the Offer required by install().
#[derive(Debug)]
pub enum Update {
    Automatic(Arc<Offer>),
    Manual { version: Version, reason: Error },
}

impl Update {
    pub fn version(&self) -> String {
        match self {
            Self::Automatic(offer) => offer.version().to_owned(),
            Self::Manual { version, .. } => version.to_string(),
        }
    }
}

#[derive(Debug)]
pub struct Offer {
    pub(super) package: Manifest,
    pub(super) url: String,
    pub name: String,
    pub published: String,
    pub notes: String,
}
impl Offer {
    pub fn version(&self) -> &str {
        &self.package.version
    }
    pub fn size(&self) -> Option<u64> {
        self.package.size
    }
}
pub(super) fn architecture(arch: &str) -> Result<&'static str> {
    match arch {
        "x86_64" => Ok("amd64"),
        "aarch64" => Ok("arm64"),
        _ => Err(Error::Unsupported),
    }
}

pub(super) fn newer(current: &str, tag: &str) -> Result<Option<Version>> {
    let current = Version::parse(current).map_err(|_| Error::Version)?;
    let version =
        Version::parse(tag.strip_prefix('v').unwrap_or(tag)).map_err(|_| Error::Version)?;
    Ok((version.pre.is_empty() && version.cmp_precedence(&current).is_gt()).then_some(version))
}
impl Release {
    fn asset(&self, name: &str, limit: u64) -> Result<&Asset> {
        let mut assets = self.assets.iter().filter(|a| a.name == name);
        let a = assets.next().ok_or(Error::Missing)?;
        if assets.next().is_some()
            || a.state != "uploaded"
            || a.browser_download_url
                != format!("{REPO}/releases/download/{}/{name}", self.tag_name)
        {
            return Err(Error::Invalid);
        }
        if a.size.is_some_and(|s| s == 0 || s > limit) {
            return Err(Error::Size);
        }
        Ok(a)
    }
}
pub fn check(cache: &std::path::Path) -> Result<Option<Update>> {
    install::recover(cache);
    eprintln!("Update · checking stable releases for {VERSION}");
    lookup(&Http, VERSION, || {
        let arch = architecture(std::env::consts::ARCH)?;
        install::supported(arch)?;
        Ok(arch)
    })
}

pub(super) fn lookup(
    source: &impl Source,
    current: &str,
    target: impl FnOnce() -> Result<&'static str>,
) -> Result<Option<Update>> {
    let project = REPO
        .strip_prefix("https://github.com/")
        .ok_or(Error::Invalid)?;
    let data = source.metadata(
        &format!("https://api.github.com/repos/{project}/releases/latest"),
        1024 * 1024,
    )?;
    let r: Release = serde_json::from_slice(&data).map_err(|_| Error::Invalid)?;
    if r.draft || r.prerelease {
        return Ok(None);
    }
    let Some(version) = newer(current, &r.tag_name)? else {
        return Ok(None);
    };
    eprintln!("Update · stable release {version}");
    let result = target().and_then(|arch| verified_offer(source, r, &version, arch));
    Ok(Some(match result {
        Ok(offer) => Update::Automatic(Arc::new(offer)),
        Err(reason) => {
            eprintln!("Update · automatic update to {version} unavailable: {reason}");
            Update::Manual { version, reason }
        }
    }))
}

fn verified_offer(
    source: &impl Source,
    r: Release,
    version: &Version,
    arch: &str,
) -> Result<Offer> {
    let file = filename(version, arch);
    let deb = r.asset(&file, MAX_PACKAGE)?;
    let manifest = r.asset(&format!("{file}.json"), 4096)?;
    let signature = r.asset(&format!("{file}.sigstore.json"), 128 * 1024)?;
    let mut package = Manifest::authenticate(
        &source.metadata(&manifest.browser_download_url, 4096)?,
        &source.metadata(&signature.browser_download_url, 128 * 1024)?,
        &r.tag_name,
        version,
        arch,
    )?;
    if let (Some(a), Some(b)) = (package.size, deb.size)
        && a != b
    {
        return Err(Error::Size);
    }
    package.size = package.size.or(deb.size);
    if deb
        .digest
        .as_ref()
        .is_some_and(|s| s != &format!("sha256:{}", package.sha256))
    {
        return Err(Error::Checksum);
    }
    eprintln!("Update · compatible package for {arch}");
    Ok(Offer {
        package,
        url: deb.browser_download_url.clone(),
        name: r
            .name
            .unwrap_or_default()
            .replace('\0', "")
            .chars()
            .take(100)
            .collect(),
        published: r.published_at.replace('\0', "").chars().take(10).collect(),
        notes: r
            .body
            .unwrap_or_default()
            .replace('\0', "")
            .chars()
            .take(12000)
            .collect(),
    })
}
