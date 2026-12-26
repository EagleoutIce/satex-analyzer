<!-- generated from doc/src/wiki/writing-type-plugins.md.in by satex-doc; do not edit -->

# Writing an editor plugin

An [editor plugin](type-plugins.md) is one file in `crates/editor/src/lsp/plugins/`. It names the types of the lattice it triggers on and implements the features it has. Every feature has a default that adds nothing.

```rust
pub(super) struct Units;

impl TypePlugin for Units {
    fn name(&self) -> &'static str { "units" }            // its key under `type_plugins:`
    fn about(&self) -> &'static str { "a length in every unit" }
    fn category(&self) -> &'static str { "hover" }         // widget, hover, completion, lint, incremental or build
    fn types(&self) -> &'static [Ty] { &[Ty::Dimen, Ty::Glue] }
    fn features(&self) -> &'static [&'static str] { &["hover", "actions", "view"] }
    fn enabled(&self, cfg: &TypePlugins) -> bool { cfg.units.enabled }
    fn hover(&self, cx: &Cx, hit: &Hit) -> Option<String> { … }   // Markdown
    fn actions(&self, cx: &Cx, hit: &Hit) -> Vec<CodeAction> { … }
    fn view(&self, cx: &Cx, hit: &Hit) -> Option<Json> { … }      // a dialog
}
```

A plugin implements only the features it has. The others keep their default, which adds nothing.

| Method | What it does |
| --- | --- |
| `hover` | a Markdown card. The first enabled plugin that returns one wins |
| `entry` | a link appended to the hover, from every plugin that has one |
| `complete` | completion items. `None` leaves the hit to the next plugin or the core |
| `actions` | code actions. Those of all plugins are collected, a repeated title once |
| `view` | a dialog, see [Views](#views). Each plugin is asked once per position |
| `lenses`, `colors`, `inlays` | whole-document features: code lenses, color swatches, inlay hints |
| `opened_by`, `use_lines`, `manages`, `manage`, `has_manager` | a manager of all names of one kind, as the glossary. `opened_by` names the commands that get its lens and hover link. `manages` names what it lists, as menus show it: without it the manager never opens. `manage` builds the view without a position. `has_manager` must agree with `manage(cx).is_some()` |
| `reuse` | for an `incremental` plugin only, see below |

`features()` must list exactly the methods you implement, by these names: `hover`, `complete`, `actions`, `view`, `colors`, `inlay`, `lens`, `dialog` and `manage`. The editor support table is built from it, and a test fails for a name it does not know. Clients take each plugin's name, features and `manages` from the server (`initialize`'s `experimental.satex`), never from lists of their own.

`Cx` holds the run (`analysis`), the document (`doc`), the file's `path`, the position `pos` and the types found there (`at`). `Hit` is one of those types: `ty`, the `prefix` and `suffix` the code adds to form the name, whether the code reads a `file` so named, whether the text `defines` the name, and whether it is a key's `value`. The typed text is `hit.typed`, else `cx.at.item.typed`.

The registry asks each enabled plugin whose `wants(hit)` is true, in the order of `PLUGINS`. By default that means `types()` containing the hit's type. A plugin with no `types()` is triggered by the run's place (an environment the run reached, as `table` and `tikz`): it is asked once, with a `Ty::Bottom` hit, and finds its place with `pairs(analysis, path, environment)`. An `incremental` plugin implements `reuse(edit)` instead: whether the last run still holds after the edit, `Fresh` (positions outside the edit stay), `Shifted` (the edited line's rest moves) or `Provisional`. It is decided from the run's facts and stated as a soundness condition on its doc comment.

Steps:

1. Add the file in `crates/editor/src/lsp/plugins/`, a `mod <name>;` line and an entry in `PLUGINS` (both in `crates/editor/src/lsp/plugins/mod.rs`). The entry's place sets which plugin answers first.
2. Add `pub <name>: Switch` to `TypePlugins` (`crates/tex/src/project/config.rs`), or a struct of its own with `enabled: bool` if the plugin has more settings. The field must be spelled as `name()` returns it.
3. Document each setting under `type_plugins.<name>:` in `satex.yaml`, among the plugins of its category, with `#!` lines and `#! category:` under the plugin's key. The schema and the [configuration page](configuration.md) follow from it. The category is one of those of `CATEGORIES` in `mod.rs`.
4. Test each feature on a small document through the language server (`tests/it/lsp.rs`, see its `type_plugins.<name>.enabled=false` cases), and that `enabled: false` removes it.

Every number a plugin uses is a setting. A plugin reads the run's facts, never a list of command names.

## Views

`view` returns a dialog as JSON. One renderer, `doc/site/views.ts`, draws it in the playground and in the VS Code webview. Clients without views get the plugin's code actions and hover.

The `kind`s below are the general ones. The larger editors, `forest`, `page` and `circuit`, have a renderer of their own in `views.ts` with fields to match.

```json
{ "title": "Length 12pt", "sections": [ { "kind": "…", … } ] }
```

| `kind` | Fields | Shows |
| --- | --- | --- |
| `text` | `markdown` | a note |
| `table` | `columns`, `rows` | a table |
| `actions` | `items: [{title, edits}]` | a button per item, which applies its edits |
| `choices` | `placeholder`, `items: [{title, detail, edits}]` | a filterable list, a choice applies its edits |
| `converter` | `lo`, `hi` (sp), `units: [{name, sp}]`, `unit`, `decimals`, `range` | a length in every unit, clicking a unit writes it over `range` |
| `color` | `name`, `rgb`, `models`, `expressions`, `defined: [{name, rgb, css}]`, `pick`, `apply: {title, name, edits}` | the picker, `apply`'s `newText` holds `${model}`, `${spec}`, `${name}` |
| `drawing` | `range`, `body`, `nodes: [{name, shape, x, y, w, h, line}]`, `grid`, `spacing`, `wrap`, `extra`, `note` | a canvas of a picture's body. It writes the body over `range`, wrapped in a `tikzpicture` when `wrap`, plus `extra` |
| `history` | `name`, `trace`, `history: {entries, earlier, other, undefined_elsewhere}`, `histories: {name: history}` | a command's definition events newest first, then those on other paths. A name in `histories` opens its own, `trace` asks the client to trace a call (`ctx.trace`) |
| `records` | `placeholder`, `sorts`, `focus`, `items: [{title, detail, badge, search, sort, fields, forms, table, actions}]`, `add: {title, kinds: [{name, fields, edit}]}` | a manager: a searchable, sortable list, a record opens to a form of its fields, more forms, a table and buttons |

In `records`, every `edit` is a WorkspaceEdit (`{changes: {uri: [TextEdit]}}`), so a record may write another file. A field is `{name, value, edit}`, and its `newText` holds `${value}`. A form's fields name the template variables, as `${key}`. An action with `disabled` shows the reason and applies nothing. The renderer applies nothing while a value's braces do not balance.

Edits are LSP `TextEdit`s on the document the view was asked for, or a WorkspaceEdit. A new kind needs a renderer: `satexViews.RENDER[kind] = (section, view, ctx) => element`. The models that need no page are tested in node: `node doc/site/views.test.mjs`.
