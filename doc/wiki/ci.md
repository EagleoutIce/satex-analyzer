<!-- generated from doc/src/wiki/ci.md.in by satex-doc; do not edit -->

# SaTeX in CI

If your LaTeX project is on GitHub, SaTeX can check it automatically, so that mistakes show up before they are accepted. SaTeX comes with a GitHub Action that checks your LaTeX project on every push and pull request. Findings appear as annotations on the pull request, next to the lines they are about. They can also go to GitHub's code scanning.

## Minimal workflow

Put a file like this into `.github/workflows/` of your project, and every push is checked. No other setup is needed.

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

Replace `vX.Y.Z` with a release tag of SaTeX. The action installs that release, installs TeX Live if the runner has none, restores the caches of earlier runs and then runs `satex lint`. Without `files` it checks every root document in the working directory, that is every file that is a document of its own and not only input by another one.

## Inputs

The inputs change what the step checks and how it reports, and all of them are optional. You set them under `with:`.

| Input | Default | Meaning |
| --- | --- | --- |
| `files` | all root documents | Documents to check, separated by spaces or line breaks. |
| `args` | none | Extra arguments for `satex lint`, such as `--texlive 2022..`. |
| `format` | `github` | `github` writes annotations. `sarif` writes SARIF files, the format of code scanning, to `sarif-dir`. Any other format of `satex lint` goes to the log. |
| `fail-on` | `satex lint`'s default | Which findings fail the step: `error`, `warning`, `incomplete` or `never`. Passed to `satex lint --fail-on`. The default is `lints.fail-on` in `satex.yaml`, else `error`. |
| `upload-sarif` | `false` | With `format: sarif`, upload the files to code scanning. |
| `sarif-dir` | `satex-sarif` | Directory of the SARIF files, one per root document. |
| `version` | the action's tag | A release tag such as `v1.2.3`, or `latest`. If you use the action at a commit or at `v1`, it takes the release that commit's `Cargo.toml` names. A download must match its checksum in the file `SHA256SUMS` of the release. |
| `binary` | none | A `satex` binary to use instead of a download. |
| `texlive` | `auto` | `auto` installs TeX Live only when the runner has none, `true` always, `false` never. |
| `texlive-version` | `latest` | The TeX Live release to install, a year or `latest`. |
| `texlive-packages` | none | TeX Live packages to install, one per line, on top of TeX Live's small installation (`scheme-small`: LaTeX and a limited set of common packages). |
| `texlive-cache` | `true` | Keep the installed TeX Live between runs. |
| `cache` | `true` | Keep SaTeX's caches between runs. `false` turns off restoring and saving. |
| `cache-restore` | `true` | Restore the caches of an earlier run. `false` starts empty. |
| `cache-save` | `auto` | `auto` saves when a cache changed, except in pull requests from forks. `true` saves in those too, `false` never saves. |
| `cache-key` | none | Extra part of the cache key, to keep the jobs of one repository apart. |
| `cache-dir` | empty | Folder of the caches. A relative path starts at the workspace. Empty: a folder in the runner's temporary directory. |
| `kernel` | `auto` | Which [ready-made kernel cache](#ready-made-latex-kernels) to download: `small` (made for `scheme-small`), `full` (made for a full TeX Live), or `false` to build it on the runner. `auto` takes `small` if the action installed TeX Live and `full` otherwise. |
| `working-directory` | `.` | The project's directory. |

The outputs are `version` (the release in use), `sarif-dir` (the SARIF directory) and `cache-changed` (`false` if the run needed only what the caches held).

## TeX Live

The check needs a TeX installation on the machine that runs it, just as your compile does.

SaTeX reads `latex.ltx`, your class and your packages from a TeX installation. Without one it knows only TeX's built-in commands, reports `no-format`, and can say little about a LaTeX document. The Ubuntu runners have no TeX, so with `texlive: auto` the action installs one with [setup-texlive-action](https://github.com/TeX-Live/setup-texlive-action). To skip the installation, run the job in a TeX Live container or install TeX Live yourself and keep `auto`.

## Caching

Reading LaTeX and your packages takes most of the time of a first run, so the action keeps that work for the next run. You do not need to set up anything.

SaTeX stores the LaTeX kernel as it has read it from `latex.ltx` (the *kernel cache*), one cache for each package and the last run of each document, so a later run does less work. The action keeps this folder with `actions/cache`.

The cache key holds the SaTeX version, `cache-key`, the operating system and processor, the TeX Live release and the content of `satex.yaml`. If no entry matches, the newest one for another `satex.yaml` is used. The action saves the folder only when a cache changed, also after a failed check. SaTeX compares every restored cache with the files it was made from, so an old entry only costs a rebuild and never changes a finding.

Each run prints one line, for example:

```text
satex cache: reused 1 kernel, 24 packages, 1 stored run, built nothing
```

A pull request from a fork reads the caches but saves none. Other runs could not see them. In a workflow that runs on `pull_request_target`, what the fork's run saved would even reach the base branch.

## Ready-made LaTeX kernels

Even a first run can skip reading LaTeX itself, because each release of SaTeX ships that result for download.

A release carries the kernel cache for pdfTeX and XeTeX, so that the runner does not have to build it. There is one for a `scheme-small` installation of each TeX Live release from 2019 on, and one for a full installation of the newest release only. The action downloads one when the caches have no kernel yet and checks it against the release's checksum file `SHA256SUMS`. SaTeX uses it only if every file it was built from is the same on the runner. Otherwise, for example after a TeX Live update, the runner builds its own. The LuaTeX kernel is always built on the runner.

Outside the action, `satex cache fetch` downloads the same kernels (`--scheme small` for a `scheme-small` installation).

## Code scanning

Use this if you want the findings collected on the Security tab of your repository, where GitHub tracks them over time.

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

The findings show up under Security, Code scanning. With `fail-on: never` the findings do not fail the step. Whether they block a pull request is then up to the code scanning settings of your repository on GitHub.

## Exit codes

The exit code decides whether the step passes or fails, and so whether it can block a pull request.

The step ends with the exit code of `satex lint`, the worst one if it ran once per document. It is 1 if a finding reaches the `fail-on` level (by default an error) or if SaTeX could not run, and 2 for wrong arguments. With `incomplete` it is also 1 if the run did not check everything, for example because a package was not read or a limit cut the run short. `never` passes all findings, but still fails if SaTeX could not run. See the [command line page](cli.md#exit-codes).

## Other CI systems

You can run the same check without GitHub Actions, with the program or with a container image.

Install the binary from a [release](https://github.com/EagleoutIce/satex-analyzer/releases) or use the container image `ghcr.io/eagleoutice/satex`. Then run `satex lint --format github` (annotations) or `--format sarif`. Keep the folder `SATEX_CACHE` between runs.

The image holds LaTeX with the recommended packages and fonts, `latexmk` and the kernel cache. Mount your project as the working directory. The first command below checks it. The second one serves the [language server](lsp.md) over TCP. An editor has to send the secret that you set in `SATEX_LSP_TOKEN` (here `secret`, pick your own) as `initializationOptions.token` in its language server settings:

```sh
docker run --rm -v "$PWD:/work" ghcr.io/eagleoutice/satex lint -f main.tex
docker run --rm -p 127.0.0.1:2087:2087 -e SATEX_LSP_TOKEN=secret -v "$PWD:/work" ghcr.io/eagleoutice/satex lsp --host 0.0.0.0 --port 2087
```

The container runs as user `satex` (uid 1000). If a command has to write into a folder of another user, add `--user "$(id -u):$(id -g)"`. `docker build -t satex .` builds the image from the repository. `--build-arg TEX_PACKAGES=texlive-full` installs every TeX Live package, which makes the image about 5 GB larger.
