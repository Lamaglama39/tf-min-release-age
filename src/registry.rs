//! Fetches provider release dates from the public Terraform Registry.

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use semver::Version;
use serde::Deserialize;

pub struct Release {
    pub version: Version,
    pub published_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct Response {
    #[serde(default)]
    included: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    attributes: Attributes,
}

#[derive(Deserialize)]
struct Attributes {
    version: String,
    #[serde(rename = "published-at")]
    published_at: DateTime<Utc>,
}

/// Lists every release of `addr` (e.g. `registry.terraform.io/hashicorp/aws`).
pub fn releases(addr: &str) -> Result<Vec<Release>> {
    let Some(("registry.terraform.io", path)) = addr.split_once('/') else {
        bail!("{addr}: only registry.terraform.io is supported; add it to `exclude` to skip it");
    };
    // テストでモックサーバーに向けるため、接続先を環境変数で差し替えられるようにする
    let base = std::env::var("TF_MIN_RELEASE_AGE_REGISTRY_URL")
        .unwrap_or_else(|_| "https://registry.terraform.io".into());
    // v1 API には公開日がないので v2 API を使う
    let url = format!("{base}/v2/providers/{path}?include=provider-versions");
    let resp: Response = ureq::get(&url)
        .call()
        .and_then(|mut r| r.body_mut().read_json())
        .with_context(|| format!("fetching {url}"))?;
    Ok(resp
        .included
        .into_iter()
        // semver でないバージョンは Terraform も選べないので読み飛ばす
        .filter_map(|i| {
            Some(Release {
                version: Version::parse(&i.attributes.version).ok()?,
                published_at: i.attributes.published_at,
            })
        })
        .collect())
}
