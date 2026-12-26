//! How a run differs from the one before it, by the parts an answer may have read ([`crate::util::seen`]).

use super::provisional::same;
use super::{Analysis, FormatInfo};
use crate::analysis::facts::Facts;
use crate::analysis::graph::DependencyGraph;
use crate::util::seen::*;

impl Analysis {
    /// The [`Seen`] parts in which this run differs from `prior`, or what else does. An answer made of
    /// `prior` that read none of them is this run's too. What a run cost (its clock, counts of work, the caches it
    /// met) is no part: an answer tells steps alone ([`Analysis::tex_steps`]). Each field is listed, so a new one is
    /// decided here.
    #[rustfmt::skip]
    pub fn apart(&self, prior: &Analysis) -> Result<Parts, String> {
        let Analysis { interner, graph, calls, observed, files, main_file, literate, project, plugins, distribution, document_depth,
            preamble_cost, entry, format, config, settings, metadata, kernel_sites, fonts, font_states, env, wild, catcodes,
            facts, exhausted, stopped, limits, written, written_runs, origins, preamble, kernel,
            // its cost
            cached_files: _, trace: _, typeset: _, steps: _, step_epoch: _, load_steps: _, served_steps: _, lines: _, journal_size: _,
            held_tokens_left: _, loop_heads: _, peak_paths: _, peak_output_paths: _, forks: _, output_forks: _, call_memo: _,
            call_memo_carried: _, hot: _, joined_slots: _, memory_reported: _, untyped: _, package_caches: _, class_caches: _,
            build_runs: _, timings: _, started: _, caching: _, build_pending: _, build_files: _, stored: _, run: _, since: _, sandboxes: _,
            // made of the definitions alone
            defined: _,
            // answers: who asks reads what made them, or [`OPEN`]
            probes: _, faults: _, context_probes: _, takes: _, role_sources: _, tagging: _, probed_roles: _, bib: _,
            scope_rows: _, explained: _, said: _ } = prior;
        let Facts { defs, touched, job_ended, written_files, absent, found, unread, raw_read, shapes, types, length_fonts, vars,
            letters, expansions, loads, occurrences, literals, diagnostics, skips, csnames, slots, groups, raised, spaces,
            kept_spaces, paragraph_enders, reads, overfull, conditionals, quantities, colors, items, label_counters, color_uses,
            color_stack, text, lines } = facts;
        let DependencyGraph { vertices, .. } = graph;
        let f = &self.facts;
        let bound = |a: Option<&crate::engine::env::Env>, b: Option<&crate::engine::env::Env>| match (a, b) {
            (Some(a), Some(b)) => a.differing(b).is_empty(),
            (a, b) => a.is_none() && b.is_none(),
        };
        let alike = [
            ((self.interner.holds(interner) || interner.holds(&self.interner))
                && self.interner.typed_names() == interner.typed_names(), "names"),
            ((&self.files, self.main_file, &self.kernel_sites) == (files, *main_file, kernel_sites), "files"),
            ((&self.fonts, &self.font_states) == (fonts, font_states), "fonts"),
            ((&self.wild, &self.catcodes) == (wild, catcodes), "category codes"),
            ((self.exhausted, &self.stopped, &self.limits) == (*exhausted, stopped, limits), "limits"),
            ((&self.written, &self.origins) == (written, origins), "files written"),
            ((self.document_depth, self.preamble_cost) == (*document_depth, *preamble_cost), "steps before the document"),
            (same(&self.format.as_ref().map(FormatInfo::read), &format.as_ref().map(FormatInfo::read)), "format"),
            (same(&(&self.entry, &self.config, &self.metadata), &(entry, config, metadata)), "preamble"),
            (same(&(&self.literate, &self.project, &self.plugins, &self.distribution), &(literate, project, plugins, distribution)), "setup"),
            (same(&self.settings, settings) && same(self.settings.users(), settings.users()), "settings"),
            (bound(self.preamble.as_ref().map(|p| &p.0), preamble.as_ref().map(|p| &p.0))
                && self.preamble.as_ref().map(|p| &p.1) == preamble.as_ref().map(|p| &p.1)
                && bound(self.kernel.as_deref(), kernel.as_deref()), "bindings before the document"),
            ((&f.loads, &f.vars, &f.shapes) == (loads, vars, shapes), "loads"),
            ((f.job_ended, &f.written_files, &f.absent, &f.found, &f.unread, &f.raw_read)
                == (*job_ended, written_files, absent, found, unread, raw_read), "files met"),
            ((&f.items, &f.label_counters) == (items, label_counters), "labels"),
            ((&f.colors, &f.color_uses, &f.color_stack) == (colors, color_uses, color_stack), "colors"),
        ];
        let unlike: Vec<&str> = alike.into_iter().filter(|(alike, _)| !alike).map(|(_, what)| what).collect();
        if !unlike.is_empty() {
            let i = self.interner.alike(interner);
            let name = |of: &crate::engine::tex::Interner| of.names().get(i).unwrap_or_default().to_string();
            return Err(match unlike.contains(&"names") {
                true => format!("{} (`{}` is `{}`)", unlike.join(", "), name(interner), name(&self.interner)),
                false => {
                    let now = [self.preamble.as_ref().map(|p| &p.0), self.kernel.as_deref()];
                    let then = [preamble.as_ref().map(|p| &p.0), kernel.as_deref()];
                    let slots = now.into_iter().zip(then).filter_map(|(a, b)| Some(a?.differing(b?))).flatten();
                    let names = self.interner.names();
                    let held = slots.take(3).filter_map(|s| names.get(s as usize));
                    let named: Vec<String> = held.map(|n| format!("`{n}`")).collect();
                    match named.is_empty() {
                        true => unlike.join(", "),
                        false => format!("{} ({})", unlike.join(", "), named.join(", ")),
                    }
                }
            });
        }
        let parts = [
            (self.interner.len() == interner.len(), NAMES),
            (self.interner.len() >= interner.len(), NAMES_HELD),
            (f.text.chars == text.chars && same(&*f.text, &**text), TEXT),
            (f.fonts_set() == facts.fonts_set(), FONTS_SET),
            (f.spaces == *spaces && f.kept_spaces == *kept_spaces, SPACES),
            (f.lines == *lines, LINES),
            (f.types == *types, TYPES),
            (f.length_fonts == *length_fonts, FONTS_OF_LENGTHS),
            (f.overfull == *overfull, OVERFULL),
            (f.quantities == *quantities, QUANTITIES),
            (f.csnames == *csnames && f.slots == *slots, CSNAMES),
            (f.reads == *reads, READS),
            (f.literals == *literals, LITERALS),
            (f.expansions == *expansions, EXPANSIONS),
            (f.occurrences == *occurrences, OCCURRENCES),
            (self.graph.vertices == *vertices, VERTICES),
            (self.graph.edges_alike(graph), EDGES),
            (self.env.differing(env).is_empty(), ENV),
            (self.steps == prior.steps && self.call_memo[2] == prior.call_memo[2], STEPS),
            (self.written_runs == *written_runs, BUILD),
            (f.defs == *defs, DEFINITIONS),
            (f.touched == *touched, FOOTPRINTS),
            ((&self.calls, &self.observed) == (calls, observed), CALLS),
            ((&f.letters, &f.groups, &f.paragraph_enders, &f.conditionals) == (letters, groups, paragraph_enders, conditionals), GROUPS),
            ((&f.diagnostics, &f.skips, &f.raised) == (diagnostics, skips, raised), DIAGNOSTICS),
        ];
        Ok(parts.iter().filter(|(alike, _)| !alike).map(|(_, part)| part).sum::<Parts>() | OPEN)
    }
}
