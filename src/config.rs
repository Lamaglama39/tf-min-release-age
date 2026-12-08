use anyhow::{Context, Result, bail};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::Deserialize;
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = ".tf-min-release-age.toml";

/// Contents of `.tf-min-release-age.toml`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Config {
    /// Minimum age of a release, e.g. `"7d"`.
    pub min_release_age: Option<String>,
    /// Releases published at or after this date/time are rejected.
    // TOMLでは日付をクォートなしで書けるため、文字列と日付型の両方を受け付ける
    pub exclude_newer: Option<toml::Value>,
    /// Provider addresses that are not checked.
    #[serde(default)]
    pub exclude: Vec<String>,
}

impl Config {
    /// Loads the config from `explicit`, or from the first `FILE_NAME` found in `dir` or its ancestors.
    pub fn load(explicit: Option<&Path>, dir: &Path) -> Result<Self> {
        let path = match explicit {
            Some(p) => Some(p.to_path_buf()),
            None => find(dir),
        };
        let Some(path) = path else {
            return Ok(Self::default());
        };
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    /// Returns the instant before which a release must have been published.
    /// When both settings are present, the earlier (stricter) one wins.
    pub fn cutoff(&self, now: DateTime<Utc>) -> Result<DateTime<Utc>> {
        let by_age = self
            .min_release_age
            .as_deref()
            .map(|s| parse_age(s).map(|d| now - d))
            .transpose()?;
        let by_date = self
            .exclude_newer
            .as_ref()
            .map(|v| match v {
                toml::Value::String(s) => parse_date(s),
                toml::Value::Datetime(d) => parse_date(&d.to_string()),
                other => bail!("exclude-newer must be a date, got {other}"),
            })
            .transpose()?;
        match (by_age, by_date) {
            (Some(a), Some(b)) => Ok(a.min(b)),
            (Some(c), None) | (None, Some(c)) => Ok(c),
            (None, None) => bail!(
                "neither min-release-age nor exclude-newer is set (use {FILE_NAME} or the CLI flags)"
            ),
        }
    }
}

fn find(dir: &Path) -> Option<PathBuf> {
    let dir = std::path::absolute(dir).ok()?;
    dir.ancestors()
        .map(|d| d.join(FILE_NAME))
        .find(|p| p.is_file())
}

/// Parses `"7d"`, `"12h"`, `"2w"` etc. A bare number means days.
pub fn parse_age(s: &str) -> Result<Duration> {
    let s = s.trim();
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let n: i64 = num
        .parse()
        .with_context(|| format!("invalid min-release-age {s:?}"))?;
    Ok(match unit.trim() {
        "s" => Duration::seconds(n),
        "m" => Duration::minutes(n),
        "h" => Duration::hours(n),
        "" | "d" => Duration::days(n),
        "w" => Duration::weeks(n),
        _ => bail!("invalid min-release-age {s:?} (use s, m, h, d or w)"),
    })
}

/// Parses an RFC 3339 timestamp or a `YYYY-MM-DD` date (midnight UTC).
pub fn parse_date(s: &str) -> Result<DateTime<Utc>> {
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Ok(d.to_utc());
    }
    let d = NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .with_context(|| format!("invalid exclude-newer {s:?} (use YYYY-MM-DD or RFC 3339)"))?;
    Ok(d.and_hms_opt(0, 0, 0).unwrap().and_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ages() {
        assert_eq!(parse_age("7d").unwrap(), Duration::days(7));
        assert_eq!(parse_age("3").unwrap(), Duration::days(3));
        assert_eq!(parse_age("12h").unwrap(), Duration::hours(12));
        assert_eq!(parse_age("2w").unwrap(), Duration::weeks(2));
        assert!(parse_age("7 days").is_err());
        assert!(parse_age("d").is_err());
    }

    #[test]
    fn cutoff_takes_the_stricter_setting() {
        let now = parse_date("2026-12-08T00:00:00Z").unwrap();
        let cfg: Config =
            toml::from_str("min-release-age = \"1d\"\nexclude-newer = 2026-12-05").unwrap();
        assert_eq!(cfg.cutoff(now).unwrap(), parse_date("2026-12-05").unwrap());
        let cfg: Config =
            toml::from_str("min-release-age = \"7d\"\nexclude-newer = \"2026-12-05\"").unwrap();
        assert_eq!(cfg.cutoff(now).unwrap(), parse_date("2026-12-01").unwrap());
        assert!(Config::default().cutoff(now).is_err());
    }

    #[test]
    fn rejects_unknown_keys() {
        assert!(toml::from_str::<Config>("minimum-release-age = \"7d\"").is_err());
    }
}
