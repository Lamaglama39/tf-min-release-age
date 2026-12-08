# Testing

```sh
cargo test                                  # unit + CLI tests, offline (about 1 s)
cargo test -- --ignored                     # differential tests against a real terraform (needs terraform and zip, offline)
python3 scripts/mutation-test.py            # checks that the tests catch 34 injected bugs (about 3 min)
```

## Layout

| Where | Kind | What it uses |
| --- | --- | --- |
| `src/*.rs` (`mod tests`) | Unit tests for each module | Pure functions only |
| `tests/cli.rs` | Black-box tests of the built binary | Mock registry on localhost (`TF_MIN_RELEASE_AGE_REGISTRY_URL`) |
| `tests/terraform_compat.rs` | Differential tests against `terraform` | Fake providers in a filesystem mirror, mock registry |
| `tests/fixtures/registry-hashicorp-null.json` | Real registry response (recorded 2026-12-08) | |
| `tests/fixtures/terraform.lock.hcl` | Real lock file written by `terraform init` 1.16 | |
| `scripts/mutation-test.py` | Mutation testing | `cargo test` |

## What is verified

### Release-date rule

| Behavior | Tests |
| --- | --- |
| Only releases published strictly before the cutoff are allowed; one at the exact cutoff is rejected | `a_release_published_exactly_at_the_cutoff_is_rejected`, `check_treats_a_release_published_exactly_at_the_cutoff_as_too_new` |
| `min-release-age` is measured from now | `cutoff_from_min_release_age_is_relative_to_now`, `min_release_age_is_measured_from_now` |
| With both settings the stricter one wins, also when one comes from a flag | `cutoff_takes_the_stricter_of_both_settings`, `cli_flags_override_the_config_file_key_by_key` |
| Units `s m h d w`, bare days, rejects other input, no panic on overflow | `age_*` |
| Dates: `YYYY-MM-DD`, RFC 3339 with offsets, quoted or unquoted in TOML; rejects local times without offset | `date_*`, `cutoff_accepts_quoted_and_unquoted_toml_dates`, `cutoff_rejects_toml_values_that_are_not_utc_dates` |

### Version selection (`lock`)

| Behavior | Tests |
| --- | --- |
| Picks the newest release that satisfies the constraints and the cutoff | `picks_the_newest_release_published_before_the_cutoff`, `lock_writes_the_newest_allowed_version_of_each_provider` |
| Same choice as Terraform for 25 constraints (`=`, `!=`, `<`, `>`, `~>` with 1-3 segments, ranges, prereleases, no match) | `lock_selects_the_same_version_as_terraform_for_every_constraint` |
| Prereleases only when requested exactly, also with real registry data | `prerelease_is_selected_only_by_exact_match`, `lock_never_picks_a_prerelease_from_real_registry_data` |
| Keeps an allowed locked version; replaces one that is too new, violates constraints, is missing or unparsable | `keeps_*`, `replaces_*` |
| `--upgrade` re-selects allowed versions | `lock_upgrade_reselects_versions_that_are_still_allowed` |
| Constraints of child modules in `modules.json` are combined like Terraform does | `lock_applies_constraints_from_modules_listed_in_modules_json`, `lock_combines_child_module_constraints_like_terraform` |
| Reads only visible `*.tf` files in each module directory | `lock_reads_only_visible_tf_files` |
| Fails without writing anything when any provider has no allowed release | `lock_fails_without_writing_anything_when_a_provider_has_no_allowed_release` |

### Lock file

| Behavior | Tests |
| --- | --- |
| Parses and re-renders a real Terraform lock file byte for byte | `renders_a_real_terraform_lock_file_byte_for_byte` |
| Unchanged entries stay byte-identical; changed ones become `version` only | `lock_keeps_allowed_versions_and_leaves_the_file_byte_identical`, `lock_replaces_only_too_new_entries_and_preserves_the_rest_byte_for_byte` |
| `terraform init` accepts the written file, reuses the version and records hashes; the result is left untouched by `lock` | `lock_selects_the_same_version_as_terraform_for_every_constraint` |
| Unknown content is an error instead of being dropped | `rejects_content_it_would_otherwise_drop`, `lock_fails_on_a_lock_file_it_cannot_parse` |
| Entries for providers no longer in the config are kept | `lock_keeps_entries_for_providers_that_are_no_longer_required` |

### `check`, config and errors

| Behavior | Tests |
| --- | --- |
| Exit 0 when all are old enough, 1 listing every too-new provider, 2 on errors | `check_passes_*`, `check_fails_with_exit_code_1_*`, `check_fails_with_exit_code_2_on_errors`, `configuration_errors_exit_with_code_2` |
| The full incident flow: `init -upgrade` brings in a too-new version, `check` fails, `lock` rolls it back, `init` installs the old one | `terraform_installs_what_lock_picked_and_check_catches_init_upgrade` |
| `exclude` skips providers without contacting the registry, for both commands | `*_skips_excluded_providers_without_contacting_the_registry` |
| Config lookup: `--dir`, parent directories, nearest file wins, `--config` | `config_*`, `the_nearest_config_file_wins`, `dir_flag_selects_the_terraform_directory_and_its_config` |
| Registry errors (404, non-registry hosts, non-semver versions) | `lock_fails_when_the_registry_does_not_know_the_provider`, `lock_fails_for_providers_outside_registry_terraform_io`, `lock_ignores_registry_versions_that_are_not_semver` |

## Mutation testing

`scripts/mutation-test.py` injects 34 bugs one at a time, such as `<` turned into `<=` at the cutoff,
the `~>` upper bound widened, the prerelease rule removed, `exclude` ignored, stale hashes kept, or
exit code 1 turned into 0. `cargo test` must fail for every one. The last run killed 34 of 34.

## Not covered

- Line coverage is not measured (`cargo-llvm-cov` is not installed).
- The real `registry.terraform.io` is only exercised manually; tests use a recorded response.
- HTTP timeouts: requests have no timeout, so a hanging registry blocks the command.
- Windows paths.
