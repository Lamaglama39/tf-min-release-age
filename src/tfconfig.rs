//! Collects `required_providers` from the root module and installed child modules.

use anyhow::{Context, Result, bail};
use hcl::{Expression, ObjectKey};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Version constraint strings per provider address.
pub type Requirements = BTreeMap<String, Vec<String>>;

/// Turns `hashicorp/aws` into `registry.terraform.io/hashicorp/aws`.
pub fn normalize(source: &str) -> String {
    let s = source.trim().to_lowercase();
    if s.split('/').count() == 2 {
        format!("registry.terraform.io/{s}")
    } else {
        s
    }
}

pub fn collect(root: &Path) -> Result<Requirements> {
    let mut reqs = Requirements::new();
    for dir in module_dirs(root)? {
        // shortcut: *.tf.json は読まない。必要になったら serde_json で同じ構造を読む
        for entry in
            std::fs::read_dir(&dir).with_context(|| format!("reading {}", dir.display()))?
        {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "tf") && path.is_file() {
                let text = std::fs::read_to_string(&path)?;
                collect_from_str(&text, &mut reqs)
                    .with_context(|| format!("parsing {}", path.display()))?;
            }
        }
    }
    Ok(reqs)
}

/// The root plus every directory listed in `.terraform/modules/modules.json` (written by `terraform init`).
fn module_dirs(root: &Path) -> Result<Vec<PathBuf>> {
    #[derive(Deserialize)]
    struct Manifest {
        #[serde(rename = "Modules")]
        modules: Vec<Module>,
    }
    #[derive(Deserialize)]
    struct Module {
        #[serde(rename = "Dir")]
        dir: String,
    }
    let mut dirs = vec![root.to_path_buf()];
    let manifest = root.join(".terraform/modules/modules.json");
    if manifest.exists() {
        let m: Manifest = serde_json::from_str(&std::fs::read_to_string(&manifest)?)
            .with_context(|| format!("parsing {}", manifest.display()))?;
        for module in m.modules {
            if module.dir != "." {
                dirs.push(root.join(module.dir));
            }
        }
    }
    Ok(dirs)
}

pub fn collect_from_str(text: &str, reqs: &mut Requirements) -> Result<()> {
    let body = match hcl::parse(text) {
        Ok(b) => b,
        // パーサーが対応していない構文でも、required_providers がないファイルなら影響しないので読み飛ばす
        Err(_) if !text.contains("required_providers") => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let blocks = body
        .blocks()
        .filter(|b| b.identifier() == "terraform")
        .flat_map(|b| b.body().blocks())
        .filter(|b| b.identifier() == "required_providers");
    for block in blocks {
        for attr in block.body().attributes() {
            let name = attr.key();
            let (source, version) = match attr.expr() {
                // 古い書き方: aws = "~> 5.0"
                Expression::String(v) => (None, Some(v.clone())),
                Expression::Object(obj) => {
                    let get = |key: &str| {
                        obj.iter().find_map(|(k, v)| {
                            let k = match k {
                                ObjectKey::Identifier(i) => i.as_str(),
                                ObjectKey::Expression(Expression::String(s)) => s,
                                _ => return None,
                            };
                            match v {
                                Expression::String(s) if k == key => Some(s.clone()),
                                _ => None,
                            }
                        })
                    };
                    (get("source"), get("version"))
                }
                _ => bail!("required_providers.{name}: expected an object"),
            };
            let addr = normalize(&source.unwrap_or_else(|| format!("hashicorp/{name}")));
            let list = reqs.entry(addr).or_default();
            list.extend(version);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_required_providers() {
        let mut reqs = Requirements::new();
        collect_from_str(
            r#"
terraform {
  required_version = ">= 1.5"
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.0"
    }
    random = { "source" = "registry.terraform.io/HashiCorp/random" }
    null = ">= 3.0"
  }
}
resource "aws_s3_bucket" "b" {
  bucket = "x-${var.env}"
}
"#,
            &mut reqs,
        )
        .unwrap();
        assert_eq!(reqs["registry.terraform.io/hashicorp/aws"], ["~> 6.0"]);
        assert!(reqs["registry.terraform.io/hashicorp/random"].is_empty());
        assert_eq!(reqs["registry.terraform.io/hashicorp/null"], [">= 3.0"]);
    }

    #[test]
    fn skips_unparsable_files_without_requirements() {
        let mut reqs = Requirements::new();
        collect_from_str("this is { not hcl", &mut reqs).unwrap();
        assert!(reqs.is_empty());
        assert!(collect_from_str("required_providers { not hcl", &mut reqs).is_err());
    }
}
