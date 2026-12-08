//! Reading and writing `.terraform.lock.hcl` in the format Terraform itself writes.

use anyhow::{Context, Result, bail};
use hcl::{BlockLabel, Expression};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

pub const FILE_NAME: &str = ".terraform.lock.hcl";

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub version: String,
    pub constraints: Option<String>,
    pub hashes: Vec<String>,
}

/// Provider entries keyed by provider address.
pub type Lock = BTreeMap<String, Entry>;

/// Reads the lock file in `dir`. Returns `None` when it does not exist.
pub fn read(dir: &Path) -> Result<Option<Lock>> {
    let path = dir.join(FILE_NAME);
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path)?;
    parse(&text)
        .map(Some)
        .with_context(|| format!("parsing {}", path.display()))
}

pub fn write(dir: &Path, lock: &Lock) -> Result<()> {
    Ok(std::fs::write(dir.join(FILE_NAME), render(lock))?)
}

pub fn parse(text: &str) -> Result<Lock> {
    let body = hcl::parse(text)?;
    let mut lock = Lock::new();
    if body.attributes().next().is_some() {
        bail!("unexpected top-level attribute");
    }
    for block in body.blocks() {
        // 未知のブロックを黙って捨てると書き戻しで消えるので、エラーにする
        let [BlockLabel::String(addr)] = block.labels() else {
            bail!("unexpected block {:?}", block.identifier());
        };
        if block.identifier() != "provider" {
            bail!("unexpected block {:?}", block.identifier());
        }
        let mut entry = Entry {
            version: String::new(),
            constraints: None,
            hashes: Vec::new(),
        };
        for attr in block.body().attributes() {
            match (attr.key(), attr.expr()) {
                ("version", Expression::String(s)) => entry.version = s.clone(),
                ("constraints", Expression::String(s)) => entry.constraints = Some(s.clone()),
                ("hashes", Expression::Array(items)) => {
                    for item in items {
                        let Expression::String(h) = item else {
                            bail!("{addr}: hashes must be strings");
                        };
                        entry.hashes.push(h.clone());
                    }
                }
                (key, _) => bail!("{addr}: unexpected attribute {key:?}"),
            }
        }
        if entry.version.is_empty() {
            bail!("{addr}: missing version");
        }
        lock.insert(addr.clone(), entry);
    }
    Ok(lock)
}

pub fn render(lock: &Lock) -> String {
    let mut out = String::from(
        "# This file is maintained automatically by \"terraform init\".\n\
         # Manual edits may be lost in future updates.\n",
    );
    for (addr, e) in lock {
        writeln!(out, "\nprovider {addr:?} {{").unwrap();
        // terraform fmtと同じく、連続する1行の属性は = の位置をそろえる
        match &e.constraints {
            Some(c) => writeln!(
                out,
                "  version     = {:?}\n  constraints = {c:?}",
                e.version
            ),
            None => writeln!(out, "  version = {:?}", e.version),
        }
        .unwrap();
        if !e.hashes.is_empty() {
            out.push_str("  hashes = [\n");
            for h in &e.hashes {
                writeln!(out, "    {h:?},").unwrap();
            }
            out.push_str("  ]\n");
        }
        out.push_str("}\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // terraform init が実際に出力した内容
    const SAMPLE: &str = r#"# This file is maintained automatically by "terraform init".
# Manual edits may be lost in future updates.

provider "registry.terraform.io/hashicorp/aws" {
  version     = "6.74.0"
  constraints = "~> 6.0"
  hashes = [
    "h1:abc=",
    "zh:0123",
  ]
}

provider "registry.terraform.io/hashicorp/null" {
  version     = "3.2.1"
  constraints = ">= 3.0.0"
  hashes = [
    "h1:ydA0/SNRVB1o95btfshvYsmxA+jZFRZcvKzZSB+4S1M=",
  ]
}
"#;

    #[test]
    fn round_trips_terraform_output() {
        let lock = parse(SAMPLE).unwrap();
        assert_eq!(lock.len(), 2);
        assert_eq!(
            lock["registry.terraform.io/hashicorp/aws"].version,
            "6.74.0"
        );
        assert_eq!(render(&lock), SAMPLE);
    }

    #[test]
    fn renders_version_only_entry() {
        let mut lock = Lock::new();
        lock.insert(
            "registry.terraform.io/hashicorp/null".into(),
            Entry {
                version: "3.2.0".into(),
                constraints: None,
                hashes: vec![],
            },
        );
        let text = render(&lock);
        assert!(text.ends_with(
            "\nprovider \"registry.terraform.io/hashicorp/null\" {\n  version = \"3.2.0\"\n}\n"
        ));
        assert_eq!(parse(&text).unwrap(), lock);
    }

    #[test]
    fn rejects_unknown_content() {
        assert!(parse("foo \"bar\" {}").is_err());
        assert!(parse("provider \"x\" {\n  version = \"1.0.0\"\n  extra = 1\n}").is_err());
    }
}
