# Releasing SaTeX

How do you release a new version? Run the browser scenarios, let `scripts/release.sh` prepare the version,
commit and push it, and let `scripts/release-tag.sh` tag it. The tag starts `.github/workflows/release.yml`,
which builds and publishes everything.

## Cutting a release

1. Write the user-visible changes as one-liners under "Unreleased" in `CHANGELOG.md` and commit.
2. Run the browser scenarios:

   ```bash
   scripts/e2e.sh release
   ```

   It builds the playground from the clean work copy, runs every scenario of `doc/site/e2e` and stamps the tree
   when all are green. A scenario that covers a user's report (`tests/reports.yaml`) counts as red even when
   `known-red.json` lists it. The release scripts refuse a tree without a stamp. Only `CHANGELOG.md` and
   `doc/release-notes` may change after the run. The stamps lie in git's directory (`e2e-green/`).
3. Prepare the version:

   ```bash
   scripts/release.sh <patch|minor|major> "<release-title>"
   ```

   It needs a clean tree and a non-empty "Unreleased" section in which every `feat`, `fix` and `perf` entry
   links its commit (`scripts/changelog-links.py` adds the links). It bumps the version in `Cargo.toml`,
   `Cargo.lock`, `CITATION.cff` and the VS Code and IntelliJ plugins, renames "Unreleased" to the new version,
   pins the lint numbers in `crates/reports/src/data/lint-numbers.txt` and writes
   `doc/release-notes/<version>.md`: the title, the changelog section and a folded list of the commits since the
   last release.
4. Edit the release notes: add what to know before updating and links to the
   [online changelog](https://eagleoutice.github.io/satex-analyzer/changelog.html) and the playground
   (`0.2.8.md` is the model). Then commit and push:

   ```bash
   git add -A && git commit -S -m 'build(release): vX.Y.Z, <what it brings>'
   git push origin main
   ```

5. Once CI and Pages are green on that commit, tag it:

   ```bash
   scripts/release-tag.sh
   ```

   GitHub enforces the rest. A ruleset for `v*` tags requires the checks "CI is green" and "Every browser
   scenario is green" on the commit and refuses the tag without them. The release workflow then runs every test
   on the current TeX Live, builds all targets, and publishes only when both succeeded.

To try the release workflow without publishing, for example after a change to it:

```bash
gh workflow run release.yml --ref main -f tag=main -f publish=false
```

A step that fails after the tag needs no new tag. Fix the workflow on `main`, then run it again for the tag:

```bash
gh workflow run release.yml --ref main -f tag=vX.Y.Z
```

Every step can repeat. The release keeps its files (same names are replaced), the image is pushed again, and
the crate is skipped when crates.io already has the version.

## Where a release goes

| Place | Workflow | Sign-in |
|---|---|---|
| GitHub release, with the binaries | `release.yml` | the workflow's token |
| `ghcr.io/eagleoutice/satex` | `release.yml` | the workflow's token |
| [crates.io](https://crates.io/crates/satex-analyzer) | `release.yml` | trusted publishing |
| [VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=eagleoutice.satex) and [Open VSX](https://open-vsx.org/extension/eagleoutice/satex) | `vscode.yml` | trusted publishing |

The [action](../action.yml) goes to the GitHub Marketplace by hand, since GitHub documents only the web page for it. Once the release is out, edit it on GitHub, tick "Publish this Action to the GitHub Marketplace" and update the release. The first time, accept the Marketplace Developer Agreement and choose a category. The account needs two-factor authentication.

## What the release contains

The release workflow builds for x86_64 and aarch64 Linux (aarch64 with `cross`), x86_64 and aarch64 macOS and
x86_64 Windows. Each archive, `satex-<version>-<target>.tar.gz` (`.zip` on Windows), holds the `satex` binary,
`README.md`, `SEMANTICS.md` and `LICENSE`. The release also gets `SHA256SUMS`, an SBOM, a `PKGBUILD` for Arch
and the kernel caches that `satex cache fetch` downloads.

A tag with a `-` (`v1.2.0-rc1`) is published as a prerelease. If `doc/release-notes/<version>.md` is missing,
GitHub generates the notes. After publishing, the workflow starts the benchmarks and, on the tag, the full CI
tests including TeX Live 2022 and 2019.
