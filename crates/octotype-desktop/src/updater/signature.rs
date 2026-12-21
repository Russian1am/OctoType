use super::*;
use semver::Version;
use sha2::{Digest, Sha256};
use sigstore_trust_root::{SigstoreInstance, TrustedRoot};
use sigstore_verify::{VerificationPolicy, types::Bundle};
use std::io::Read;

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub version: String,
    pub architecture: String,
    pub filename: String,
    pub size: Option<u64>,
    pub sha256: String,
}
pub(super) fn filename(version: &Version, arch: &str) -> String {
    format!("octotype_{version}_{arch}.deb")
}

impl Manifest {
    pub fn parse(bytes: &[u8], version: &Version, arch: &str) -> Result<Self> {
        let m: Self = serde_json::from_slice(bytes).map_err(|_| Error::Invalid)?;
        if m.version != version.to_string()
            || m.architecture != arch
            || m.filename != filename(version, arch)
            || m.sha256.len() != 64
            || !m
                .sha256
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            return Err(Error::Invalid);
        }
        if m.size.is_some_and(|s| !(1..=MAX_PACKAGE).contains(&s)) {
            return Err(Error::Size);
        }
        Ok(m)
    }
    pub fn authenticate(
        bytes: &[u8],
        bundle: &[u8],
        tag: &str,
        version: &Version,
        arch: &str,
    ) -> Result<Self> {
        let bundle: Bundle = serde_json::from_slice(bundle).map_err(|_| Error::Signature)?;
        let trusted = TrustedRoot::from_embedded(SigstoreInstance::PublicGood)
            .map_err(|_| Error::Signature)?;
        let identity = format!("{REPO}/.github/workflows/release.yml@refs/tags/{tag}");
        let policy =
            VerificationPolicy::new(identity, "https://token.actions.githubusercontent.com");
        sigstore_verify::verify(bytes, &bundle, &policy, &trusted).map_err(|_| Error::Signature)?;
        eprintln!("Update · verified Sigstore signature for {tag}");
        Self::parse(bytes, version, arch)
    }
    pub fn verify(&self, mut input: impl Read) -> Result<()> {
        let mut digest = Sha256::new();
        let n = std::io::copy(&mut input.by_ref().take(MAX_PACKAGE + 1), &mut digest)?;
        if n == 0 || n > MAX_PACKAGE || self.size.is_some_and(|len| len != n) {
            return Err(Error::Size);
        }
        if format!("{:x}", digest.finalize()) != self.sha256 {
            return Err(Error::Checksum);
        }
        eprintln!("Update · SHA-256 verified");
        Ok(())
    }
}

// Used by the release pipeline before uploading any artifacts.
pub fn verify_release(manifest: &[u8], signature: &[u8], file: &std::path::Path) -> Result<()> {
    let version = Version::parse(VERSION).map_err(|_| Error::Version)?;
    let m = Manifest::authenticate(
        manifest,
        signature,
        &format!("v{version}"),
        &version,
        github::architecture(std::env::consts::ARCH)?,
    )?;
    if file.file_name().and_then(|f| f.to_str()) != Some(m.filename.as_str()) {
        return Err(Error::Invalid);
    }
    m.verify(std::fs::File::open(file)?)
}
