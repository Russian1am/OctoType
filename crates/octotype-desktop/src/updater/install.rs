use super::{
    http::{Http, Source},
    *,
};
use std::{
    fs::{self, File},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const INSTALLED: &str = "/usr/lib/octotype/octotype";
const PKCON: &str = "/usr/bin/pkcon";
pub struct Paths {
    pub data: PathBuf,
    pub cache: PathBuf,
}

fn installed(version: &str, arch: &str) -> bool {
    Command::new("/usr/bin/dpkg-query")
        .args(["-W", "-f=${Status} ${Version} ${Architecture}", "octotype"])
        .output()
        .is_ok_and(|r| {
            r.status.success()
                && r.stdout == format!("install ok installed {version} {arch}").as_bytes()
        })
}

pub(super) fn supported(arch: &str) -> Result<()> {
    if cfg!(debug_assertions)
        || std::env::current_exe()?.as_path() != Path::new(INSTALLED)
        || ["APPIMAGE", "FLATPAK_ID", "SNAP"]
            .iter()
            .any(|k| std::env::var_os(k).is_some())
        || Path::new("/.flatpak-info").exists()
        || !Path::new(PKCON).is_file()
        || !installed(VERSION, arch)
    {
        return Err(Error::Unsupported);
    }
    Ok(())
}

fn lock_and_clean(cache: &Path) -> Result<(File, PathBuf)> {
    // One locked, private directory per user. Do not follow a substituted
    // directory or a partial file left behind after an interrupted transfer.
    let root = cache.join("updates");
    match fs::DirBuilder::new().mode(0o700).create(&root) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
        _ => (),
    }
    let metadata = root.symlink_metadata()?;
    if !metadata.is_dir()
        || metadata.mode() & 0o077 != 0
        || metadata.uid() != fs::metadata("/proc/self")?.uid()
    {
        return Err(Error::Permission);
    }
    let guard = File::open(&root)?;
    guard.try_lock().map_err(|_| Error::Busy)?;
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if entry
            .file_name()
            .as_encoded_bytes()
            .starts_with(b"partial-")
            && entry.file_type()?.is_dir()
        {
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok((guard, root))
}

pub(super) fn recover(cache: &Path) {
    if cache.join("updates").is_dir()
        && let Err(e) = lock_and_clean(cache)
    {
        eprintln!("Update · cache cleanup skipped: {e}");
    }
}

pub(super) fn workspace(cache: &Path) -> Result<(File, tempfile::TempDir)> {
    let (guard, root) = lock_and_clean(cache)?;
    Ok((
        guard,
        tempfile::Builder::new()
            .prefix("partial-")
            .tempdir_in(root)?,
    ))
}

pub(super) struct Verified<'a> {
    path: &'a Path,
    package: &'a signature::Manifest,
}

impl Verified<'_> {
    pub(super) fn validate_deb(&self) -> Result<()> {
        let m = self.package;
        let output = Command::new("/usr/bin/dpkg-deb")
            .args([
                "--show",
                "--showformat=${Package} ${Version} ${Architecture}",
            ])
            .arg(self.path)
            .output()
            .map_err(|_| Error::Incompatible)?;
        if !output.status.success()
            || output.stdout != format!("octotype {} {}", m.version, m.architecture).as_bytes()
        {
            return Err(Error::Incompatible);
        }
        // Ask apt's dependency resolver about ABI and runtime requirements.
        let ok = Command::new("/usr/bin/apt-get")
            .args(["--simulate", "--no-remove", "install"])
            .arg(self.path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Err(Error::Incompatible);
        }
        Ok(())
    }
    fn handoff(&self) -> Result<()> {
        let m = self.package;
        if !installed(VERSION, &m.architecture) {
            return Err(Error::Incompatible);
        }
        // PackageKit owns authorization, package database locks and installation.
        // Never run the downloaded file, request sudo or force a downgrade.
        let result = Command::new(PKCON)
            .args(["--noninteractive", "install-local"])
            .arg(self.path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if result.is_ok_and(|s| s.success()) && installed(&m.version, &m.architecture) {
            Ok(())
        } else {
            Err(Error::Installation)
        }
    }
}

pub fn install(offer: &Offer, paths: &Paths, job: &Transfer, emit: impl Fn(Phase)) -> Result<()> {
    if github::newer(VERSION, offer.version())?.is_none() {
        return Err(Error::Incompatible);
    }
    supported(&offer.package.architecture)?;
    stage(offer, paths, job, &Http, &emit, |verified| {
        verified.validate_deb()?;
        job.ensure_active()?;
        octotype_storage::snapshot(&paths.data.join("octotype.db")).map_err(|_| Error::Backup)?;
        job.ensure_active()?;
        emit(Phase::Installing);
        eprintln!("Update · requesting PackageKit installation");
        verified.handoff()?;
        eprintln!("Update · installed {}", offer.version());
        Ok(())
    })
}

pub(super) fn stage(
    offer: &Offer,
    paths: &Paths,
    job: &Transfer,
    source: &impl Source,
    emit: &impl Fn(Phase),
    finish: impl FnOnce(Verified<'_>) -> Result<()>,
) -> Result<()> {
    let (_guard, dir) = workspace(&paths.cache)?;
    let path = dir.path().join("octotype.deb");
    let mut file = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)?;
    eprintln!("Update · downloading {}", offer.version());
    source.download(
        &offer.url,
        &mut file,
        job,
        offer.size().unwrap_or(MAX_PACKAGE),
    )?;
    job.ensure_active()?;
    file.sync_all()?;
    drop(file);
    emit(Phase::Verifying);
    eprintln!("Update · download complete");
    offer.package.verify(File::open(&path)?)?;
    job.ensure_active()?;
    finish(Verified {
        path: &path,
        package: &offer.package,
    })
}
