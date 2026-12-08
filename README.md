# tf-min-release-age

A `minimumReleaseAge` / `exclude-newer` for Terraform and its providers.

Terraform cannot filter versions by release date. This tool reads release dates from the Terraform
Registry and the HashiCorp Releases API and:

- `lock` writes the newest version that matches your `required_providers` constraints **and** was
  published before the cutoff to `.terraform.lock.hcl`. `terraform init` then installs exactly that
  version.
- `check` fails (exit code 1) if any provider in `.terraform.lock.hcl`, or the Terraform version
  pinned in `.terraform-version`, was published after the cutoff, or if Terraform is not pinned.
  Use it in CI before Terraform is installed.

## Install

```sh
cargo install --path .
```

## Config

Put `.tf-min-release-age.toml` in the Terraform directory or any parent directory (e.g. the repo root).

```toml
min-release-age = "7d"        # s, m, h, d, w; a bare number means days
exclude-newer = 2026-12-05    # date (midnight UTC) or RFC 3339 timestamp
exclude = ["mycorp/internal"] # providers to skip (required for non registry.terraform.io providers);
                              # "terraform" skips the check of Terraform itself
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
tf-min-release-age check          # before installing Terraform
# install the version in .terraform-version, e.g. with hashicorp/setup-terraform
terraform init -lockfile=readonly
```

Exit codes: `0` ok, `1` Terraform or a provider is too new, or Terraform is not pinned, `2` error.

## Terraform itself

The lock file cannot pin Terraform, so `check` reads the version you pin in `.terraform-version`
(searched in `--dir` and its parents, like tfenv does) and looks up its release date. It never runs
`terraform`: a malicious binary would already do harm when asked for its version, and release builds
do not carry their version in readable build metadata.

`check` fails when the pinned version is too new, when the file holds no exact version (`latest`,
`min-required`, ...), or when there is no such file. It then prints the newest allowed release that
satisfies `required_version`.

`.terraform-version` is read by tfenv and tfswitch. For mise, run
`mise settings add idiomatic_version_file_enable_tools terraform`. For GitHub Actions:

```yaml
- run: tf-min-release-age check
- id: tf
  run: echo "version=$(cat .terraform-version)" >> "$GITHUB_OUTPUT"
- uses: hashicorp/setup-terraform@v3
  with:
    terraform_version: ${{ steps.tf.outputs.version }}
```

If Terraform is pinned somewhere else, add `"terraform"` to `exclude`.

## How it works

`lock` writes changed entries with only a `version` attribute. `terraform init` and
`terraform providers lock` reuse that version and fill in `constraints` and `hashes`. Unchanged
entries are left as they are.

Constraints are read from `required_providers` in the `*.tf` files of `--dir` and of every module
listed in `.terraform/modules/modules.json`.

## Limitations

- Only providers on `registry.terraform.io`. Others must be listed in `exclude`.
- Terraform itself is checked through `.terraform-version` only, not `mise.toml`, `.tool-versions`
  or workflow inputs. `lock` does not change it.
- `*.tf.json` files and providers used without a `required_providers` entry are not read.
  `check` still catches them once they are in the lock file.
- `terraform init -upgrade` bypasses this tool. Run `check` in CI.

## Testing

See [TESTING.md](TESTING.md).
