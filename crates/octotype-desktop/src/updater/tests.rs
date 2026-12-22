use super::{
    github::{architecture, lookup, newer},
    http::{Http, Source},
    signature::Manifest,
    *,
};
use semver::Version;
use serde_json::json;
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::Duration,
};

#[test]
fn stable_versions_only() {
    for (current, next, expected) in [
        ("1.9.0", "v1.10.0", true),
        ("1.0.0", "2.0.0", true),
        ("1.0.0", "1.0.1", true),
        ("1.0.0", "1.0.0", false),
        ("1.0.0", "1.0.0+build", false),
        ("2.0.0", "1.0.0", false),
        ("1.0.0", "v2.0.0-beta.3", false),
        ("1.0.0", "v2.0.0-rc.2", false),
        ("1.0.0-rc.1", "v1.0.0", true),
    ] {
        assert_eq!(newer(current, next).unwrap().is_some(), expected)
    }
    for tag in ["v2", "vv2.3.4", "../1.0.0", "2.0.0/a", ""] {
        assert!(newer("1.0.0", tag).is_err())
    }
    assert_eq!(architecture("x86_64").unwrap(), "amd64");
    assert_eq!(architecture("aarch64").unwrap(), "arm64");
    assert!(architecture("i686").is_err());
}
#[test]
fn no_second_check_download_or_premature_install() {
    use Phase::*;
    let mut phase = Idle;
    assert!(!phase.transition(Downloading));
    for next in [
        Checking,
        Available,
        Downloading,
        Cancelled,
        Downloading,
        Verifying,
        Installing,
        RestartRequired,
    ] {
        assert!(phase.transition(next));
        assert!(!phase.transition(next));
        if matches!(
            next,
            Checking | Downloading | Verifying | Installing | RestartRequired
        ) {
            assert!(!phase.transition(Checking))
        }
        if next == Downloading {
            assert!(!phase.transition(Installing))
        }
    }
}

pub(crate) fn offer() -> Offer {
    Offer {
        package: Manifest {
            version: "1.2.3".into(),
            architecture: "amd64".into(),
            filename: "octotype_1.2.3_amd64.deb".into(),
            size: Some(3),
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        },
        url: String::new(),
        name: "OctoType".into(),
        notes: "<b>Untrusted</b>".into(),
        published: "2026-01-01".into(),
    }
}
fn manifest() -> serde_json::Value {
    let m = offer().package;
    json!({"filename":m.filename,"version":m.version,"size":3,"architecture":"amd64","sha256":m.sha256})
}
#[test]
fn manifest_is_bound_to_release_and_platform() {
    let v = Version::new(1, 2, 3);
    let mut doc = manifest();
    let data = doc.to_string();
    let m = Manifest::parse(data.as_bytes(), &v, "amd64").unwrap();
    m.verify(&b"abc"[..]).unwrap();
    assert!(matches!(m.verify(&b"abz"[..]), Err(Error::Checksum)));
    assert!(matches!(m.verify(&b"ab"[..]), Err(Error::Size)));
    assert!(Manifest::parse(data.as_bytes(), &v, "arm64").is_err());
    assert!(Manifest::parse(data.as_bytes(), &Version::new(2, 0, 0), "amd64").is_err());
    assert!(matches!(
        Manifest::authenticate(data.as_bytes(), b"{}", "v1.2.3", &v, "amd64"),
        Err(Error::Signature)
    ));
    for file in [
        "../bad.deb",
        "/tmp/bad.deb",
        "bad.rpm",
        "octotype_1.2.3_amd64.deb/..",
    ] {
        doc["filename"] = json!(file);
        assert!(Manifest::parse(doc.to_string().as_bytes(), &v, "amd64").is_err());
    }
    let mut doc = manifest();
    doc["size"] = json!(MAX_PACKAGE + 1);
    assert!(Manifest::parse(doc.to_string().as_bytes(), &v, "amd64").is_err())
}

fn server(responses: Vec<String>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for response in responses {
            let (mut client, _) = listener.accept().unwrap();
            let _ = client.read(&mut [0u8; 2048]);
            if response.is_empty() {
                std::thread::sleep(Duration::from_millis(250))
            }
            let _ = client.write_all(response.as_bytes());
        }
    });
    url
}
fn response(status: u32, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} Status\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}
#[test]
fn http_errors_retry_bounds_cancel_and_redirect() {
    let get = |response: String| Http.get_test(&server(vec![response]));
    assert!(matches!(
        get(response(403, "Access denied")),
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        get(response(429, "Too many requests")),
        Err(Error::RateLimit)
    ));
    for header in ["x-ratelimit-remaining: 0", "Retry-After: 30"] {
        let reply = format!("HTTP/1.1 403 Forbidden\r\n{header}\r\nContent-Length: 0\r\n\r\n");
        assert!(matches!(get(reply), Err(Error::RateLimit)));
    }
    for status in [404, 500] {
        assert!(matches!(get(response(status,"")),Err(Error::Http(code)) if code==status))
    }
    assert!(matches!(get(String::new()), Err(Error::Timeout)));
    assert!(matches!(
        get(response(200, "excess bytes")),
        Err(Error::Size)
    ));
    assert!(matches!(
        get("HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nx".into()),
        Err(Error::Size)
    ));
    assert!(matches!(
        get("HTTP/1.1 302 Found\r\nLocation: http://github.com/x\r\n\r\n".into()),
        Err(Error::Invalid)
    ));
    let url = server(vec![response(500, ""), response(200, "retry")]);
    assert_eq!(Http.metadata(&url, 8).unwrap(), b"retry");
    assert!(matches!(Http.get_test(&url), Err(Error::Network)));
    for url in [
        "http://github.com/",
        "https://github.com.evil.invalid/",
        "file:///tmp/x",
        "https://github.com@localhost/",
    ] {
        assert!(matches!(Http.get_test(url), Err(Error::Invalid)))
    }
    let cancel = Transfer::default();
    cancel.cancel();
    assert!(matches!(
        Http.download(&url, &mut Vec::new(), &cancel, 3),
        Err(Error::Cancelled)
    ));
}
impl Http {
    fn get_test(&self, url: &str) -> Result<()> {
        Self::get(
            url,
            Vec::new(),
            8,
            &Transfer::default(),
            Duration::from_millis(150),
        )
    }
}

struct Mock(String);
impl Source for Mock {
    fn metadata(&self, url: &str, limit: u64) -> Result<Vec<u8>> {
        if url.ends_with("/latest") {
            Http.metadata(&self.0, limit)
        } else if url.ends_with(".sigstore.json") {
            Ok(b"{}".to_vec())
        } else {
            Ok(manifest().to_string().into_bytes())
        }
    }
    fn download(&self, _: &str, out: &mut dyn Write, job: &Transfer, limit: u64) -> Result<()> {
        Http.download(&self.0, out, job, limit)
    }
}
#[test]
fn github_release_selection() {
    let read = |s: String| {
        lookup(&Mock(server(vec![response(200, &s)])), "1.0.0", || {
            Ok("amd64")
        })
    };
    let mut data = json!({"name":"OctoType","body":"notes","published_at":"2026-01-01","tag_name":"v1.0.0","draft":false,"prerelease":false,"assets":[]});
    assert!(read(data.to_string()).unwrap().is_none());
    assert!(matches!(read("not json".into()), Err(Error::Invalid)));
    data["tag_name"] = json!("v1.2.3");
    for flag in ["draft", "prerelease"] {
        data[flag] = json!(true);
        assert!(read(data.to_string()).unwrap().is_none());
        data[flag] = json!(false);
    }
    assert!(matches!(
        read(data.to_string()),
        Ok(Some(Update::Manual {
            reason: Error::Missing,
            ..
        }))
    ));
    for suffix in ["", ".json", ".sigstore.json"] {
        let name = format!("{}{suffix}", offer().package.filename);
        data["assets"].as_array_mut().unwrap().push(json!({"name":name,"browser_download_url":format!("{REPO}/releases/download/v1.2.3/{name}"),"state":"uploaded","size":3}));
    }
    assert!(matches!(
        read(data.to_string()),
        Ok(Some(Update::Manual {
            reason: Error::Signature,
            ..
        }))
    ));
    // A GitHub API success does not imply the asset host is accessible.
    struct Limited<'a>(&'a serde_json::Value, &'a str);
    impl Source for Limited<'_> {
        fn metadata(&self, url: &str, _: u64) -> Result<Vec<u8>> {
            if url.ends_with("/latest") {
                return Ok(self.0.to_string().into_bytes());
            }
            if url.ends_with(self.1) {
                return Err(Error::RateLimit);
            }
            assert!(url.ends_with(".deb.json"));
            Ok(manifest().to_string().into_bytes())
        }
        fn download(&self, _: &str, _: &mut dyn Write, _: &Transfer, _: u64) -> Result<()> {
            panic!("a failed check must not download a package")
        }
    }
    for suffix in [".deb.json", ".sigstore.json"] {
        let result = lookup(&Limited(&data, suffix), "1.0.0", || Ok("amd64")).unwrap();
        assert!(
            matches!(result, Some(Update::Manual{version, reason:Error::RateLimit}) if version==Version::new(1,2,3))
        );
    }
    let unsupported = lookup(&Limited(&data, ""), "1.0.0", || Err(Error::Unsupported)).unwrap();
    assert!(
        matches!(unsupported,Some(Update::Manual{version,reason:Error::Unsupported}) if version==Version::new(1,2,3))
    );
    data["assets"][0]["browser_download_url"] = json!("https://github.com/other/bad.deb");
    assert!(matches!(
        read(data.to_string()),
        Ok(Some(Update::Manual {
            reason: Error::Invalid,
            ..
        }))
    ));
}

#[test]
fn partial_cleanup_locking_and_installer_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = Paths {
        cache: tmp.path().into(),
        data: tmp.path().into(),
    };
    let root = tmp.path().join("updates");
    let (lock, partial) = install::workspace(&paths.cache).unwrap();
    assert!(matches!(install::workspace(&paths.cache), Err(Error::Busy)));
    let abandoned = partial.keep();
    std::fs::write(abandoned.join("octotype.deb"), "truncated").unwrap();
    drop(lock);
    let run = |bytes: &str| {
        install::stage(
            &offer(),
            &paths,
            &Transfer::default(),
            &Mock(server(vec![response(200, bytes)])),
            &|_| {},
            |verified| {
                assert!(matches!(verified.validate_deb(), Err(Error::Incompatible)));
                Err(Error::Installation)
            },
        )
    };
    assert!(matches!(run("bad"), Err(Error::Checksum)));
    assert!(!abandoned.exists());
    assert!(matches!(run("abc"), Err(Error::Installation)));
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    std::fs::remove_dir(&root).unwrap();
    std::os::unix::fs::symlink(tmp.path(), &root).unwrap();
    assert!(matches!(
        install::workspace(&paths.cache),
        Err(Error::Permission)
    ));
}

pub(crate) fn simulated_progress(job: &Transfer, bytes: u64) {
    job.bytes.store(bytes, Ordering::Relaxed)
}
pub(crate) fn cancelled(job: &Transfer) -> bool {
    job.cancelled()
}

#[test]
fn cancel_during_transfer_and_write_errors_stop_download() {
    struct Sink<'a>(&'a Transfer, bool);
    impl Write for Sink<'_> {
        fn write(&mut self, chunk: &[u8]) -> std::io::Result<usize> {
            if self.1 {
                return Err(std::io::ErrorKind::StorageFull.into());
            }
            self.0.cancel();
            Ok(chunk.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    for full in [false, true] {
        let job = Transfer::default();
        let r = Http.download(
            &server(vec![response(200, "abc")]),
            &mut Sink(&job, full),
            &job,
            4,
        );
        if full {
            assert!(matches!(r, Err(Error::Space)))
        } else {
            assert!(matches!(r, Err(Error::Cancelled)))
        }
    }
}
