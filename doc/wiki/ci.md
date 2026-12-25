<!-- generated from doc/src/wiki/ci.md.in by satex-doc; do not edit -->

# SaTeX in CI

SaTeX ships a GitHub Action. A LaTeX project adds it to a workflow in a few lines. Findings appear as annotations on the pull request. The same run can feed code scanning.

## Minimal workflow

```yaml
name: SaTeX
on: [push, pull_request]
jobs:
  satex:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: EagleoutIce/satex-analyzer@vX.Y.Z
```

Replace `vX.Y.Z` with the release tag you want to use. The action then installs that same release of SaTeX. The action installs the release binary, installs TeX Live if the runner has none, restores the caches, fetches the release's kernel, and runs `satex lint`. Without `files` it lints every root document in the working directory, as `satex lint` does.

## Inputs

| Input | Default | Meaning |
| --- | --- | --- |
| `files` | discover | Root documents, separated by whitespace. |
| `args` | none | Extra arguments for `satex lint`, such as `--texlive 2022..`. |
| `format` | `github` | `github` writes annotations. `sarif` writes files to `sarif-dir`. Any other `satex lint` format goes to the log. |
| `fail-on` | SaTeX's default | Passed as `satex lint --fail-on`: `error`, `warning`, `incomplete` or `never`. The default fails on errors. |
| `upload-sarif` | `false` | With `format: sarif`, upload the files to code scanning. |
| `sarif-dir` | `satex-sarif` | Directory of the SARIF files, one per root document. |
| `version` | the action's tag | A release tag such as `v1.2.3`, or `latest`. Any other ref (a commit, `v1`) uses the release of that commit. The download must match the release's `SHA256SUMS`. |
| `binary` | none | A SaTeX binary to use instead of a download. |
| `texlive` | `auto` | `auto` installs TeX Live only when the runner has none. `true` always, `false` never. |
| `texlive-version` | `latest` | The release to install, a year or `latest`. |
| `texlive-packages` | none | More TeX Live packages, one per line, next to `scheme-small`. |
| `texlive-cache` | `true` | Keep the installed TeX Live between runs. |
| `cache` | `true` | Keep satex's caches between runs. `false` turns off restoring and saving. |
| `cache-restore` | `true` | Restore the caches of an earlier run. `false` starts empty. |
| `cache-save` | `auto` | `auto` saves when a cache changed, except in pull requests from forks. `true` saves in those too, `false` never saves. |
| `cache-key` | none | Extra part of the key, to keep jobs of one repository apart. |
| `cache-dir` | runner's temp | Folder of the caches, relative to the workspace. |
| `kernel` | `auto` | Which shipped kernel to fetch: `auto`, `small`, `full`, or `false` to build it on the runner. |
| `working-directory` | `.` | The project's directory. |

The output `version` names the release in use. The output `sarif-dir` names the SARIF directory. The output `cache-changed` is `false` when the run needed only what the caches held.

## TeX Live

SaTeX reads the packages and classes a document loads from a TeX tree. Without one it still analyzes the document and the kernel, but each package it cannot find degrades what it knows. The Ubuntu runners have no TeX. With `texlive: auto` the action installs one through [setup-texlive-action](https://github.com/TeX-Live/setup-texlive-action). To skip the installation, run the job in a TeX Live container or install the distribution yourself and leave `auto` in place.

## Caching

SaTeX keeps the interpreted kernel, one cache per package and the last run of each document in one folder. The action stores that folder with `actions/cache`. TeX Live is kept by setup-texlive-action, and a downloaded SaTeX stays in the runner's tool cache.

The cache key holds the SaTeX version, `cache-key`, the operating system, the TeX Live release and a hash of `satex.yaml`, followed by a digest of the folder's content. A run restores the newest entry with the same key, else the newest one for another `satex.yaml`. It saves only when a cache changed, also after a failed lint step. SaTeX checks every restored cache against the files it was made from, so an old entry costs a rebuild and never changes a finding.

Each run prints one line, for example:

```text
satex cache: reused 1 kernel, 24 packages, 1 stored run; built nothing
```

A pull request from a fork restores caches and saves none. GitHub would show its entries to no other run, and under `pull_request_target` they would reach the base branch.

## Shipped kernels

A release carries the kernel caches of pdfTeX and XeTeX for TeX Live 2019, 2022, 2025 and the newest release, as `satex-kernels-tl<year>-<scheme>.bin`. The action fetches one when the restored folder has no kernel of its SaTeX version, and checks it against the release's `SHA256SUMS`. SaTeX uses it only when every file it was built from is the same on the runner. A TeX Live with other hyphenation patterns, or one updated since the release, builds its own kernel. The LuaTeX kernel is always built on the runner.

Outside the action, `satex cache fetch` does the same (`--scheme small` for a `scheme-small` installation). It runs only when you ask.

## Code scanning

```yaml
permissions:
  contents: read
  security-events: write
steps:
  - uses: actions/checkout@v4
  - uses: EagleoutIce/satex-analyzer@vX.Y.Z
    with:
      format: sarif
      upload-sarif: true
      fail-on: never
```

The findings show up under Security, Code scanning. `fail-on: never` leaves the decision to the code scanning rules.

## Exit codes

The action keeps the exit code of `satex lint`. By default it is non-zero when the run finds an error. `fail-on` changes the threshold: `incomplete` also fails a run that stops early, and `never` always exits 0. It is also non-zero when SaTeX could not run (see the [command line page](cli.md#exit-codes)).

## Other CI systems

The action is a thin wrapper. Install the binary from a [release](https://github.com/EagleoutIce/satex-analyzer/releases), or use the container image `ghcr.io/eagleoutice/satex`, then run `satex lint --format github` (annotations) or `--format sarif`. Keep `SATEX_CACHE` between runs.

The image holds LaTeX with the recommended packages and fonts, latexmk and the interpreted kernel, about 420 MB in all. Mount the project as the working directory. The second line serves the language server over TCP to clients that send the [secret](lsp.md) as `initializationOptions.token`:

```sh
docker run --rm -v "$PWD:/work" ghcr.io/eagleoutice/satex lint -f main.tex
docker run --rm -p 127.0.0.1:2087:2087 -e SATEX_LSP_TOKEN=secret -v "$PWD:/work" ghcr.io/eagleoutice/satex lsp --host 0.0.0.0 --port 2087
```

The container runs as user `satex` (uid 1000). Where a build writes into a folder of another user, add `--user "$(id -u):$(id -g)"`. `docker build -t satex .` builds the image from the repository. `--build-arg TEX_PACKAGES=texlive-full` installs every TeX Live package, at about 5 GB more.
