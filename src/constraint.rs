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

    fn allows(constraints: &[&str], v: &str) -> bool {
        Constraints::parse(constraints)
            .unwrap()
            .allows(&Version::parse(v).unwrap())
    }

    /// Each row is (constraint, version, expected).
    fn check_table(rows: &[(&str, &str, bool)]) {
        for (c, v, want) in rows {
            assert_eq!(allows(&[c], v), *want, "{c:?} allows {v}?");
        }
    }

    #[test]
    fn exact_and_not_equal() {
        check_table(&[
            ("1.2.3", "1.2.3", true),
            ("1.2.3", "1.2.4", false),
            ("= 1.2.3", "1.2.3", true),
            ("=1.2.3", "1.2.3", true),
            ("= 1.2", "1.2.0", true),
            ("= 1.2", "1.2.1", false),
            ("!= 1.2.3", "1.2.3", false),
            ("!= 1.2.3", "1.2.4", true),
        ]);
    }

    #[test]
    fn comparison_operators_including_boundaries() {
        check_table(&[
            ("> 1.0.0", "1.0.0", false),
            ("> 1.0.0", "1.0.1", true),
            (">= 1.0", "1.0.0", true),
            (">= 1.0", "0.9.9", false),
            ("< 2.0.0", "2.0.0", false),
            ("< 2.0.0", "1.99.99", true),
            ("<= 1.0", "1.0.0", true),
            ("<= 1.0", "1.0.1", false),
            (">=1.0", "1.0.0", true),
            ("<2", "1.9.0", true),
        ]);
    }

    #[test]
    fn versions_compare_numerically_not_lexically() {
        check_table(&[("> 1.9.0", "1.10.0", true), ("< 1.10", "1.9.0", true)]);
    }

    #[test]
    fn pessimistic_with_three_segments_allows_patch_updates_only() {
        check_table(&[
            ("~> 1.2.3", "1.2.2", false),
            ("~> 1.2.3", "1.2.3", true),
            ("~> 1.2.3", "1.2.99", true),
            ("~> 1.2.3", "1.3.0", false),
        ]);
    }

    #[test]
    fn pessimistic_with_one_or_two_segments_allows_minor_updates() {
        check_table(&[
            ("~> 1.2", "1.1.9", false),
            ("~> 1.2", "1.2.0", true),
            ("~> 1.2", "1.99.0", true),
            ("~> 1.2", "2.0.0", false),
            ("~> 1", "0.9.0", false),
            ("~> 1", "1.0.0", true),
            ("~> 1", "1.99.0", true),
            ("~> 1", "2.0.0", false),
            ("~> 0.9", "0.9.0", true),
            ("~> 0.9", "0.10.0", true),
            ("~> 0.9", "1.0.0", false),
        ]);
    }

    #[test]
    fn prerelease_is_selected_only_by_exact_match() {
        check_table(&[
            (">= 1.0", "2.0.0-beta1", false),
            ("~> 2.0", "2.1.0-rc1", false),
            ("!= 1.0.0", "2.0.0-beta1", false),
            ("= 2.0.0-beta1", "2.0.0-beta1", true),
            ("2.0.0-beta1", "2.0.0-beta1", true),
            ("= 2.0.0-beta1", "2.0.0-beta2", false),
            ("= 2.0.0-beta-2", "2.0.0-beta-2", true),
        ]);
    }

    #[test]
    fn empty_constraints_allow_any_release() {
        assert!(allows(&[], "9.9.9"));
        assert!(allows(&[""], "9.9.9"));
        assert!(allows(&[" , "], "9.9.9"));
        assert!(!allows(&[], "1.0.0-beta1"));
    }

    #[test]
    fn every_term_of_every_module_must_hold() {
        let c = Constraints::parse(&["~> 6.0", ">= 6.10, != 6.11.0"]).unwrap();
        assert!(!c.allows(&Version::new(6, 9, 0)));
        assert!(c.allows(&Version::new(6, 10, 0)));
        assert!(!c.allows(&Version::new(6, 11, 0)));
        assert!(c.allows(&Version::new(6, 12, 0)));
        assert!(!c.allows(&Version::new(7, 0, 0)));
    }

    #[test]
    fn rejects_invalid_constraints() {
        for c in [
            "latest", ">= 1.x", "1.2.3.4", ">=", "~>", "> v1.0", "1..2", ">> 1.0",
        ] {
            assert!(
                Constraints::parse(&[c]).is_err(),
                "{c:?} should be rejected"
            );
        }
    }
}
