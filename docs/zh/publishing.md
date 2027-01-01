# 发布指南（crates.io / GitHub Releases / GitHub Actions）

本文说明如何把 `gish` 发布到 crates.io 和各大主流平台，以及如何用 GitHub Actions 自动完成构建、发布和验证。

> 命名约定：crates.io 的包名是 **`gish-agent`**（`gish` 已被占用），可执行文件通过 `[[bin]] name = "gish"` 仍叫 `gish`。用户安装：`cargo install gish-agent`。

## 1. 一次性准备

### 1.1 GitHub 仓库

1. 新建空仓库（如 `gish`），本地添加 remote 并推送：

   ```bash
   git remote add origin https://github.com/<owner>/gish.git
   git push -u origin main
   ```

2. 在 `Cargo.toml` 填写 `repository` / `homepage`（crates.io 展示需要；`documentation` 可留空，crates.io 会自动指向 docs.rs）。

### 1.2 crates.io

1. 用 GitHub 登录 <https://crates.io> 并验证邮箱。

2. 在 Account Settings 创建 API Token（权限选发布相关即可）。

3. 把 token 添加到 GitHub 仓库：**Settings → Secrets and variables → Actions → New repository secret**，名称 `CARGO_REGISTRY_TOKEN`。

4. 可选：使用 crates.io **Trusted Publishing（OIDC）** 免 token；在 crate 设置里绑定 GitHub 仓库与工作流即可，初次发布用 token 更省事。

5. 发布前本地检查（无需 token）：

   ```bash
   cargo publish --dry-run --locked
   ```

   确认打包含有 `Cargo.toml`、`Cargo.lock`、`src/`、`tests/`、`docs/`、`README.md`、`LICENSE`，且不含 `gish.toml`/`gish.jsonl`/`target/`（已在 `.gitignore`）。注意 crates.io 上的 README 相对链接（`docs/*.md`）可能无法跳转，需要时改成仓库绝对 URL。

6. 正式发布（二选一）：

   ```bash
   cargo publish --locked                      # 本地 cargo login 后执行
   # 或交给 Actions 用 CARGO_REGISTRY_TOKEN 自动发布
   ```

   注意：crates.io 的版本不能覆盖或删除（只能 yank），发布前先核对 `Cargo.toml` 的版本号。

### 1.3 版本号与 tag 约定

- 遵循 SemVer；发布 tag 为 `v<版本>`，例如 `0.1.0` → tag `v0.1.0`。

- 手动发布流程：

  ```bash
  # 1) 修改 Cargo.toml 的 version 并提交
  # 2) 打 tag 并推送（这就是发布开关）
  git tag v0.1.0
  git push origin v0.1.0
  ```

## 2. GitHub Actions 简述

- **Workflow**：`.github/workflows/*.yml`，由**事件**触发（push tag、PR、手动 dispatch）。
- **Job**：在**runner**（`ubuntu-latest` / `macos-latest` / `windows-latest`）上执行的一组 step；job 之间用 `needs` 串行/并行。
- **Step**：执行 shell 命令或调用 **Action**（如 `actions/checkout@v4`）。
- **Secret**：存在仓库 Settings 中的加密变量，工作流通过 `${{ secrets.NAME }}` 读取。
- **GITHUB_TOKEN**：由 Actions 自动提供；默认最小权限为 `contents: read`；只有 `release` job 声明 `permissions: contents: write` 来创建发布并上传产物。
- **Artifact**：在 job 之间传递构建产物（如各平台二进制）。
- **触发控制**：只在 tag `push` 时发布；`workflow_dispatch` 允许手动触发（dry-run 构建）；GitHub Environments 可要求人工审批。
- 调试：打开仓库的 **Actions** 标签查看运行日志、重跑 job、下载 artifact。

安全提示：将第三方 action 锁定到版本（或 commit SHA）；使用 `--locked`；发布前先跑测试；用 `concurrency` 避免重复发布；crates.io 拒绝已存在的版本，因此失败后要递增版本号并重新打 tag。

## 3. 推荐工作流

仓库已提供 `.github/workflows/ci.yml` 和 `.github/workflows/release.yml`，与下面示例一致，可直接使用。

### 3.1 CI（`ci.yml`，push/PR 时运行，不需要 secret）

```yaml
name: CI
on:
  push:
    branches: [main]
  pull_request:

permissions:
  contents: read

jobs:
  test:
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, macos-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
      - uses: Swatinem/rust-cache@v2
      - run: cargo fmt --check
      - run: cargo clippy --all-targets -- -D warnings
      - run: cargo test --locked
```

### 3.2 Release（`release.yml`，tag 触发发布；支持手动 dry-run）

```yaml
name: Release
on:
  push:
    tags: ["v*"]
  workflow_dispatch:

permissions:
  contents: read

concurrency:
  group: release-${{ github.ref }}
  cancel-in-progress: false

jobs:
  verify:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
      - uses: Swatinem/rust-cache@v2
      - run: cargo fmt --check
      - run: cargo clippy --all-targets -- -D warnings
      - run: cargo test --locked
      - name: Tag must match Cargo.toml version
        if: startsWith(github.ref, 'refs/tags/v')
        shell: bash
        run: |
          tag="${GITHUB_REF_NAME#v}"
          ver=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])')
          test "$tag" = "$ver" || { echo "tag v$tag != Cargo.toml $ver"; exit 1; }

  build:
    needs: verify
    strategy:
      fail-fast: false
      matrix:
        include:
          - os: ubuntu-latest
            target: x86_64-unknown-linux-gnu
          - os: macos-15-intel
            target: x86_64-apple-darwin
          - os: macos-latest
            target: aarch64-apple-darwin
          - os: windows-latest
            target: x86_64-pc-windows-msvc
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: ${{ matrix.target }}
      - uses: Swatinem/rust-cache@v2
      - run: cargo build --release --locked --target ${{ matrix.target }}
      - name: Package binary
        shell: bash
        run: |
          mkdir -p dist
          case "${{ matrix.target }}" in *windows*) exe=".exe";; *) exe="";; esac
          cp "target/${{ matrix.target }}/release/gish${exe}" "dist/"
          cp README.md LICENSE dist/
          tar -C dist -czf "gish-${GITHUB_REF_NAME}-${{ matrix.target }}.tar.gz" .
      - uses: actions/upload-artifact@v4
        with:
          name: gish-${{ matrix.target }}
          path: gish-*.tar.gz

  release:
    needs: build
    if: startsWith(github.ref, 'refs/tags/v')
    runs-on: ubuntu-latest
    permissions:
      contents: write
    steps:
      - uses: actions/checkout@v4
      - uses: actions/download-artifact@v4
        with:
          path: dist
          merge-multiple: true
      - name: Extract release notes from CHANGELOG.md
        shell: bash
        run: |
          tag="${GITHUB_REF_NAME#v}"
          python3 - "$tag" <<'PY'
          import re, sys, pathlib
          tag = sys.argv[1]
          text = pathlib.Path("CHANGELOG.md").read_text(encoding="utf-8")
          pattern = rf"^## \[{re.escape(tag)}\][^\n]*\n(.*?)(?=^## \[|\Z)"
          m = re.search(pattern, text, re.M | re.S)
          if not m:
              sys.exit(f"CHANGELOG.md has no section for [{tag}]; add it before tagging")
          body = m.group(1).strip() + "\n"
          if not body.strip():
              sys.exit(f"CHANGELOG.md section for [{tag}] is empty")
          pathlib.Path(".release-notes.md").write_text(body, encoding="utf-8")
          PY
      - uses: softprops/action-gh-release@v2
        with:
          files: dist/*
          body_path: .release-notes.md

  publish:
    needs: verify
    if: startsWith(github.ref, 'refs/tags/v')
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - name: Check whether version is already published
        id: check
        shell: bash
        run: |
          ver=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])')
          if curl -fsSL -A "gish-release-workflow" "https://crates.io/api/v1/crates/gish-agent/${ver}" >/dev/null; then
            echo "published=true" >> "$GITHUB_OUTPUT"
            echo "gish-agent ${ver} is already on crates.io; skipping publish"
          else
            echo "published=false" >> "$GITHUB_OUTPUT"
          fi
      - run: cargo publish --locked
        if: steps.check.outputs.published != 'true'
        env:
          CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}
```

说明：

- 手动 `workflow_dispatch` 没有 tag，因此 `verify/build` 仍会作为 dry-run 运行，而 `release` 和 `publish` 会被跳过。
- Release 正文来自 `CHANGELOG.md`：工作流提取与 tag 匹配的 `## [<version>]` 段落，缺失或为空则失败。`CHANGELOG.md` 只保留最新版本的说明（准备新版本时删除旧段落）；更早的说明保留在 git 历史与 GitHub Releases 页面。
- Intel macOS 使用 `macos-15-intel`（`macos-13` 已退役；该 Intel 标签可用至 2027 年 8 月，届时请核对 runner 可用性）。可选：为 Linux arm64 增加 `ubuntu-24.04-arm`（取决于公共仓库上 arm64 runner 的可用性）；为不带 VC++ 运行时的 Windows 在构建 step 加 `env: RUSTFLAGS: -C target-feature=+crt-static`；未签名的 macOS 二进制首次运行可能被 Gatekeeper 拦截——请在 README 说明右键打开，或之后加上 codesign + 公证。
- 使用 Trusted Publishing：去掉 `publish` job 的 `env`，给该 job 加上 `environment: crates-io` 与 `permissions: { id-token: write }`，并在 crates.io 设置里绑定仓库/工作流。
- 将来接入 `cargo-binstall` 时，保持 `gish-vX.Y.Z-<target>.tar.gz` 命名（或按 binstall 文档调整）；Homebrew tap/Scoop/winget 清单可在稳定发布后单独维护。

## 4. 发布检查清单（每次发布）

1. 修改 `Cargo.toml` 中的 `version`；把 `CHANGELOG.md` 替换为本次发布的 `## [X.Y.Z]` 段落（英文，按需要分 Added/Changed/Breaking；只保留最新版本——旧说明在 git 历史与 GitHub Releases 中；附上到上一个 tag 的 compare 链接）；提交并推送 `main`。
2. 确认 CI 绿灯（尤其是首次 Linux/macOS 验证）。
3. 打 tag：`git tag vX.Y.Z && git push origin vX.Y.Z`。
4. 在 Actions 中观察 `Release` 工作流：verify → build（4 个平台）→ GitHub Release → crates.io 发布。
5. 首次发布前，确认已配置 `CARGO_REGISTRY_TOKEN` secret。
6. 发布后验证：
   - `cargo search gish-agent` 能找到它；
   - GitHub Releases 页面有各平台 tar.gz 压缩包；
   - 在干净环境中 `cargo install gish-agent --locked` 能安装 `gish`，并且 `gish --version` 可用。
7. 失败处理：crates.io 不允许重新发布同一个版本——修复后递增版本并重新打 tag；GitHub Release 的产物可以删除/重传，所以如果 crates.io 失败，可修复工作流并递增版本（或在修复后重跑 GitHub release job）。
