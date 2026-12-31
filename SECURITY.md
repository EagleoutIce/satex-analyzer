# Security

SaTeX reads documents and projects of strangers. This page says what bounds them.

## Limits

- **Settings.** A project's `satex.yaml` and a document's `%\satex@configure` only lower what a run may take. Your own config, `--config` and `--set` raise a limit, or lift it with 0, and so does a folder you trust (`satex compile --trust`). The trusted folders are recorded by path in your own cache folder, so a project cannot trust itself and a copy of a trusted one is not trusted.
- **Search paths.** Below a `//` entry that a project names, SaTeX follows links out of the project as TeX does, up to `limits.search_entries` files and folders, and keeps one folder in 25 of that. It says when it stops there. A path in your own environment is searched whole.
- **Archives.** `archive.max_size`, `archive.max_file` and `archive.max_files` hold while an archive unpacks, before its bytes are made. Folders count as files, and no name is longer than 4096 bytes.
- **Fonts.** A font that maps more codes than Unicode has, or lists more than a million layout features, is not read.
- **Included PDFs.** Its size is read in one walk over the file, and its streams unpack to 64 MiB together. Past that its size is unknown.

## Files

- **Files satex writes.** Each is made new under a name of its own and renamed into place, so a link that stands there is replaced and never followed. Only a device such as `/dev/stdout` is written in place.
- **Files TeX writes.** TeX itself writes through a link. In a folder you do not trust, `satex compile` refuses to build when an output file of the document, or an `.aux` up to three folders deep, is a link out of the project. A link under another name that the document's own `\openout` writes to is not looked for.
- **Environment.** `.satex-build` holds a digest of the variables TeX reads, keyed with a secret in your cache folder, and never their values. Git ignores the folder.
- **Previews.** Pictures of arrows, shapes, patterns and fonts are drawn by TeX without shell escape and with `openin_any=p` and `openout_any=p`. A name with other signs than letters, digits, spaces and `-_.'*|<>()+` gets no picture.
- **Link checks.** With `lints.links.network` on, only links written out in the project's own files are asked, and none when the document read a file outside the project that `foreign-read` reports. That such a file is missing can still show in whether any link is asked.
- **Caches.** Pruning and clearing delete only files with names satex gives. The cache folders are readable by you alone, unless you made them yourself before.

## Servers, pages and releases

- **Local servers.** Every TCP listener asks for a secret: `satex gui` and `cargo playground` take it from the address they print, `satex lsp` from `SATEX_LSP_TOKEN` or from stderr. The secret keeps other users and programs that cannot read your files or terminal out, not programs running as you with that access. `satex gui` starts the browser with a file only you can read, which leads to that address, so the secret is in no command line. A TCP `satex lsp` serves a connection once it told the secret and closes every other. One limit: a browser sends the page's cookie to every port of `127.0.0.1`, so a server another user runs there gets it once your browser asks that server for a page.
- **Editor cards and pages.** Project text in Markdown is escaped and links only to web pages and files. The local pages run their own scripts only (Content-Security-Policy), which still allows WebAssembly and blob workers.
- **CI and releases.** Images of publishing jobs are pinned by digest and need a manual bump. The non-blocking test of the newest TeX Live and the version database (`scripts/tlver-ci.sh`, which resolves digests per run) follow their tags. Each release carries a signed provenance and a list of the crates in it.
