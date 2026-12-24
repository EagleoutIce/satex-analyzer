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

Replace `vX.Y.Z` with the release tag you want to use, the action then installs that same release of SaTeX. The action installs the release binary, installs TeX Live if the runner has none, restores the caches, and runs `satex lint`. Without `files` it lints every root document in the working directory, as `satex lint` does.

## Inputs

| Input | Default | Meaning |
| --- | --- | --- |
| `files` | discover | Root documents, separated by whitespace. |
| `args` | none | Extra arguments for `satex lint`, such as `--texlive 2022..`. |
| `format` | `github` | `github` writes annotations. `sarif` writes files to `sarif-dir`. Any other `satex lint` format goes to the log. |
| `fail-on` | satex's default | Passed as `satex lint --fail-on`: `error`, `warning`, `incomplete` or `never`. The default fails on errors. |
| `upload-sarif` | `false` | With `format: sarif`, upload the files to code scanning. |
| `sarif-dir` | `satex-sarif` | Directory of the SARIF files, one per root document. |
| `version` | the action's tag | A release tag such as `v1.2.3`, or `latest`. Any other ref (a commit, `v1`) uses the release of that commit. The download must match the release's `SHA256SUMS`. |
| `binary` | none | A satex binary to use instead of a download. |
| `texlive` | `auto` | `auto` installs TeX Live only when the runner has none. `true` always, `false` never. |
| `texlive-version` | `latest` | The release to install, a year or `latest`. |
| `texlive-packages` | none | More TeX Live packages, one per line, next to `scheme-small`. |
| `cache` | `true` | Reuse the package caches between runs. |
| `working-directory` | `.` | The project's directory. |

The output `version` names the release in use. The output `sarif-dir` names the SARIF directory.

## TeX Live

SaTeX reads the packages and classes a document loads from a TeX tree. Without one it still analyzes the document and the kernel, but each package it cannot find degrades what it knows. The Ubuntu runners have no TeX. With `texlive: auto` the action installs one through [setup-texlive-action](https://github.com/TeX-Live/setup-texlive-action). To skip the installation, run the job in a TeX Live container or install the distribution yourself and leave `auto` in place.

## Caching

SaTeX keeps the interpreted kernel and one cache per package in `SATEX_CACHE`. The action points it to a directory of the runner and stores that directory with `actions/cache`. The key holds the SaTeX version, the operating system, the TeX Live release and a hash of `satex.yaml`. A change to any of them builds a fresh cache.

Each run saves its caches under its own run number. The next run restores the newest one with the same key prefix. If only `satex.yaml` changed, it falls back to the newest cache of the same SaTeX version and system, and SaTeX itself checks each restored cache before it uses it. The caches are saved even when the lint step fails.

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

The action keeps the exit code of `satex lint`. By default it is non-zero when the run finds an error or stops early. `fail-on` changes the threshold, `never` always exits 0. It is also non-zero when satex could not run (see the [command line page](cli.md#exit-codes)).

## Other CI systems

The action is a thin wrapper. Install the binary from a [release](https://github.com/EagleoutIce/satex-analyzer/releases), or use the container image `ghcr.io/eagleoutice/satex`, then run `satex lint --format github` (annotations) or `--format sarif`. Keep `SATEX_CACHE` between runs.

The image holds LaTeX with the recommended packages and fonts, latexmk and the interpreted kernel, about 420 MB in all. Mount the project as the working directory. The second line serves the language server over TCP to clients that send the [secret](lsp.md) as `initializationOptions.token`:

```sh
docker run --rm -v "$PWD:/work" ghcr.io/eagleoutice/satex lint -f main.tex
docker run --rm -p 127.0.0.1:2087:2087 -e SATEX_LSP_TOKEN=secret -v "$PWD:/work" ghcr.io/eagleoutice/satex lsp --host 0.0.0.0 --port 2087
```

The container runs as user `satex` (uid 1000). Where a build writes into a folder of another user, add `--user "$(id -u):$(id -g)"`. `docker build -t satex .` builds the image from the repository. `--build-arg TEX_PACKAGES=texlive-full` installs every TeX Live package, at about 5 GB more.
