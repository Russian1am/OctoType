use super::*;
use curl::easy::Easy;
use std::{cell::Cell, io::Write, time::Duration};

pub(super) trait Source {
    fn metadata(&self, url: &str, limit: u64) -> Result<Vec<u8>>;
    fn download(
        &self,
        url: &str,
        out: &mut dyn Write,
        transfer: &Transfer,
        limit: u64,
    ) -> Result<()>;
}
pub(super) struct Http;

fn valid_url(url: &str) -> bool {
    [
        "https://api.github.com/",
        "https://github.com/",
        "https://release-assets.githubusercontent.com/",
        "https://objects.githubusercontent.com/",
    ]
    .iter()
    .any(|prefix| url.starts_with(prefix))
        && url.len() <= 8192
        && url.bytes().all(|c| c.is_ascii_graphic() && c != b'\\')
}
fn network(e: curl::Error) -> Error {
    if e.is_operation_timedout() {
        Error::Timeout
    } else if e.is_partial_file() || e.is_filesize_exceeded() {
        Error::Size
    } else {
        Error::Network
    }
}
impl Http {
    // libcurl never follows redirects itself. Validate each destination before
    // opening a new connection, and never write error pages to the package.
    pub(super) fn get(
        url: &str,
        mut out: impl Write,
        limit: u64,
        job: &Transfer,
        timeout: Duration,
    ) -> Result<()> {
        let mut url = url.to_owned();
        for _ in 0..=3 {
            job.ensure_active()?;
            let allowed = valid_url(&url);
            #[cfg(test)]
            let allowed = allowed || url.starts_with("http://127.0.0.1:");
            if !allowed {
                return Err(Error::Invalid);
            }
            let mut client = Easy::new();
            client.url(&url).map_err(network)?;
            client
                .useragent(concat!("OctoType/", env!("CARGO_PKG_VERSION")))
                .map_err(network)?;
            client
                .connect_timeout(Duration::from_secs(4))
                .map_err(network)?;
            client.timeout(timeout).map_err(network)?;
            client.ssl_verify_peer(true).map_err(network)?;
            client.ssl_verify_host(true).map_err(network)?;
            client.progress(true).map_err(network)?;
            client.max_filesize(limit).map_err(network)?;
            let status = Cell::new(0u32);
            let mut limited = false;
            let mut written = 0u64;
            let mut problem = None;
            let result = {
                let mut t = client.transfer();
                t.header_function(|line| {
                    if line.starts_with(b"HTTP/") {
                        limited = false;
                        status.set(
                            std::str::from_utf8(line)
                                .ok()
                                .and_then(|s| s.split_ascii_whitespace().nth(1)?.parse().ok())
                                .unwrap_or_default(),
                        );
                    } else if let Some((name, value)) = std::str::from_utf8(line)
                        .ok()
                        .and_then(|line| line.split_once(':'))
                    {
                        limited |= (name.eq_ignore_ascii_case("x-ratelimit-remaining")
                            && value.trim() == "0")
                            || name.eq_ignore_ascii_case("retry-after");
                    }
                    true
                })
                .map_err(network)?;
                t.progress_function(|_, _, _, _| !job.cancelled())
                    .map_err(network)?;
                t.write_function(|chunk| {
                    if status.get() != 200 {
                        return Ok(chunk.len());
                    }
                    if job.cancelled() {
                        return Ok(0);
                    }
                    written += chunk.len() as u64;
                    if written > limit {
                        problem = Some(Error::Size);
                        return Ok(0);
                    }
                    if let Err(e) = out.write_all(chunk) {
                        problem = Some(e.into());
                        return Ok(0);
                    }
                    job.bytes.store(written, Ordering::Relaxed);
                    Ok(chunk.len())
                })
                .map_err(network)?;
                t.perform()
            };
            job.ensure_active()?;
            if let Some(e) = problem {
                return Err(e);
            }
            // An error page can be larger than the requested manifest.
            // Report the HTTP error even if libcurl rejected that body.
            let code = client.response_code().map_err(network)?;
            match code {
                429 => return Err(Error::RateLimit),
                403 if limited => return Err(Error::RateLimit),
                403 => return Err(Error::Forbidden),
                _ => result.map_err(network)?,
            }
            match code {
                200 => return Ok(()),
                301 | 302 | 303 | 307 | 308 => {
                    url = client
                        .redirect_url()
                        .map_err(network)?
                        .ok_or(Error::Invalid)?
                        .to_owned()
                }
                code => return Err(Error::Http(code)),
            }
        }
        Err(Error::Invalid)
    }
}
impl Source for Http {
    fn metadata(&self, url: &str, limit: u64) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        for attempt in 0..=1 {
            data.clear();
            match Self::get(
                url,
                &mut data,
                limit,
                &Transfer::default(),
                Duration::from_secs(10),
            ) {
                Err(Error::Http(500..=599) | Error::Network) if attempt == 0 => {
                    std::thread::sleep(Duration::from_millis(350))
                }
                result => return result.map(|_| data),
            }
        }
        Err(Error::Network)
    }
    fn download(&self, url: &str, out: &mut dyn Write, job: &Transfer, limit: u64) -> Result<()> {
        Self::get(url, out, limit, job, Duration::from_secs(180))
    }
}
