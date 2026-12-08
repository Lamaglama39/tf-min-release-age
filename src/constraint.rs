//! Terraform version constraint syntax: `=`, `!=`, `>`, `>=`, `<`, `<=`, `~>`, comma separated.

use anyhow::{Context, Result, bail};
use semver::Version;

#[derive(Debug, PartialEq)]
enum Op {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    Pessimistic,
}

#[derive(Debug)]
struct Term {
    op: Op,
    version: Version,
    segments: usize,
}

/// A set of constraints that must all hold.
#[derive(Debug, Default)]
pub struct Constraints(Vec<Term>);

impl Constraints {
    /// Parses and combines several constraint strings (one per module).
    pub fn parse<S: AsRef<str>>(sources: &[S]) -> Result<Self> {
        let mut terms = Vec::new();
        for src in sources {
            for part in src.as_ref().split(',').map(str::trim) {
                if part.is_empty() {
                    continue;
                }
                terms.push(
                    parse_term(part).with_context(|| format!("invalid constraint {part:?}"))?,
                );
            }
        }
        Ok(Self(terms))
    }

    pub fn allows(&self, v: &Version) -> bool {
        // Terraformと同じく、プレリリース版は完全一致で指定されたときだけ選ぶ
        if !v.pre.is_empty() && !self.0.iter().any(|t| t.op == Op::Eq && t.version == *v) {
            return false;
        }
        self.0.iter().all(|t| t.allows(v))
    }
}

impl Term {
    fn allows(&self, v: &Version) -> bool {
        let b = &self.version;
        match self.op {
            Op::Eq => v == b,
            Op::Ne => v != b,
            Op::Gt => v > b,
            Op::Ge => v >= b,
            Op::Lt => v < b,
            Op::Le => v <= b,
            Op::Pessimistic => {
                // ~> 1.2.3 は >= 1.2.3, < 1.3.0。~> 1.2 と ~> 1 は >= 1.x, < 2.0.0
                let upper = if self.segments == 3 {
                    Version::new(b.major, b.minor + 1, 0)
                } else {
                    Version::new(b.major + 1, 0, 0)
                };
                v >= b && *v < upper
            }
        }
    }
}

fn parse_term(s: &str) -> Result<Term> {
    let ops = [
        (">=", Op::Ge),
        ("<=", Op::Le),
        ("!=", Op::Ne),
        ("~>", Op::Pessimistic),
        (">", Op::Gt),
        ("<", Op::Lt),
        ("=", Op::Eq),
    ];
    let (op, rest) = ops
        .into_iter()
        .find_map(|(p, op)| s.strip_prefix(p).map(|r| (op, r)))
        .unwrap_or((Op::Eq, s));
    let rest = rest.trim();
    let (core, pre) = rest.split_once('-').unwrap_or((rest, ""));
    let mut nums: Vec<&str> = core.split('.').collect();
    let segments = nums.len();
    if segments > 3
        || nums
            .iter()
            .any(|n| n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()))
    {
        bail!("not a version");
    }
    nums.resize(3, "0");
    let text = if pre.is_empty() {
        nums.join(".")
    } else {
        format!("{}-{pre}", nums.join("."))
    };
    Ok(Term {
        op,
        version: Version::parse(&text)?,
        segments,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(c: &str, v: &str) -> bool {
        Constraints::parse(&[c])
            .unwrap()
            .allows(&Version::parse(v).unwrap())
    }

    #[test]
    fn operators() {
        assert!(ok("1.2.3", "1.2.3"));
        assert!(ok("= 1.2.3", "1.2.3"));
        assert!(!ok("= 1.2.3", "1.2.4"));
        assert!(ok("!= 1.2.3", "1.2.4"));
        assert!(ok(">= 1.0, < 2.0", "1.9.9"));
        assert!(!ok(">= 1.0, < 2.0", "2.0.0"));
        assert!(ok("> 1.0.0", "1.0.1"));
        assert!(ok("<= 1.0", "1.0.0"));
        assert!(ok("", "9.9.9"));
    }

    #[test]
    fn pessimistic() {
        assert!(ok("~> 1.2.3", "1.2.9"));
        assert!(!ok("~> 1.2.3", "1.3.0"));
        assert!(!ok("~> 1.2.3", "1.2.2"));
        assert!(ok("~> 1.2", "1.9.0"));
        assert!(!ok("~> 1.2", "2.0.0"));
        assert!(!ok("~> 1.2", "1.1.0"));
        assert!(ok("~> 6", "6.75.0"));
        assert!(!ok("~> 6", "7.0.0"));
    }

    #[test]
    fn prerelease_only_on_exact_match() {
        assert!(!ok(">= 1.0", "2.0.0-beta1"));
        assert!(ok("= 2.0.0-beta1", "2.0.0-beta1"));
    }

    #[test]
    fn combines_modules() {
        let c = Constraints::parse(&["~> 6.0", ">= 6.10"]).unwrap();
        assert!(c.allows(&Version::new(6, 10, 0)));
        assert!(!c.allows(&Version::new(6, 9, 0)));
    }

    #[test]
    fn rejects_garbage() {
        assert!(Constraints::parse(&["latest"]).is_err());
        assert!(Constraints::parse(&[">= 1.x"]).is_err());
    }
}
