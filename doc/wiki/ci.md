<!-- generated from doc/src/wiki/ci.md.in by satex-doc; do not edit -->

# SaTeX in CI

Put this into `.github/workflows/satex.yml`. Every push and pull request is then checked, and each finding appears as an annotation on the line it is about.

## Minimal workflow

```yaml
name: SaTeX
on: [push, pull_request]
jobs:
  satex:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v5
      - uses: EagleoutIce/satex-analyzer@vX.Y.Z
```

Replace `vX.Y.Z` with a release tag. The action installs TeX Live if the runner has none and checks every root document.

## Inputs

All are optional and go under `with:`.

| Input | Default | Meaning |
| --- | --- | --- |
| `files` | all root documents | Documents to check, separated by spaces or line breaks. |
| `args` | none | Extra arguments for `satex lint`, such as `--texlive 2022..`. |
| `fail-on` | `lints.fail-on` of your `satex.yaml`, else `error` | Which findings fail the step: `error`, `warning`, `incomplete` (also when not everything could be checked) or `never`. |
| `format` | `github` | `github` annotations, `sarif` files, or any other format of `satex lint` in the log. |
| `upload-sarif` | `false` | With `format: sarif`, send the files to code scanning. |
| `sarif-dir` | `satex-sarif` | Where the SARIF files go. |
| `version` | the action's tag | A release tag, or `latest`. |
| `binary` | none | Use this `satex` program instead of a download. |
| `working-directory` | `.` | The project's folder. |
| `texlive` | `auto` | Install TeX Live: `auto` only if the runner has none, `true`, `false`. |
| `texlive-version` | `latest` | A year or `latest`. |
| `texlive-packages` | none | More packages, one per line, on top of `scheme-small`. |
| `texlive-cache` | `true` | Keep TeX Live between runs. |
| `cache` | `true` | Keep SaTeX's caches between runs. |
| `cache-restore` | `true` | `false` starts with an empty cache. |
| `cache-save` | `auto` | `auto` saves changed caches, but not from pull requests of forks. `true`, `false`. |
| `cache-key` | none | Keeps the caches of several jobs apart. |
| `cache-dir` | a temporary folder | Where the caches are. |
| `kernel` | `auto` | Which [ready-made kernel](#ready-made-latex-kernels) to download: `small`, `full` or `false`. |

The outputs are `version`, `sarif-dir` and `cache-changed`.

## TeX Live

SaTeX reads your class and packages from a TeX installation. Without one it reports `no-format` and can say little. To skip the installation by the action, run the job in a TeX Live container.

## Caching

The first run spends most of its time reading LaTeX and your packages. The action keeps that work, so later runs are faster, and each prints what it reused:

```text
satex cache: reused 1 kernel, 24 packages, 1 stored run, built nothing
```

A restored cache is compared with the files it was made from, so an old one costs time but never changes a finding.

## Ready-made LaTeX kernels

Each release ships the already read LaTeX kernel for pdfTeX and XeTeX, so even the first run can skip that step. The action downloads it and checks its checksum. It is used only if the TeX files on the runner are the same as those it was made from. Outside the action, `satex cache fetch` does the same.

## Code scanning

To collect findings under Security, Code scanning, where GitHub tracks them over time:

```yaml
permissions:
  contents: read
  security-events: write
steps:
  - uses: actions/checkout@v5
  - uses: EagleoutIce/satex-analyzer@vX.Y.Z
    with:
      format: sarif
      upload-sarif: true
      fail-on: never
```

## Exit codes

The step fails with the [exit code of `satex lint`](cli.md#exit-codes): 1 for findings at the `fail-on` level or a run that failed, 2 for wrong arguments.

## Other CI systems

Use a binary from a [release](https://github.com/EagleoutIce/satex-analyzer/releases) or the image `ghcr.io/eagleoutice/satex`, which contains TeX Live:

```sh
docker run --rm -v "$PWD:/work" ghcr.io/eagleoutice/satex lint -f main.tex
```

`--format github` or `--format sarif` gives annotations or SARIF. Keep the folder `SATEX_CACHE` between runs. The container runs as uid 1000. If it has to write into your folder, add `--user "$(id -u):$(id -g)"`.

The image also serves the [language server](lsp.md) over TCP. Your editor sends the secret as `initializationOptions.token`:

```sh
docker run --rm -p 127.0.0.1:2087:2087 -e SATEX_LSP_TOKEN=secret -v "$PWD:/work" ghcr.io/eagleoutice/satex lsp --host 0.0.0.0 --port 2087
```
