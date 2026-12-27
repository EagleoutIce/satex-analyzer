<!-- generated from doc/src/wiki/writing-type-plugins.md.in by satex-doc; do not edit -->

# Writing an editor plugin

This page is for people who want a new helper in the editor, for a kind of text that has none yet. An [editor plugin](type-plugins.md) is added inside SaTeX itself: it is Rust code, one file in `crates/editor/src/lsp/plugins/`, and you build SaTeX with it. The file says which [types](domains.md#argument-types) of text the plugin works on and implements the features it offers. For example, the plugin for lengths:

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

Every feature method has a default that adds nothing, so you write only the ones you need.

| Method | What it adds |
| --- | --- |
| `hover` | a Markdown card. The first enabled plugin that returns one wins |
| `entry` | a link at the end of the hover, from every plugin that has one |
| `complete` | completion items. `None` leaves the position to the next plugin or to SaTeX's own completion |
| `actions` | code actions. Those of all plugins are collected, and a repeated title appears once |
| `view` | a dialog, see [Dialogs](#dialogs-views). Each plugin is asked once per position |
| `lenses`, `colors`, `inlays` | code lenses, color swatches and inlay hints for the whole document |
| `opened_by`, `use_lines`, `manages`, `manage`, `has_manager` | a manager, a list of all entries of one kind, such as the glossary. `opened_by` names the commands that get its lens and hover link. `manages` names what it lists, as menus show it, and without it the manager never opens. `manage` builds the view without a position. `has_manager` must agree with `manage(cx).is_some()` |
| `reuse` | only for an `incremental` plugin, see below |

The list of features in `meta!` names what the plugin does: `hover`, `complete`, `actions`, `view`, `colors`, `inlay`, `lens`, `dialog`, `manage` or `reuse`. The [table of editor support](type-plugins.md#where-each-plugin-works) is built from it, and editors take each plugin's name, features and `manages` from the server. Keep the list in step with the methods you write. Tests check only that each feature name is known, that `manage` comes with `manages`, and that a plugin with `opened_by` lists `lens`, `hover` and `manage`.

A method receives two things. `Cx` holds the finished analysis (`analysis`), the document (`doc`), the file's `path`, the position `pos` and the types found there (`at`). `Hit` is one of those types: the type `ty`, the `prefix` and `suffix` that the LaTeX code adds around the text to form a name, whether the code reads a `file` of that name, whether the text `defines` the name, and whether it is a key's `value`. The text typed so far is `hit.typed`, or else `cx.at.item.typed`.

At a position, each enabled plugin whose `wants(hit)` is true is asked, for each type found there, the most precise type first, in the order of `PLUGINS`. By default `wants` is true when `types()` contains the type. A plugin with no types is not triggered by the text but by where you are, such as inside a `tikzpicture` or a `table`. It is asked once, with a `Ty::Bottom` hit, after the others, and finds its place with `pairs(analysis, path, environment)`.

An `incremental` plugin implements `reuse(edit)` instead. It says whether the last analysis still holds after an edit: `Fresh` (positions outside the edit stay), `Shifted` (the rest of the edited line moves) or `Provisional` (a guess until typing pauses). It decides from what the analysis actually read, and its documentation comment states why that is correct.

To add a plugin:

1. Add the file in `crates/editor/src/lsp/plugins/`, a `mod <name>;` line and an entry in `PLUGINS` (both in `crates/editor/src/lsp/plugins/mod.rs`). The entry's place decides which plugin answers first.
2. Add `pub <name>: Switch` to `TypePlugins` in `crates/tex/src/project/config.rs`, or a struct of its own with an `enabled: bool` field if the plugin has more settings. The field is named like the plugin.
3. Document each setting under `type_plugins.<name>:` in `satex.yaml`, next to the other plugins of its category, with `#!` comment lines and `#! category:` under the plugin's key. The schema and the [configuration page](configuration.md) are generated from it. The categories are listed in `CATEGORIES` in `mod.rs`.
4. Test each feature on a small document through the language server (`tests/it/lsp.rs`, for example the `type_plugins.<name>.enabled=false` cases), including that `enabled: false` removes it.

Make every number a plugin uses a setting. A plugin reads what the analysis found, never a list of command names.

## Dialogs (views)

A dialog is what you build when a hover or a completion list is not enough, for example to edit a table.

`view` returns a dialog as JSON. One renderer, `doc/site/views.ts`, draws it in the playground and in the VS Code webview. Editors without dialogs get the plugin's code actions and hover instead.

```json
{ "title": "Length 12pt", "sections": [ { "kind": "…", … } ] }
```

Each section has a `kind`. The larger editors, `forest`, `page` and `circuit`, have their own renderers in `views.ts` with matching fields. The general kinds are these.

| `kind` | Fields | Shows |
| --- | --- | --- |
| `text` | `markdown` | a note |
| `table` | `columns`, `rows` | a table |
| `actions` | `items: [{title, edits}]` | a button per item that applies its edits |
| `choices` | `placeholder`, `items: [{title, detail, edits}]` | a list you can filter. Choosing an item applies its edits |
| `options` | `node`, `given`, `offered: [{name, default, hint}]` | the options of a class or package as checkboxes, with the resulting command line |
| `converter` | `lo`, `hi` (sp), `units: [{name, sp}]`, `unit`, `decimals`, `range` | a length in every unit. Clicking a unit writes it over `range` |
| `color` | `name`, `rgb`, `models`, `expressions`, `defined: [{name, rgb, css}]`, `pick`, `apply: {title, name, edits}` | the color picker. `${model}`, `${spec}` and `${name}` in the `newText` of `apply` are filled in |
| `drawing` | `range`, `body`, `nodes: [{name, shape, x, y, w, h, line}]`, `grid`, `spacing`, `wrap`, `extra`, `note` | a canvas for the content of a picture. It writes the content over `range`, inside a `tikzpicture` when `wrap` is set, followed by `extra` |
| `history` | `name`, `trace`, `history: {entries, earlier, other, undefined_elsewhere}`, `histories: {name: history}` | the changes of a command's definition, newest first, then those under other conditions. A name in `histories` opens its own history. `trace` asks the editor to trace a call (`ctx.trace`) |
| `records` | `placeholder`, `sorts`, `focus`, `items: [{title, detail, badge, search, sort, fields, forms, table, actions}]`, `add: {title, kinds: [{name, fields, edit}]}` | a manager: a list you can search and sort. An entry opens to its fields, further forms, a table and buttons |

Edits are LSP `TextEdit`s on the document the dialog was opened for, or a WorkspaceEdit (`{changes: {uri: [TextEdit]}}`), which may change another file. In `records`, every `edit` is a WorkspaceEdit. A field is `{name, value, edit}`, and its `newText` holds `${value}`. A form's fields name the variables of its template, written `${key}`. An action with `disabled` shows that reason and applies nothing. Nothing is applied while the braces of a value do not match.

A new kind needs a renderer: `satexViews.RENDER[kind] = (section, view, ctx) => element`. The parts that need no web page are tested with `node doc/site/views.test.mjs`.
