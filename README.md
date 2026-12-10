# tf-min-release-age

Terraformとプロバイダー向けの`minimumReleaseAge`／`exclude-newer`です。

Terraformには、公開日でバージョンを絞り込む機能がありません。このツールは、Terraform RegistryとHashiCorp Releases APIから公開日を取得して、次の2つを行います。

- `lock`：`required_providers`の制約を満たし、**かつ**基準日時より前に公開された最新版を`.terraform.lock.hcl`に書き込みます。その後の`terraform init`は、そのバージョンをインストールします。
- `check`：`.terraform.lock.hcl`のプロバイダーや、`.terraform-version`で固定したTerraformのバージョンが基準日時以降に公開されていると、終了コード1で失敗します。Terraformのバージョンが固定されていない場合も失敗します。CIで、Terraformをインストールする前に実行してください。

## インストール

### インストールスクリプト（Linux、macOS）

GitHub Releasesからビルド済みのバイナリを取得し、`~/.local/bin`に置きます。

```sh
curl -fsSL https://raw.githubusercontent.com/Lamaglama39/tf-min-release-age/main/install.sh | sh
```

次の環境変数で、バージョンとインストール先を変えられます。

| 環境変数 | 意味 | 既定値 |
| --- | --- | --- |
| `TF_MIN_RELEASE_AGE_VERSION` | インストールするバージョン（`v0.1.0`など） | 最新版 |
| `TF_MIN_RELEASE_AGE_INSTALL_DIR` | インストール先のディレクトリ | `~/.local/bin` |

```sh
curl -fsSL https://raw.githubusercontent.com/Lamaglama39/tf-min-release-age/main/install.sh | TF_MIN_RELEASE_AGE_VERSION=v0.1.0 sh
```

対応しているのは、Linux（x86_64、aarch64）とmacOS（x86_64、arm64）です。ダウンロードしたファイルはSHA-256のチェックサムで検証します。ただし、チェックサムも同じリリースから取得するため、検出できるのはダウンロードの破損だけです。リリース自体の改ざんは検出できません。

### Cargo

Rustの環境があれば、ソースからビルドしてインストールすることもできます。

```sh
cargo install --git https://github.com/Lamaglama39/tf-min-release-age --locked
```

`git clone`してからインストールする場合は、次のとおりです。

```sh
git clone https://github.com/Lamaglama39/tf-min-release-age.git
cd tf-min-release-age
cargo install --path . --locked
```

## 設定

`.tf-min-release-age.toml`を、Terraformのディレクトリかその親ディレクトリ（リポジトリのルートなど）に置きます。

```toml
min-release-age = "7d"        # s, m, h, d, w。単位なしは日数
exclude-newer = 2026-12-05    # 日付（UTC 0時）またはRFC 3339の日時
exclude = ["mycorp/internal"] # 対象外にするプロバイダー（registry.terraform.io以外のものは必須）。
                              # "terraform"を入れるとTerraform本体のチェックを外す
```

どちらか一方でも、両方でも指定できます。両方を指定した場合は、早い方の日時を基準にします。基準日時より**前**に公開されたリリースだけを許可します。`--min-release-age`、`--exclude-newer`、`--config`、`--dir`は設定ファイルより優先します。

### グローバル設定

ホームディレクトリの`~/.tf-min-release-age.toml`は、すべてのプロジェクトに効くグローバル設定です。プロジェクトにも設定ファイルがある場合は、キーごとにプロジェクトの値を優先します。優先順位は、高い順にCLI引数、プロジェクトの設定、グローバル設定です。

- プロジェクトの設定に書かれていないキーは、グローバル設定の値を使います。
- `exclude`はリストごと置き換わります。グローバル設定の`exclude`とは合わせません。
- `min-release-age`と`exclude-newer`は別のキーです。例えば、グローバル設定に`min-release-age`、プロジェクトの設定に`exclude-newer`がある場合は、両方が効いて早い方の日時を基準にします。基準を緩めたい場合は、プロジェクトの設定で同じキーを上書きしてください。
- `--config`を指定した場合は、そのファイルだけを読みます。グローバル設定は読みません。

読み込んだ設定ファイルは、実行時に`config:`の行に優先順位の高い順で表示します。

## 使い方

Terraformのディレクトリで実行します（または`--dir`で指定します）。

### モジュールを使わない場合

```sh
tf-min-release-age lock   # 条件を満たす基準日前の最新版をロックファイルに書き込む
terraform init            # ロックしたバージョンをインストールし、ハッシュを記録する
```

### モジュールを使う場合

ローカルのモジュール（`./modules/x`など）、Registryのモジュール、gitのモジュールのどれを使う場合も、`lock`の前に`terraform get`でモジュールを取得します。

```sh
terraform get             # モジュールだけを取得する（プロバイダーはインストールしない）
tf-min-release-age lock   # 子モジュールのrequired_providersも含めてロックファイルに書き込む
terraform init            # ロックしたバージョンをインストールし、ハッシュを記録する
```

`lock`は、`terraform get`が書く`.terraform/modules/modules.json`から子モジュールを探します。`terraform get`をせずに`lock`すると、子モジュールだけが使うプロバイダーがロックファイルに入らず、`terraform init`が基準日に関係なく最新版を入れてしまいます。`terraform init`ではなく`terraform get`を使うのは、`init`はプロバイダーもインストールしてしまうためです。

モジュールのバージョンは`.terraform.lock.hcl`で固定されず、このツールも確認しません。Registryのモジュールは`version = "5.1.2"`のように完全に指定し、gitのモジュールは`?ref=<コミットのSHA>`で指定してください。

### どちらの場合も共通

- `lock`は、許可されるロック済みのバージョンを維持し、足りないものを追加し、新しすぎるものを置き換えます。
- プロバイダーを更新するときは、`terraform init -upgrade`の代わりに`tf-min-release-age lock --upgrade`を使います。
- 使うすべてのプラットフォームのハッシュを記録する場合は、`terraform init`の代わりに`terraform providers lock -platform=linux_amd64 -platform=darwin_arm64`を実行します。

CIでは次のように実行します。

```sh
tf-min-release-age check          # Terraformをインストールする前に実行する
# .terraform-versionのバージョンをインストールする（hashicorp/setup-terraformなど）
terraform init -lockfile=readonly
```

終了コードは次のとおりです。

| コード | 意味 |
| --- | --- |
| `0` | 問題なし |
| `1` | Terraformかプロバイダーが新しすぎる、またはTerraformのバージョンが固定されていない |
| `2` | エラー |

## Terraform本体

ロックファイルではTerraform本体を固定できません。そこで`check`は、`.terraform-version`で固定したバージョンを読み、その公開日を調べます。`.terraform-version`は、tfenvと同じく`--dir`とその親ディレクトリから探します。

`terraform`は実行しません。改ざんされたバイナリなら、バージョンを聞くために実行した時点で被害が出るためです。また、リリース版のビルド情報からはバージョンを読めません。

`check`は次の場合に失敗し、`required_version`を満たす許可された最新のリリースを表示します。

- 固定したバージョンが新しすぎる
- ファイルに正確なバージョンが書かれていない（`latest`、`min-required`など）
- ファイルがない

`.terraform-version`は、tfenvとtfswitchが読みます。miseの場合は`mise settings add idiomatic_version_file_enable_tools terraform`を実行してください。GitHub Actionsでは次のように書きます。

```yaml
- run: tf-min-release-age check
- id: tf
  run: echo "version=$(cat .terraform-version)" >> "$GITHUB_OUTPUT"
- uses: hashicorp/setup-terraform@v3
  with:
    terraform_version: ${{ steps.tf.outputs.version }}
```

Terraformのバージョンを別の方法で固定している場合は、`exclude`に`"terraform"`を追加してください。

## 仕組み

`lock`は、変更するエントリーを`version`属性だけにして書き出します。`terraform init`と`terraform providers lock`は、そのバージョンを使い、`constraints`と`hashes`を補います。変更しないエントリーはそのまま残します。

制約は、`--dir`と、`.terraform/modules/modules.json`に載っているすべてのモジュールの`*.tf`ファイルにある`required_providers`から読みます。

## 制限事項

- 対象は`registry.terraform.io`のプロバイダーだけです。それ以外は`exclude`に入れる必要があります。
- Terraform本体は`.terraform-version`でだけ確認します。`mise.toml`、`.tool-versions`、ワークフローの入力は読みません。また、`lock`はTerraform本体のバージョンを変更しません。
- `*.tf.json`ファイルと、`required_providers`に書かれていないプロバイダーは読みません。ただし、ロックファイルに入れば`check`で検出できます。
- `terraform init -upgrade`はこのツールを通りません。CIで`check`を実行してください。

## テスト

[TESTING.md](TESTING.md)を参照してください。

## リリース

`Cargo.toml`の`version`を上げてから、`v`で始まるタグをpushします。`.github/workflows/release.yml`が各プラットフォーム向けにビルドし、GitHub Releasesに公開します。

```sh
git tag v0.1.0
git push origin v0.1.0
```
