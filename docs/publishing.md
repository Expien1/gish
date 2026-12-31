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
   cargo publish --locked                      # 本地已 cargo login
   # 或在 Actions 里由 CARGO_REGISTRY_TOKEN 自动发布
   ```

   注意：crates.io 版本不可覆盖或删除（只能 yank），发布前确认 `Cargo.toml` 版本号。

### 1.3 版本号与 tag 约定

- 遵循 SemVer；发布 tag 固定为 `v<version>`，例如 `0.1.0` 对应 tag `v0.1.0`。

- 手动发布流程：

  ```bash
  # 1) 修改 Cargo.toml 的 version 并提交
  # 2) 打 tag 并推送（这一步才是发布开关）
  git tag v0.1.0
  git push origin v0.1.0
  ```

## 2. GitHub Actions 速览

- **Workflow**：`.github/workflows/*.yml`，由 **event**（如 push tag、PR、手动 dispatch）触发。
- **Job**：一组在指定 **runner**（`ubuntu-latest` / `macos-latest` / `windows-latest`）上运行的步骤；job 之间用 `needs` 串行/并行。
- **Step**：执行 shell 命令或调用 **Action**（如 `actions/checkout@v4`）。
- **Secret**：在仓库 Settings 中保存的加密变量，工作流用 `${{ secrets.NAME }}` 读取。
- **GITHUB_TOKEN**：Actions 自动提供；默认最小权限 `contents: read`，仅在 `release` job 声明 `permissions: contents: write` 用于创建 Release、上传资产。
- **Artifact**：job 间传递构建产物（如各平台二进制）。
- **触发控制**：只在 `push` tag 时发布；也可加 `workflow_dispatch` 手动触发（干跑构建）；或用 GitHub Environment 配置人工审批。
- 调试：仓库页面 **Actions** 标签页查看每次运行日志，可 Re-run jobs、下载 artifacts。

安全建议：锁定第三方 action 版本（或 commit SHA）；用 `--locked`；发布前先跑测试；`concurrency` 防止重复发布；版本已存在时 crates.io 会报错，直接升版本号重新打 tag。

## 3. 建议的两份 Workflow

仓库中已提供 `.github/workflows/ci.yml` 与 `.github/workflows/release.yml`，与下面的示例一致，可直接使用。

### 3.1 CI（`ci.yml`，push/PR 都跑，不需要任何密钥）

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

### 3.2 Release（`release.yml`，tag 触发发布；也可手动 dry-run）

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
          - os: macos-13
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
      - uses: actions/download-artifact@v4
        with:
          path: dist
          merge-multiple: true
      - uses: softprops/action-gh-release@v2
        with:
          files: dist/*
          generate_release_notes: true

  publish:
    needs: verify
    if: startsWith(github.ref, 'refs/tags/v')
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - run: cargo publish --locked
        env:
          CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}
```

说明：

- `workflow_dispatch` 手动触发时没有 tag，`verify/build` 仍可跑通做干跑，但 `release` 与 `publish` 会跳过。
- 可选加 `ubuntu-24.04-arm` 构建 Linux arm64（公共仓库的 arm64 runner 视可用性而定）；Windows 想免 VC++ 运行库可在 build step 加 `env: RUSTFLAGS: -C target-feature=+crt-static`；macOS 二进制未签名时用户首次运行可能被 Gatekeeper 拦截，可在 README 说明右键打开/后续做 codesign+notarization。
- 若使用 Trusted Publishing：删掉 `publish` job 的 `env`，并在 job 上加 `environment: crates-io`、`permissions: { id-token: write }`，在 crates.io 设置中绑定仓库/工作流。
- 后续接 `cargo-binstall` 只需保持上面的 `gish-vX.Y.Z-<target>.tar.gz` 命名（或按 binstall 文档命名）；Homebrew tap/Scoop/winget 可在稳定发布后单独维护 manifest。

## 4. 发布操作清单（每次发版）

1. 更新 `Cargo.toml` 的 `version`，更新 CHANGELOG（如有），提交并推送 `main`。
2. 确认 CI 全绿（尤其 Linux/macOS 首次验证）。
3. 打 tag：`git tag vX.Y.Z && git push origin vX.Y.Z`。
4. 在仓库 Actions 查看 `Release` 流程：verify → build（4 平台）→ GitHub Release → crates.io publish。
5. 首次使用前确认已配置 `CARGO_REGISTRY_TOKEN` secret。
6. 发布后验证：
   - `cargo search gish-agent` 可见；
   - GitHub Releases 页面有各平台 tar.gz；
   - 在干净环境 `cargo install gish-agent --locked` 得到 `gish` 并运行 `gish --version`。
7. 出错处理：crates.io 不可重发同版本——修复后升级版本号重新打 tag；GitHub Release 可删除/重传资产，因此发布顺序上 crates.io 失败时不要慌，修好流程后升版本即可（GitHub Release 后可手动重跑）。
