# Publishing Guide (crates.io / GitHub Releases / GitHub Actions)

This document explains how to publish `gish` to crates.io and major platforms, and how to automate building, publishing, and verification with GitHub Actions.

> Naming: the crates.io package is **`gish-agent`** (`gish` is already taken), while the binary stays `gish` via `[[bin]] name = "gish"`. Users install with `cargo install gish-agent`.

## 1. One-time setup

### 1.1 GitHub repository

1. Create an empty repository (e.g. `gish`), add the remote locally, and push:

   ```bash
   git remote add origin https://github.com/<owner>/gish.git
   git push -u origin main
   ```

2. Fill `repository` / `homepage` in `Cargo.toml` (required for crates.io display; `documentation` may be left empty and crates.io points to docs.rs automatically).

### 1.2 crates.io

1. Sign in to <https://crates.io> with GitHub and verify your email.

2. Create an API token in Account Settings (publishing-related scopes are enough).

3. Add the token to the GitHub repo: **Settings → Secrets and variables → Actions → New repository secret**, name `CARGO_REGISTRY_TOKEN`.

4. Optional: use crates.io **Trusted Publishing (OIDC)** without a token; bind the GitHub repo and workflow in crate settings. Using a token is simpler for the first release.

5. Local check before release (no token needed):

   ```bash
   cargo publish --dry-run --locked
   ```

   Confirm the package contains `Cargo.toml`, `Cargo.lock`, `src/`, `tests/`, `docs/`, `README.md`, `LICENSE`, and excludes `gish.toml`/`gish.jsonl`/`target/` (already in `.gitignore`). Note that relative README links (`docs/*.md`) may not resolve on crates.io; switch them to absolute repository URLs if needed.

6. Publish (one of two ways):

   ```bash
   cargo publish --locked                      # after local cargo login
   # or let Actions publish automatically with CARGO_REGISTRY_TOKEN
   ```

   Note: crates.io versions cannot be overwritten or deleted (only yanked); double-check `Cargo.toml`'s version first.

### 1.3 Versioning and tag convention

- Follow SemVer; release tags are `v<version>`, e.g. `0.1.0` → tag `v0.1.0`.

- Manual release flow:

  ```bash
  # 1) bump version in Cargo.toml and commit
  # 2) tag and push (this is the release switch)
  git tag v0.1.0
  git push origin v0.1.0
  ```

## 2. GitHub Actions in brief

- **Workflow**: `.github/workflows/*.yml`, triggered by an **event** (push tag, PR, manual dispatch).
- **Job**: a set of steps running on a **runner** (`ubuntu-latest` / `macos-latest` / `windows-latest`); jobs are sequenced/parallelized with `needs`.
- **Step**: runs shell commands or calls an **Action** (e.g. `actions/checkout@v4`).
- **Secret**: encrypted variable stored in repo Settings, read in workflows via `${{ secrets.NAME }}`.
- **GITHUB_TOKEN**: provided automatically by Actions; default least privilege is `contents: read`; only the `release` job declares `permissions: contents: write` to create releases and upload assets.
- **Artifact**: passes build outputs (e.g. platform binaries) between jobs.
- **Trigger control**: publish only on tag `push`; `workflow_dispatch` allows manual triggers (dry-run builds); GitHub Environments can require manual approval.
- Debugging: open the repo **Actions** tab to inspect run logs, re-run jobs, and download artifacts.

Security tips: pin third-party actions to versions (or commit SHAs); use `--locked`; run tests before publishing; use `concurrency` to avoid duplicate publishes; crates.io rejects existing versions, so bump the version and re-tag.

## 3. Recommended workflows

The repository already provides `.github/workflows/ci.yml` and `.github/workflows/release.yml`, matching the examples below and ready to use.

### 3.1 CI (`ci.yml`, runs on push/PR, no secrets needed)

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

### 3.2 Release (`release.yml`, tag-triggered publish; manual dry-run supported)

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

Notes:

- Manual `workflow_dispatch` has no tag, so `verify/build` still run as a dry run while `release` and `publish` are skipped.
- Release body comes from `CHANGELOG.md`: the workflow extracts the `## [<version>]` section matching the tag and fails if it is missing or empty. Only the latest release notes are kept in `CHANGELOG.md` (delete older sections when preparing a new release); older notes remain in git history and on the GitHub Releases page.
- Intel macOS uses `macos-15-intel` (`macos-13` is retired; the Intel label is available through August 2027—verify runner availability if that changes). Optional: add `ubuntu-24.04-arm` for Linux arm64 (subject to arm64 runner availability on public repos); for Windows without VC++ runtime add `env: RUSTFLAGS: -C target-feature=+crt-static` to the build step; unsigned macOS binaries may be blocked by Gatekeeper on first run—document right-click open in the README or add codesign+notarization later.
- For Trusted Publishing: remove the `env` from the `publish` job, add `environment: crates-io` and `permissions: { id-token: write }` to that job, and bind the repo/workflow in crates.io settings.
- For `cargo-binstall` later, keep the `gish-vX.Y.Z-<target>.tar.gz` naming (or follow binstall docs); Homebrew tap/Scoop/winget manifests can be maintained separately after stable releases.

## 4. Release checklist (every release)

1. bump `version` in `Cargo.toml`; replace `CHANGELOG.md` with the `## [X.Y.Z]` section for this release (English, sections Added/Changed/Breaking as needed; only the latest release is kept—older notes live in git history and GitHub Releases; include a compare link to the previous tag); commit and push `main`.
2. Ensure CI is green (especially the first Linux/macOS verification).
3. Tag: `git tag vX.Y.Z && git push origin vX.Y.Z`.
4. Watch the `Release` workflow in Actions: verify → build (4 platforms) → GitHub Release → crates.io publish.
5. Before the first release, confirm the `CARGO_REGISTRY_TOKEN` secret is configured.
6. Verify after release:
   - `cargo search gish-agent` finds it;
   - GitHub Releases page has the platform tar.gz archives;
   - in a clean environment `cargo install gish-agent --locked` installs `gish` and `gish --version` works.
7. Failure handling: crates.io does not allow republishing a version—fix, bump the version, and re-tag; GitHub Release assets can be deleted/re-uploaded, so if crates.io fails, fix the workflow and bump the version (or rerun the GitHub release job after fixing).
