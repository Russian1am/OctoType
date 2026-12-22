//! Release policy and blocking work. Only the GTK adapter schedules these jobs.
mod github;
mod http;
mod install;
mod signature;

pub use github::{Offer, Update, check};
pub use install::{INSTALLED, Paths, install};
pub use signature::verify_release;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const REPO: &str = env!("CARGO_PKG_REPOSITORY");
const MAX_PACKAGE: u64 = 64 * 1024 * 1024;
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Unable to reach GitHub. Check your connection.")]
    Network,
    #[error("The request timed out.")]
    Timeout,
    #[error("GitHub rate limit reached. Try again later.")]
    RateLimit,
    #[error("GitHub denied access to the requested file or release (HTTP 403).")]
    Forbidden,
    #[error("GitHub returned HTTP {0}.")]
    Http(u32),
    #[error("Invalid release data or download address.")]
    Invalid,
    #[error("Invalid release version.")]
    Version,
    #[error("No compatible signed package is available.")]
    Missing,
    #[error(
        "This build is managed outside the Debian installer. Update it from its original source."
    )]
    Unsupported,
    #[error("The release signature could not be verified.")]
    Signature,
    #[error("The downloaded file failed its SHA-256 check.")]
    Checksum,
    #[error("The download size is invalid or the transfer was interrupted.")]
    Size,
    #[error("Download cancelled.")]
    Cancelled,
    #[error("Another update is in progress.")]
    Busy,
    #[error("Insufficient disk space.")]
    Space,
    #[error("Permission denied. Check cache and data directory permissions.")]
    Permission,
    #[error("Could not save the update.")]
    File,
    #[error("Database backup failed. Installation stopped.")]
    Backup,
    #[error("This package is incompatible with your system or installed version.")]
    Incompatible,
    #[error("PackageKit could not finish the installation. Check your package manager.")]
    Installation,
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Self::Space,
            std::io::ErrorKind::PermissionDenied => Self::Permission,
            _ => Self::File,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    Current,
    Available,
    Manual,
    Downloading,
    Verifying,
    Installing,
    RestartRequired,
    Cancelled,
    Failed,
}
impl Phase {
    pub fn transition(&mut self, next: Self) -> bool {
        use Phase::*;
        match (*self, next) {
            (Idle | Current | Failed | Available | Manual | Cancelled, Checking)
            | (Checking, Current | Available | Manual | Failed)
            | (Available | Cancelled | Failed, Downloading)
            | (Downloading, Verifying | Failed | Cancelled)
            | (Verifying, Installing | Failed | Cancelled)
            | (Installing, RestartRequired | Failed) => {
                *self = next;
                true
            }
            _ => false,
        }
    }
}
#[derive(Default)]
pub struct Transfer {
    cancelled: AtomicBool,
    bytes: AtomicU64,
}
impl Transfer {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release)
    }
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    fn ensure_active(&self) -> Result<()> {
        if self.cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
    pub fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }
}
#[cfg(test)]
pub(crate) mod tests;
