//! Helpers shared by the integration tests: a mock Terraform Registry and a way to run the binary.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

/// A Terraform Registry v2 response body listing `(version, published-at)` pairs.
pub fn provider_json(releases: &[(&str, &str)]) -> String {
    let included: Vec<_> = releases
        .iter()
        .enumerate()
        .map(|(i, (v, published))| {
            serde_json::json!({
                "type": "provider-versions",
                "id": i.to_string(),
                "attributes": {"version": v, "published-at": published, "tag": format!("v{v}")},
            })
        })
        .collect();
    serde_json::json!({"data": {"type": "providers", "id": "1"}, "included": included}).to_string()
}

/// The real registry response for `hashicorp/null`, recorded on 2026-12-08.
/// Newest releases: 3.2.4-alpha.2 (2025-03-27), 3.2.4 (2025-04-22), 3.3.0 (2026-05-13T08:16:04Z),
/// 3.3.1 (2026-08-14), 3.3.2 (2026-09-10).
pub fn real_null_json() -> String {
    std::fs::read_to_string(fixture("registry-hashicorp-null.json")).unwrap()
}

/// A lock file written by `terraform init` for local 2.9.0, null 3.3.0 and random 3.8.1.
pub fn real_lock_file() -> String {
    std::fs::read_to_string(fixture("terraform.lock.hcl")).unwrap()
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// Starts a mock registry on localhost and returns its base URL.
/// `providers` maps `namespace/type` to a response body; anything else gets a 404.
pub fn registry(providers: &[(&str, String)]) -> String {
    let routes: HashMap<String, String> = providers
        .iter()
        .map(|(p, body)| {
            (
                format!("/v2/providers/{p}?include=provider-versions"),
                body.clone(),
            )
        })
        .collect();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            if reader.read_line(&mut request).is_err() {
                continue;
            }
            let mut header = String::new();
            while reader.read_line(&mut header).unwrap_or(0) > 2 {
                header.clear();
            }
            let path = request.split_whitespace().nth(1).unwrap_or_default();
            let (status, body) = match routes.get(path) {
                Some(body) => ("200 OK", body.as_str()),
                None => ("404 Not Found", r#"{"errors":["Not Found"]}"#),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    url
}

/// Creates an empty directory for one test, outside the repository so no config file leaks in.
pub fn workdir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("tf-min-release-age-tests")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes `content` to `dir/rel`, creating parent directories.
pub fn write(dir: &Path, rel: &str, content: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

pub fn read(dir: &Path, rel: &str) -> String {
    std::fs::read_to_string(dir.join(rel)).unwrap()
}

pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Runs the binary in `cwd` against the registry at `registry`.
pub fn run(cwd: &Path, registry: &str, args: &[&str]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_tf-min-release-age"))
        .args(args)
        .current_dir(cwd)
        .env("TF_MIN_RELEASE_AGE_REGISTRY_URL", registry)
        .output()
        .unwrap();
    Run {
        code: out.status.code().unwrap(),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}
