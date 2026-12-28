<!-- generated from doc/src/wiki/writing-type-plugins.md.in by satex-doc; do not edit -->

# Writing an editor plugin

A plugin is one Rust file in `crates/editor/src/lsp/plugins/`, built into SaTeX ([the existing ones](type-plugins.md)). It names the [types](domains.md#argument-types) of text it works on and implements the features it offers:

```rust
pub(super) struct Units;

impl TypePlugin for Units {
    meta!(
        units,                                   // its key under `type_plugins:`
        "hover",                                 // widget, hover, completion, lint, incremental or build
        &[Ty::Dimen, Ty::Glue, Ty::Reg(RegKind::Dimen), Ty::Reg(RegKind::Skip)],  // the types it works on
        &["hover", "complete", "view"],          // the features it implements
        "a length in every unit, each value a click that writes it, and a converter view"
    );

    fn hover(&self, cx: &Cx, hit: &Hit) -> Option<String> { … }   // Markdown
    fn complete(&self, cx: &Cx, hit: &Hit) -> Option<Vec<CompletionItem>> { … }
    fn view(&self, cx: &Cx, hit: &Hit) -> Option<Json> { … }      // a dialog
}
```

Write only the methods you need. `cx` holds the analysis, the document and the position. `hit` is the text found there: its type, what was typed and what the LaTeX code adds around it.

| Method | What it adds |
| --- | --- |
| `hover` | a card. The first plugin that returns one wins |
| `entry` | a link at the end of the hover |
| `complete` | completion items. `None` leaves the position to others |
| `actions` | code actions |
| `view` | a [dialog](#dialogs-views) |
| `lenses`, `colors`, `inlays` | lines above code, swatches and hints for the whole document |
| `opened_by`, `use_lines`, `manages`, `manage`, `has_manager` | a list of all entries of one kind. `opened_by` names the commands that get its link, and without `manages` it never opens |
| `reuse` | says whether the last analysis still holds after an edit: `Fresh`, `Shifted` or `Provisional` |

The feature names in `meta!` fill the [support table](type-plugins.md#where-each-plugin-works), so keep them in step with your methods.

A plugin is asked wherever one of its types stands. A plugin without types is asked once per position and finds its place itself, for example with `pairs(analysis, path, "tikzpicture")`. It reads what the analysis found, never a list of command names.

To add one:

1. Add the file, a `mod <name>;` line and an entry in `PLUGINS` in `plugins/mod.rs`. The order there decides who answers first.
2. Add `pub <name>: Switch` to `TypePlugins` in `crates/tex/src/project/config.rs`, or your own struct with `enabled: bool` for more settings. Make every number the plugin uses a setting.
3. Document the settings under `type_plugins.<name>:` in `satex.yaml` with `#!` comments and `#! category:`.
4. Test each feature in `tests/it/lsp.rs`, including `enabled: false`.

## Dialogs (views)

`view` returns JSON, which `doc/site/views.ts` draws in the playground and in VS Code:

```json
{ "title": "Length 12pt", "sections": [ { "kind": "…", … } ] }
```

| `kind` | Fields | Shows |
| --- | --- | --- |
| `text` | `markdown` | a note |
| `table` | `columns`, `rows` | a table |
| `actions` | `items: [{title, edits}]` | buttons |
| `choices` | `placeholder`, `items: [{title, detail, edits}]` | a list to filter |
| `options` | `node`, `given`, `offered: [{name, default, hint}]` | checkboxes for class or package options |
| `converter` | `lo`, `hi` (sp), `units: [{name, sp}]`, `unit`, `decimals`, `range` | a length in every unit |
| `color` | `name`, `rgb`, `models`, `expressions`, `defined: [{name, rgb, css}]`, `pick`, `apply: {title, name, edits}` | the color picker |
| `drawing` | `range`, `body`, `nodes: [{name, shape, x, y, w, h, line}]`, `grid`, `spacing`, `wrap`, `extra`, `note` | the TikZ canvas |
| `history` | `name`, `trace`, `history: {entries, earlier, other, undefined_elsewhere}`, `histories: {name: history}` | a command's definitions |
| `records` | `placeholder`, `sorts`, `focus`, `items: [{title, detail, badge, search, sort, fields, forms, table, actions}]`, `add: {title, kinds: [{name, fields, edit}]}` | a list of entries |

`forest`, `page` and `circuit` have renderers of their own. `edits` are LSP `TextEdit`s on the open document or a WorkspaceEdit, and in `records` always a WorkspaceEdit. A field is `{name, value, edit}` with `${value}` in its `newText`. A new kind needs `satexViews.RENDER[kind] = (section, view, ctx) => element`, tested by `node doc/site/views.test.mjs`.
