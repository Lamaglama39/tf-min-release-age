# tf-min-release-age

A `minimumReleaseAge` / `exclude-newer` for Terraform providers.

Terraform cannot filter provider versions by release date. This tool reads release dates from the
Terraform Registry and:

- `lock` writes the newest version that matches your `required_providers` constraints **and** was
  published before the cutoff to `.terraform.lock.hcl`. `terraform init` then installs exactly that
  version.
- `check` fails (exit code 1) if any provider in `.terraform.lock.hcl` was published after the cutoff.
  Use it in CI.

## Install

```sh
cargo install --path .
```

## Config

Put `.tf-min-release-age.toml` in the Terraform directory or any parent directory (e.g. the repo root).

```toml
min-release-age = "7d"        # s, m, h, d, w; a bare number means days
exclude-newer = 2026-12-05    # date (midnight UTC) or RFC 3339 timestamp
exclude = ["mycorp/internal"] # providers to skip (required for non registry.terraform.io providers)
```

Set either or both. With both, the earlier cutoff wins. Only releases published **before** the
cutoff are allowed. `--min-release-age`, `--exclude-newer`, `--config` and `--dir` override the file.

## Usage

```sh
terraform get                    # only when you use modules: fetches modules, not providers
tf-min-release-age lock          # keeps allowed locked versions, adds missing ones, replaces too-new ones
tf-min-release-age lock --upgrade  # use this instead of `terraform init -upgrade`
terraform init                   # installs the locked versions and records hashes
# or record hashes for every platform you use:
terraform providers lock -platform=linux_amd64 -platform=darwin_arm64
```

CI:

```sh
tf-min-release-age check
terraform init -lockfile=readonly
```

Exit codes: `0` ok, `1` a provider is too new, `2` error.

## How it works

`lock` writes changed entries with only a `version` attribute. `terraform init` and
`terraform providers lock` reuse that version and fill in `constraints` and `hashes`. Unchanged
entries are left as they are.

Constraints are read from `required_providers` in the `*.tf` files of `--dir` and of every module
listed in `.terraform/modules/modules.json`.

## Limitations

- Only providers on `registry.terraform.io`. Others must be listed in `exclude`.
- Terraform itself (`required_version`) is not checked.
- `*.tf.json` files and providers used without a `required_providers` entry are not read.
  `check` still catches them once they are in the lock file.
- `terraform init -upgrade` bypasses this tool. Run `check` in CI.

## Testing

See [TESTING.md](TESTING.md).
