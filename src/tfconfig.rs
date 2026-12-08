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
            // Terraform と同じく、. で始まるファイルは読まない
            let hidden = path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'));
            if !hidden && path.extension().is_some_and(|e| e == "tf") && path.is_file() {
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

    fn reqs(text: &str) -> Requirements {
        let mut reqs = Requirements::new();
        collect_from_str(text, &mut reqs).unwrap();
        reqs
    }

    #[test]
    fn normalizes_source_addresses() {
        let cases = [
            ("hashicorp/aws", "registry.terraform.io/hashicorp/aws"),
            ("HashiCorp/AWS", "registry.terraform.io/hashicorp/aws"),
            (" hashicorp/aws ", "registry.terraform.io/hashicorp/aws"),
            (
                "registry.terraform.io/hashicorp/aws",
                "registry.terraform.io/hashicorp/aws",
            ),
            ("example.com/acme/foo", "example.com/acme/foo"),
        ];
        for (input, want) in cases {
            assert_eq!(normalize(input), want, "{input:?}");
        }
    }

    #[test]
    fn reads_source_and_version_from_object_syntax() {
        let r = reqs(
            r#"
terraform {
  required_version = ">= 1.5"
  required_providers {
    aws = {
      source                = "hashicorp/aws"
      version               = "~> 6.0"
      configuration_aliases = [aws.west]
    }
  }
}
"#,
        );
        assert_eq!(r.len(), 1);
        assert_eq!(r["registry.terraform.io/hashicorp/aws"], ["~> 6.0"]);
    }

    #[test]
    fn accepts_quoted_object_keys() {
        let r = reqs(
            r#"terraform {
  required_providers {
    random = { "source" = "hashicorp/random", "version" = "~> 3.0" }
  }
}"#,
        );
        assert_eq!(r["registry.terraform.io/hashicorp/random"], ["~> 3.0"]);
    }

    #[test]
    fn defaults_source_to_hashicorp_namespace() {
        let r = reqs(
            r#"terraform {
  required_providers {
    null   = ">= 3.0"
    random = { version = "~> 3.0" }
  }
}"#,
        );
        assert_eq!(r["registry.terraform.io/hashicorp/null"], [">= 3.0"]);
        assert_eq!(r["registry.terraform.io/hashicorp/random"], ["~> 3.0"]);
    }

    #[test]
    fn provider_without_version_is_unconstrained() {
        let r = reqs(
            r#"terraform {
  required_providers {
    local = { source = "hashicorp/local" }
  }
}"#,
        );
        assert!(r["registry.terraform.io/hashicorp/local"].is_empty());
    }

    #[test]
    fn combines_constraints_across_terraform_blocks_and_aliases() {
        let r = reqs(
            r#"
terraform {
  required_providers {
    aws = { source = "hashicorp/aws", version = "~> 6.0" }
  }
}
terraform {
  required_providers {
    amazon = { source = "HashiCorp/aws", version = ">= 6.10" }
  }
}
"#,
        );
        assert_eq!(
            r["registry.terraform.io/hashicorp/aws"],
            ["~> 6.0", ">= 6.10"]
        );
    }

    #[test]
    fn ignores_required_providers_outside_terraform_blocks() {
        let r = reqs(
            r#"
resource "x" "y" {
  required_providers {
    aws = { source = "hashicorp/aws", version = "= 1.0.0" }
  }
}
"#,
        );
        assert!(r.is_empty());
    }

    #[test]
    fn rejects_invalid_required_providers_entries() {
        let mut r = Requirements::new();
        let text = "terraform {\n  required_providers {\n    aws = var.x\n  }\n}\n";
        let err = collect_from_str(text, &mut r).unwrap_err();
        assert!(err.to_string().contains("expected an object"), "{err}");
    }

    #[test]
    fn skips_unparsable_files_only_when_they_cannot_declare_providers() {
        let mut r = Requirements::new();
        collect_from_str("this is { not hcl", &mut r).unwrap();
        assert!(r.is_empty());
        assert!(collect_from_str("required_providers { not hcl", &mut r).is_err());
    }
}
