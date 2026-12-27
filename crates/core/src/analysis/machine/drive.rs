//! The main loop: lines, calls, progress and errors.

use super::*;

/// Steps between two progress reports.
const PROGRESS_EVERY: u64 = 2048;

impl<'a> Machine<'a> {
    /// Runs `text` as a file of its own, with `@` a letter as while `\document` reads the `.aux` file.
    /// Returns the names it defined that are still defined. A line stopped by its budget leaves input,
    /// conditionals and groups behind: they are dropped, or every later line would run inside them.
    /// Frames go through `pop_frame`, which also stops counting their calls as open.
    pub fn run_line(&mut self, text: &str) -> Vec<String> {
        self.run_line_budget(text, self.cfg.limits.replay_steps)
    }

    /// [`Machine::run_line`] with its own step budget.
    pub fn run_line_budget(&mut self, text: &str, budget: u64) -> Vec<String> {
        let file = self.register_file("\u{2}line".into(), LoadKind::Input);
        let (input, conds, groups) = (self.input.len(), self.conds.len(), self.env.group_level());
        self.catcodes.set('@', Catcode::Letter);
        self.line_defined = Some(Vec::new());
        self.input.push(Frame::file(Mouth::new(text, file)));
        self.halted = false;
        self.out.exhausted = false;
        self.rebase_steps(0);
        self.budget = Some(budget);
        crate::util::seen::own(|| self.run());
        self.budget = None;
        let defined = self.line_defined.take().unwrap_or_default();
        let defined: Vec<_> = defined
            .into_iter()
            .filter(|&sym| self.env.is_defined(sym))
            .map(|sym| self.out.interner.name(sym).to_string())
            .collect();
        while self.input.len() > input {
            self.pop_frame();
        }
        self.drop_conditionals(conds);
        while self.env.group_level() > groups {
            self.env.pop_group(&mut self.catcodes);
        }
        defined
    }

    /// Runs `sym` on `text` read from a file of its own, until the main loop takes one of those characters
    /// itself, or the input or budget ends.
    pub fn run_probe(&mut self, sym: Sym, text: &str) -> crate::analysis::probe::Watch {
        self.run_call(sym, &[], text)
    }

    /// Notes from here on which names this machine reads ([`crate::engine::env::Env::use_times`]), on top of
    /// those it noted before.
    pub(crate) fn note_reads(&mut self) {
        let read = self.env.use_times();
        self.env.note_own();
        self.env.touched.track(read, 1, self.out.steps);
        self.env.kind_touched.track(Vec::new(), 1, self.out.steps);
    }

    /// Enters the document body (a package's run ends in its preamble), with a budget a `\begin{document}` needs.
    pub(crate) fn enter_document(&mut self) {
        if self.out.interner.lookup("document").is_some_and(|d| self.env.is_defined(d)) {
            let budget = self.cfg.limits.replay_steps.max(self.cfg.limits.probe_steps.saturating_mul(20));
            self.run_line_budget("\\begin{document}", budget);
        }
    }

    /// A copy to run a probe in, which leaves this machine as it is. Its time is its own, or the lint's.
    pub fn beside(&self) -> Self {
        let mut machine = self.clone();
        machine.started = crate::analysis::probe::run_started().unwrap_or_else(std::time::Instant::now);
        machine
    }

    /// [`Machine::run_probe`] with `args` read right after the name: a call
    /// whose arguments hold unknown text ([`Machine::braced_unknown`]).
    pub fn run_call(&mut self, sym: Sym, args: &[Token], text: &str) -> crate::analysis::probe::Watch {
        let file = self.register_file("\u{2}probe".into(), LoadKind::Input);
        // the call's own budget: what ran before (`\begin{document}`) is not its
        self.rebase_steps(0);
        self.note_reads();
        (self.halted, self.out.exhausted) = (false, false);
        self.probe = Some(Box::new(crate::analysis::probe::Watch::new(file, sym)));
        self.input.push(Frame::file(Mouth::new(text, file)));
        let call = Token { tok: Tok::Cs(sym), span: Span::default() };
        // what it writes and the names it reads are this call's, whose text is the probe file
        self.file_call = Some((sym, Span::new(file, 1, 1)));
        self.push_tokens(std::iter::once(call).chain(args.iter().copied()).collect());
        self.run();
        // its frame gone: read whole
        let read = self.probe_read().unwrap_or(text.len());
        let mut watch = *self.probe.take().expect("set above");
        watch.exhausted = watch.reached.is_none() && (self.halted || self.out.exhausted);
        watch.read = read.max(watch.taken);
        watch.steps = self.out.steps;
        watch.switch = self.out.interner.lookup("ifP").is_some_and(|s| self.is_switch(s));
        let interner = &self.out.interner;
        let catcodes = &self.catcodes;
        let typable = |t: &Token| match t.tok {
            Tok::Chr(c, cat) => cat == Catcode::Space || catcodes.get(c) == cat,
            _ => true,
        };
        let marker = interner.lookup("c_novalue_tl");
        let marked = marker.and_then(|m| self.env.meaning(m).as_macro().map(|m| m.replacement_text.clone()));
        let no_value = |toks: &[Token]| match toks {
            [Token { tok: Tok::Cs(s), .. }] => Some(*s) == marker || interner.name(*s) == "NoValue",
            _ => marked.as_ref().is_some_and(|m| toks.iter().map(|t| t.tok).eq(m.iter().map(|t| t.tok))),
        };
        watch.render(|toks| toks.iter().all(typable).then(|| crate::engine::tex::detokenize(toks, interner)), no_value);
        watch
    }

    /// A probe run reached a prompt: the command read what its file has
    /// read so far, less what a lookahead gave back (§ 325), and the run
    /// ends there.
    pub(crate) fn probe_waits(&mut self) {
        let read = self.probe_read();
        if let Some(watch) = &mut self.probe {
            watch.reached = watch.reached.or(read);
        }
        self.halted = true;
    }

    /// How many characters of the probe's file the command has read: what the file gave, less what a lookahead
    /// gave back (§ 325).
    pub(crate) fn probe_read(&self) -> Option<usize> {
        let file = self.probe.as_ref()?.file;
        let given = self.input.iter().filter_map(|f| if let Frame::Returned(ts) = f { Some(ts) } else { None });
        let given = given.flatten().filter(|t| t.span.file == file && self.recent_file_spans.contains(&t.span));
        given
            .map(|t| t.span.col.saturating_sub(1) as usize)
            .min()
            .or_else(|| self.reading(file).map(|mouth| mouth.here().col.saturating_sub(1) as usize))
    }

    /// The probed name is the conditional `by`, whose test is read (tex.web § 498): the run ends here, as the text of
    /// its arms is no argument (§§ 494-500).
    pub(crate) fn probe_tested(&mut self, by: Sym) -> bool {
        let own = self.probe.as_ref().is_some_and(|w| w.sym == by);
        if own {
            self.probe_waits();
            self.probe.iter_mut().for_each(|w| w.tested = true);
        }
        own
    }

    /// Whether the main loop took a probe character straight from its file:
    /// the command being probed did not consume it.
    pub(super) fn probe_reached(&mut self, token: Token) -> bool {
        // a group where a command awaits its operand is that command's math field, though the main loop reads it
        // (tex.web § 1151 `scan_math`), up to the brace that closes it
        let awaited = self.math_operand.is_some() && matches!(token.tok, Tok::Chr(_, Catcode::Begin));
        let Some(watch) = &mut self.probe else { return false };
        if token.span.file != watch.file {
            return false;
        }
        if let Some(depth) = watch.operand.or(awaited.then_some(0)) {
            let depth = match token.tok {
                Tok::Chr(_, Catcode::Begin) => depth + 1,
                Tok::Chr(_, Catcode::End) => depth - 1,
                _ => depth,
            };
            watch.operand = (depth > 0).then_some(depth);
            watch.taken = watch.taken.max(token.span.col as usize);
            return false;
        }
        // one a parameter text took comes from the file only given back: read all the same (tex.web § 391)
        if self.last_file != Some(watch.file) || token.span.col as usize <= watch.taken {
            return false;
        }
        let boxed = self.env.nest().is_some_and(|n| n.level);
        let Some(watch) = &mut self.probe else { return false };
        watch.reached = Some(token.span.col.saturating_sub(1) as usize);
        watch.boxed = boxed;
        self.halted = true;
        true
    }

    /// What the build configuration and the source say about the run: its engine, magic
    /// comments, shell escape and kernel. One reader for a run and a [`Analysis::sketch`], so a
    /// build and its analysis choose the same engine.
    pub(super) fn read_plugins(&mut self, source: &str, path: Option<&Path>) {
        self.out.plugins.read_build(&self.cfg, &self.out.project, path);
        if self.cfg.plugins.magic {
            self.out.plugins.read_magic(source, &self.cfg.magic);
        }
        self.out.plugins.read_shell_escape(&self.cfg, &self.out.project);
        let base = self.base.clone();
        self.resolver.develops(self.out.plugins.program.ends_with("-dev"));
        self.out.plugins.read_kernel(&self.cfg, source, &base);
        self.out.plugins.read_class(source, |class| {
            let path = self.resolver.resolve(class, LoadKind::Class, &base)?;
            let text = crate::project::overlay::read_to_string(&path).ok()?;
            Some((path, text))
        });
        let roots = &self.resolver.distribution().roots;
        self.out.plugins.read_made(roots);
    }

    pub fn run(&mut self) {
        // Resolved afresh: a sandbox runs once per written line.
        self.join_commands.clear();
        self.join_hooks.clear();
        // The kernel's own run takes the usual points: every run of a document takes its own here.
        let points = self.cfg.analysis.join_paths_at.clone();
        for point in points {
            if let Some(name) = point.command {
                let sym = self.intern(name.strip_prefix('\\').unwrap_or(&name));
                self.join_commands.push(sym);
            }
            if let Some(hook) = point.hook {
                let sym = self.intern(&format!("__hook {hook}"));
                self.join_hooks.push(sym);
            }
        }
        // Every run starts here, on whatever thread its caller has. The stack's backstop
        // counts from here ([`Machine::nested_out`]).
        crate::project::config::on_stack(self.cfg.limits.stack, |base| {
            let outer = std::mem::replace(&mut self.stack_base, base);
            self.drive(Unit::Command, |_| false);
            self.stack_base = outer;
        });
        // Never silent: every path ended while a file was still being read,
        // with no fatal end and no budget hit.
        let open = self.input.iter().rev().find_map(|f| match f {
            Frame::File { mouth, .. } if !mouth.ending() => Some(mouth.here()),
            _ => None,
        });
        if self.cfg.verbose >= 2 && self.budget.is_none() {
            let mut lines: Vec<_> = self.guard.tally.iter().map(|(k, v)| (*v, *k)).collect();
            lines.sort_unstable_by(|a, b| b.cmp(a));
            for (steps, (file, line)) in lines.into_iter().take(40) {
                crate::util::progress::note!("satex: line steps {steps} at {}:{line}", self.out.short_name(file));
            }
            let mut sites: Vec<_> = self.guard.choices.iter().map(|(k, v)| (*v, *k)).collect();
            sites.sort_unstable_by(|a, b| b.cmp(a));
            for (choices, (file, line)) in sites.into_iter().take(20) {
                crate::util::progress::note!("satex: choices {choices} at {}:{line}", self.out.short_name(file));
            }
        }
        if self.cfg.verbose >= 4 {
            crate::util::progress::note!(
                "satex: run ended: halted {} exhausted {} levels {} open file {:?}",
                self.halted,
                self.out.exhausted,
                self.input.len(),
                open.map(|o| (o.file, o.line))
            );
        }
        // TeX's fatal stop (tex.web § 93): every path halted with input left and no `\end`
        let fatal = open.is_some() && self.halted && !self.job_ended && !self.out.exhausted && self.probe.is_none();
        self.out.stopped = match fatal {
            true => self
                .input
                .iter()
                .filter_map(|f| if let Frame::File { mouth, .. } = f { Some(mouth.here()) } else { None })
                .collect(),
            false => Vec::new(),
        };
        if let Some(at) = open.filter(|_| !self.halted && !self.out.exhausted) {
            let span = Span { file: at.file, line: at.line, col: at.col };
            self.diagnose(
                Severity::Unsupported,
                "analysis-ended-early",
                span,
                "analysis ended early here: all paths were dropped before the input ended".into(),
            );
        }
    }

    /// Never silent: a project file an `\input`, `\include` or `\subfile`
    /// of the document's own files names, which exists but was never
    /// opened, is said where it is named.
    /// A document whose every path ran off its input without `\end`
    /// (`\bye`, `\end{document}`): TeX stops with "*** (job aborted, no
    /// legal \end found)" (tex.web § 360). A file that is no document of its
    /// own (a chapter, a package) ends that way by design.
    /// Whether docstrip itself ran the batch file and ended the job: loaded with `\batchfile` defined, it
    /// inputs that file and calls `\endbatchfile` (docstrip.dtx, `\process@first@batchfile`), so the file TeX
    /// was started on is never read past its `\input docstrip`.
    fn docstrip_ran_the_batch(&mut self) -> bool {
        let batchfile = self.intern("batchfile");
        let facts = &self.out.facts;
        let program = |l: &&crate::analysis::facts::Load| {
            l.status == crate::analysis::facts::LoadStatus::NotFollowed
                && matches!(&*l.name, "docstrip" | "docstrip.tex")
        };
        facts.loads.iter().filter(program).any(|l| {
            let earlier = |d: &crate::analysis::facts::Definition| {
                d.name == batchfile && (d.span.file != l.span.file || d.span.before(l.span.line, l.span.col))
            };
            facts.defs.iter().any(earlier)
        })
    }

    /// A document whose job names no format (no `\documentclass`, `\bye` or `\end`, nor in a project file it
    /// inputs, and none configured) is read with LaTeX's: every finding stands under that, said once.
    pub(super) fn report_assumed_kernel(&mut self, id: FileId) {
        use crate::project::config::Profile;
        let document = matches!(self.cfg.profile, None | Some(Profile::Document | Profile::Plain));
        if !document
            || self.cfg.kernel.is_some()
            || self.out.plugins.source(crate::plugins::Kind::Kernel) != "default"
            || self.out.preamble_unknown().is_some()
        {
            return;
        }
        let text = format!(
            "the document names no format (no `\\documentclass`, `\\bye` or `\\end`): it is read with {}'s",
            self.out.plugins.kernel.as_str()
        );
        self.diagnose(Severity::Assumption, "kernel-assumed", Span::new(id, 0, 0), text);
    }

    pub(super) fn report_missing_end(&mut self, source: &str) {
        // only a kernel satex reads says how a document ends (ConTeXt's `\\stoptext` is not read)
        let read =
            self.out.plugins.kernel.source().is_some() || self.out.plugins.kernel == crate::plugins::Kernel::None;
        let batch = self.out.literate == Some(crate::project::literate::Literate::Ins);
        if self.job_ended
            || batch && self.docstrip_ran_the_batch()
            || self.halted
            || self.out.exhausted
            || !read
            // an empty main file is run as a document too: TeX aborts on it the same way.
            // A batch file is the job TeX was started on: docstrip's `\endbatchfile` is its end.
            || !(crate::plugins::discovery::is_document(source)
                || self.out.plugins.source(crate::plugins::Kind::Kernel) == crate::plugins::BY_COMMANDS
                || source.trim().is_empty()
                || self.inputs_document()
                || batch)
        {
            return;
        }
        let latex = self.out.plugins.kernel == crate::plugins::Kernel::Latex;
        let (file, end) = match (batch, latex) {
            (true, _) => ("batch file", "`\\endbatchfile`"),
            (false, true) => ("document", "`\\end{document}`"),
            (false, false) => ("document", "`\\bye`"),
        };
        // A scan of library code ran past the document's end, which was read as text, not run: that is the
        // analysis' end. Never silent.
        if let Some(opener) = self.ran_off {
            let name = self.out.short_name(opener.file).to_string();
            self.diagnose(
                Severity::Unsupported,
                "analysis-ended-early",
                opener,
                format!(
                    "analysis ended early: a scan begun at {name}:{} read on to the end of the document, past its {end}",
                    opener.line
                ),
            );
            return;
        }
        // Skipped text may have held the closers the end needed: the analysis' end, not the document's.
        if let Some(skip) = self.out.facts.diagnostics.iter().find(|d| d.code == "stalled-line-skipped") {
            let (span, name) = (skip.span, self.out.short_name(skip.span.file).to_string());
            self.diagnose(
                Severity::Unsupported,
                "analysis-ended-early",
                span,
                format!(
                    "analysis ended early: text skipped at {name}:{} may have held what reaches the {end}",
                    span.line
                ),
            );
            return;
        }
        // Said already (all paths dropped): no second finding. Any other row the run rests on (an approximated
        // scan, unknown text run as a no-op, which may be the end itself) makes the missing end a possible one:
        // the linter's rule says so ([`Diagnostic::rest`]).
        if self.out.facts.diagnostics.iter().any(|d| d.code == "analysis-ended-early") {
            return;
        }
        // where TeX's input ran out: the main file's last line read, short of its end after `\endinput`
        let main = self.out.main_file;
        let read = self.out.facts.lines.keys().filter(|(f, _)| *f == main).map(|(_, l)| *l).max();
        let line = read.unwrap_or(source.lines().count() as u32).max(1);
        let text = source.lines().nth(line as usize - 1).unwrap_or_default();
        let span = Span { file: main, line, col: text.chars().count() as u32 + 1 };
        self.diagnose(
            Severity::Warning,
            "missing-end",
            span,
            format!("the {file} ends without {end}: TeX stops with \"*** (job aborted, no legal \\end found)\""),
        );
    }

    /// Whether a project file the main file read is a document's: one that only inputs its body.
    pub(super) fn inputs_document(&self) -> bool {
        let read = self.out.facts.loads.iter().filter(|l| l.status == LoadStatus::Read && !l.kind.is_package());
        read.filter_map(|l| l.file.filter(|&f| self.project_file(f)))
            .filter_map(|f| crate::project::overlay::peek_bytes(self.out.file_path(f)?).ok())
            .any(|bytes| crate::plugins::discovery::is_document(&crate::engine::source::read_text(bytes)))
    }

    /// The project's inputs the run should have come to and did not: a load it met and left unread, and what an
    /// input command names in text it never ran (a line no mouth read to its end, or any line once code was left
    /// out, but for what a decided conditional skipped). Input commands are those the run saw read a file, the
    /// `lints.early.inputs` (assumption `early-standard-names`), and every name that means the same as one of them.
    pub(super) fn report_unread_inputs(&mut self) {
        use crate::analysis::facts::LoadStatus::{NotFollowed, Skipped, TooDeep, Unreadable};
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let facts = &self.out.facts;
        let missed_end = facts.diagnostics.iter().any(|d| matches!(d.code, "missing-end" | "analysis-ended-early"));
        let lost = ["limit-reached", "line-budget-cut", "region-skipped", "stalled-line-skipped", "call-summarized"];
        let widened = ["recursion-widened", "site-forks-widened", "paths-widened", "nesting-widened"];
        let input = |l: &&crate::analysis::facts::Load| matches!(l.kind, LoadKind::Input | LoadKind::Include);
        // an input it met and did not read (`load.inputs: false`, a depth limit, no right to read)
        let met: Vec<(Span, String)> = (facts.loads.iter().filter(input))
            .filter(|l| matches!(l.status, NotFollowed | Skipped | TooDeep | Unreadable))
            .map(|l| (l.call.unwrap_or(l.span), l.name.clone()))
            .collect();
        // Where the run left its ground: it cannot rule on what follows, a part a later test skips included.
        let cut = facts.diagnostics.iter().filter(|d| lost.contains(&d.code) || widened.contains(&d.code));
        let cut: Vec<Span> = cut.map(|d| d.origin.unwrap_or(d.span)).collect();
        let main = self
            .out
            .files
            .get(usize::from(self.out.main_file))
            .map(|f| crate::project::paths::dir_of(Path::new(&f.path)));
        let Some(main) = main.filter(|_| missed_end || !cut.is_empty() || !met.is_empty()) else {
            self.out.facts.unread.clear();
            return;
        };
        // Read as input: a file `\openin` only tested (an older `\IfFileExists`) was not.
        let read: HashSet<PathBuf> = (facts.loads.iter())
            .filter(|l| l.status == LoadStatus::Read)
            .filter_map(|l| l.file)
            .chain([self.out.main_file])
            .filter_map(|f| self.out.files.get(usize::from(f)))
            .map(|f| real(Path::new(&f.path)))
            .collect();
        // The commands whose call the run saw read a file, with what each did; `\includeonly` leaves an `\include` out on purpose.
        let calls: HashMap<Span, LoadKind> =
            facts.loads.iter().filter(input).map(|l| (l.call.unwrap_or(l.span), l.kind)).collect();
        let mut inputs: HashMap<Sym, LoadKind> =
            facts.expansions.iter().filter_map(|e| Some((e.name, *calls.get(&e.span)?))).collect();
        // A listed name the run never read is no symbol yet.
        let listed = |name: &str| self.cfg.lints.early.inputs.iter().any(|n| n == name).then_some(LoadKind::Input);
        let named = self.cfg.lints.early.inputs.iter().filter_map(|n| self.out.interner.lookup(n));
        named.for_each(|sym| _ = inputs.entry(sym).or_insert(LoadKind::Input));
        let means: Vec<(Meaning, LoadKind)> =
            inputs.iter().map(|(&sym, &kind)| (self.env.meaning(sym), kind)).collect();
        let only = (self.out.interner.lookup("if@partsw")).is_some_and(|sym| {
            self.env.meaning(sym).prim() != Some(Primitive::If(crate::engine::builtins::Cond::False))
        });
        let reads = |name: &str| {
            let known = self.out.interner.lookup(name).and_then(|sym| {
                let meaning = self.env.meaning(sym);
                let same = || means.iter().find(|m| m.0 == meaning && meaning != Meaning::Undefined).map(|m| m.1);
                inputs.get(&sym).copied().or_else(same)
            });
            let kind = known.or_else(|| listed(name))?;
            (!only || kind != LoadKind::Include).then_some(())
        };
        let place = |s: Span| (s.line, s.col);
        // Skipped by a conditional decided on firm ground: in an arm no test selected.
        let firm = |c: Span| !cut.iter().any(|d| d.file != c.file || place(*d) < place(c));
        let tests = facts.conditionals.iter().filter(|c| !c.undecided && firm(c.at));
        let dead = |at: Span| {
            tests.clone().filter(|c| c.at.file == at.file && place(c.at) < place(at)).any(|c| {
                let arm = c.arms.iter().filter(|a| place(**a) < place(at)).count() as u32;
                c.fi.is_some_and(|fi| place(at) < place(fi)) && !c.taken.contains(&Some(arm))
            })
        };
        let mut unread = met;
        for id in 0..self.out.files.len() {
            let Ok(file) = FileId::try_from(id) else { break };
            let Some(text) = Some(file)
                .filter(|&f| self.project_file(f))
                .and_then(|_| crate::project::overlay::peek(Path::new(&self.out.files[id].path)))
            else {
                continue;
            };
            // A call that ran read its file or is among `met`: what is left is text no run came to as code.
            for (n, line) in text.lines().enumerate() {
                let code = &line[..crate::engine::tex::comment_start(line).unwrap_or(line.len())];
                for (at, _) in code.match_indices('\\') {
                    let rest = &code[at + 1..];
                    let (name, tail) =
                        rest.split_at(rest.find(|c: char| !c.is_ascii_alphabetic() && c != '@').unwrap_or(rest.len()));
                    let Some(arg) =
                        tail.trim_start().strip_prefix('{').and_then(|t| t.split('}').next()).map(str::trim)
                    else {
                        continue;
                    };
                    let span = Span { file, line: n as u32 + 1, col: crate::engine::source::col_of_byte(line, at) };
                    if !arg.is_empty() && !arg.contains(['#', '\\']) && reads(name).is_some() && !dead(span) {
                        unread.push((span, arg.to_string()));
                    }
                }
            }
        }
        let found = |(span, name): (Span, String)| {
            let dirs = [
                self.out.files.get(usize::from(span.file)).map(|f| crate::project::paths::dir_of(Path::new(&f.path))),
                Some(main.clone()),
            ];
            let names = [format!("{name}.tex"), name.clone()];
            let path =
                dirs.iter().flatten().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())?;
            (!read.contains(&real(&path))).then(|| (span, name, real(&path)))
        };
        let mut unread: Vec<(Span, String, PathBuf)> = unread.into_iter().filter_map(found).collect();
        unread.sort_by_key(|u| (u.0.file, u.0.line, u.0.col));
        unread.dedup_by_key(|u| u.0);
        self.out.facts.unread = unread.iter().filter(|_| missed_end).map(|u| u.2.clone()).collect();
        if self.cfg.verbose >= 4 {
            let inputs = crate::util::plural(unread.len(), "project input");
            crate::util::progress::note!("satex: {inputs} never read");
        }
        for (span, name, _) in unread {
            self.diagnose(
                Severity::Unsupported,
                "file-not-read",
                span,
                format!("{name} exists but the analysis never read it: what it defines and typesets is missing"),
            );
        }
    }

    /// Whether the kernel format is being read: what it observes is not
    /// kept (only its meanings are), so per-token records can be skipped.
    pub(crate) fn reading_format(&self) -> bool {
        self.budget.is_some()
    }

    /// What a call site's repeat count is measured against: input read, or any assignment. Only reading on is
    /// progress (tex.web § 366), but an assignment tells apart the many calls one site sees between two tokens
    /// of a file, which are not one loop.
    pub(in crate::analysis) fn site_progress(&self) -> u64 {
        self.source_progress ^ self.env.assignments.rotate_left(32)
    }

    /// What a loop of the concrete tiers must stand still in: on TeX's own run the source and the
    /// assignments, so a loop that counts runs as in TeX. Elsewhere the source alone, so a loop
    /// that only counts goes to the full machine, which widens what it counts.
    pub(super) fn loop_progress(&self) -> u64 {
        if self.surely_run() { self.site_progress() } else { self.source_progress }
    }

    /// `-vv` and `-vvv`: say where the run is, so a long one does not look
    /// like a hang.
    #[inline]
    pub(super) fn report_progress(&mut self) {
        // Steps jump by more than one (a replay, a summary): every [`PROGRESS_EVERY`]
        // steps on, not on its exact multiple, or the bar stands still.
        let steps = self.out.steps;
        if steps >= self.progress_next || self.progress_next > steps + 2 * PROGRESS_EVERY {
            self.progress_due(steps);
        }
    }

    #[cold]
    fn progress_due(&mut self, steps: u64) {
        crate::util::building::still_building();
        // Progress shows regardless of `--verbose`: of the one-time caching
        // work, or else of the document. A written line replayed for what
        // it names is no part of that.
        if self.line_defined.is_none() {
            self.progress_next = steps + PROGRESS_EVERY;
            let probing = self.probe.as_ref().map(|w| w.sym);
            let (label, frame, phase) = match (self.format_progress, self.recording_package()) {
                (Some(frame), _) => (format!("caching {} kernel", self.out.plugins.engine.as_str()), frame, "format"),
                (None, Some((name, frame))) => (format!("caching {name}"), frame, "package"),
                (None, None) => {
                    let Some(frame) = self.input.iter().position(|f| matches!(f, Frame::File { .. })) else { return };
                    let phase = match probing {
                        Some(_) => "probe",
                        None if self.out.document_depth.is_some() => "document",
                        None => "preamble",
                    };
                    (String::new(), frame, phase)
                }
            };
            let caching = !label.is_empty();
            // The file read now, when it is another one than the bar's.
            let (file, line) = self.position();
            // A package's frame may be gone while its recording ends.
            let own = match self.input.get(frame) {
                Some(Frame::File { mouth, .. }) => self.out.short_name(mouth.here().file).to_string(),
                _ => String::new(),
            };
            let label = match (label.is_empty(), probing) {
                (false, _) => label,
                // A hover tries the command out on typed arguments to learn what it does.
                (true, Some(sym)) => format!("learning what \\{} does", self.name(sym)),
                (true, None) => format!("analyzing {own} ({})", self.phase()),
            };
            // A trial run reads no file of the document: no share of it is done.
            let (read, all) = match probing {
                Some(_) => (0, 0),
                // A cache build reads files inside files and data by `\read`: the progress layer sums them.
                None if caching => {
                    let mut open: Vec<_> = (self.input.iter().skip(frame))
                        .filter_map(|f| match f {
                            Frame::File { mouth, .. } => {
                                let (read, all) = mouth.read();
                                Some((self.out.files.get(mouth.file as usize)?.path.clone(), read, all))
                            }
                            _ => None,
                        })
                        .collect();
                    if let Some((stream, at, lines, _)) = self.carried.stream_read
                        && let Some(path) = self.carried.stream_paths.get(&stream)
                    {
                        open.push((path.clone(), at, lines));
                    }
                    ((crate::util::progress::share(&open) * 1000.0) as usize, 1000)
                }
                None => self.frame_read(frame).unwrap_or((1, 1)),
            };
            // Past the last line there is no share left to show: the steps show it moving.
            let past = all > 0 && read >= all && probing.is_none();
            let (read, all) = if past { (0, 0) } else { (read, all) };
            let label = if past { format!("{label} · {} steps", compact_count(self.out.steps)) } else { label };
            let limit = self.cfg.limits.seconds;
            let clock = (limit > 0).then(|| (self.clocked().as_secs(), limit));
            // Lines read so far: the furthest line seen in every file.
            for f in &self.input {
                if let Frame::File { mouth, .. } = f {
                    // (the line of the text: a line of the run's own `.aux` stands at a number made of what it holds)
                    let seen = self.lines_seen.entry(mouth.file).or_default();
                    *seen = (*seen).max(mouth.line_of_text());
                }
            }
            // Data files read with `\read` count as read lines too.
            if let Some((stream, at, _, _)) = self.carried.stream_read
                && let Some(path) = self.carried.stream_paths.get(&stream)
            {
                let seen = self.stream_lines.entry(path.clone()).or_default();
                *seen = (*seen).max(at as u64);
            }
            let lines: u64 = self.lines_seen.values().map(|&l| u64::from(l)).sum::<u64>()
                + self.stream_lines.values().sum::<u64>()
                + self.cached_lines;
            let lines = (lines, self.cached_lines);
            // A data file read line by line with `\read`, while it is being read.
            let data = self
                .carried
                .stream_read
                .filter(|(.., step)| self.out.steps.saturating_sub(*step) < 1_000_000)
                .and_then(|(stream, at, ..)| Some((self.carried.stream_paths.get(&stream)?.clone(), at as u32)));
            crate::util::progress::tell(crate::util::progress::Status {
                text: label.clone(),
                phase: phase.into(),
                file: if file.starts_with('\u{2}') { String::new() } else { file.clone() },
                line: line.into(),
                files: (self.lines_seen.len() + self.stream_lines.len()) as u64,
                lines: lines.0,
                cached: lines.1,
                reached: read as u64,
                total: all as u64,
                ms: self.started.elapsed().as_millis() as u64,
                paths: self.waiting as u64 + 1,
                probe: probing.map(|sym| format!("\\{}", self.name(sym))).unwrap_or_default(),
                why: if probing.is_some() { crate::util::progress::why() } else { String::new() },
                ..Default::default()
            });
            if probing.is_some() {
                return;
            }
            use crate::util::progress::{Stage, bar, run};
            // Every open file, the document first and the one read now last.
            let open = self.input.iter().filter_map(|f| match f {
                Frame::File { mouth, .. } => {
                    let here = mouth.here();
                    Some((self.out.files.get(here.file as usize)?.path.clone(), here.line))
                }
                _ => None,
            });
            let mut open: Vec<_> = (open.chain(data))
                .filter_map(|(path, line)| {
                    let name = Path::new(&path).file_name()?.to_string_lossy().into_owned();
                    Some((name, path, line))
                })
                .collect();
            open.dedup_by(|a, b| a.1 == b.1);
            let (stage, share) = match self.format_progress {
                Some(_) => (Stage::Kernel, read as f64 / all.max(1) as f64),
                None => {
                    let main = self.input.iter().position(|f| matches!(f, Frame::File { .. }));
                    let (read, all) = main.and_then(|f| self.frame_read(f)).unwrap_or((1, 1));
                    (Stage::Pass(run()), read as f64 / all.max(1) as f64)
                }
            };
            let what = match stage {
                Stage::Kernel => "built once, then cached",
                _ if caching => label.as_str(),
                _ => "",
            };
            bar(stage, share, what, self.out.steps, &open, clock);
        }
        let every = match self.cfg.verbose {
            0 | 1 => return,
            2 => 100_000,
            _ => 1_000,
        };
        if !self.out.steps.is_multiple_of(every) {
            return;
        }
        let (file, line) = self.position();
        let within: Vec<&str> = self.within.iter().rev().take(4).map(|(sym, _)| self.name(*sym)).collect();
        let paths = if self.waiting > 0 { format!(", {} paths waiting", self.waiting) } else { String::new() };
        crate::util::progress::note!(
            "satex: {} tokens, {} MB ({} MB live), at {file}:{line} in {}{paths}",
            self.out.steps,
            crate::analysis::budget::charged() >> 20,
            crate::analysis::budget::live() >> 20,
            within.join(" < ")
        );
    }

    /// How far into the file a construct that began at `span` has read.
    /// Only meaningful when the tokens really came from that file: arguments
    /// taken from an expansion say nothing about the source.
    pub(crate) fn source_extent(&self, span: Span) -> Option<u32> {
        if self.last_file != Some(span.file) {
            return None;
        }
        self.input
            .iter()
            .rev()
            .find_map(|frame| match frame {
                Frame::File { mouth, .. } => Some(mouth.here()),
                _ => None,
            })
            .filter(|here| here.file == span.file && here.line > span.line)
            .map(|here| here.line)
    }

    /// The environments a definition made now is in ([`super::nest_id`]).
    pub(super) fn nest(&self) -> u32 {
        super::nest_id(&self.env_stack)
    }

    /// Whether `file` is the document's own: the main file, or one beside
    /// it or below its directory.
    pub fn project_file(&self, file: FileId) -> bool {
        // What the run writes is listed in `written` only once it ends.
        if !self.out.project_file(file) {
            return false;
        }
        let (path, main) = (self.out.file_path(file), self.out.file_path(self.out.main_file));
        let dir = crate::project::paths::dir_of(main.unwrap_or(Path::new("")));
        let Some(path) = path else { return true };
        // Only this file is asked after: what else the run wrote leaves a package cache as it holds.
        if self.package_capture.is_some() {
            let name = path.strip_prefix(&dir).unwrap_or(path).to_string_lossy();
            self.note_written(name.trim_start_matches("./"));
        }
        !self.outputs.keys().any(|name| named(&dir, name.trim_start_matches(MAY_OUTPUT), path))
    }

    /// Notes the lines every file being read has read to their end so far.
    pub(crate) fn note_pending_lines(&mut self) {
        for i in 0..self.input.len() {
            if matches!(self.input.get(i), Some(Frame::File { mouth, .. }) if !mouth.lines.is_empty())
                && let Some(Frame::File { mouth, .. }) = self.input.get_mut(i)
            {
                note_lines(&mut self.out, &self.own_files, Rc::make_mut(mouth));
            }
        }
    }

    /// [`Machine::project_file`], asked once per file.
    pub(crate) fn own_file(&mut self, file: FileId) -> bool {
        let i = usize::from(file);
        if self.own_files.len() <= i {
            self.own_files.resize(i + 1, 0);
        }
        if self.own_files[i] == 0 {
            self.own_files[i] = if self.project_file(file) { 2 } else { 1 };
        }
        self.own_files[i] == 2
    }

    /// Where the file of `span` is being read, and the text from `span` to
    /// there: what the call at `span` has read of it so far.
    pub fn call_extent(&self, span: Span) -> Option<(Span, String)> {
        self.reading(span.file).map(|mouth| (mouth.here(), mouth.since(span.line, span.col)))
    }

    /// The innermost input level reading `file`.
    pub(crate) fn reading(&self, file: FileId) -> Option<&Mouth> {
        self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } if mouth.here().file == file => Some(&**mouth),
            _ => None,
        })
    }

    /// Where in the document the run is, for the progress bar: the preamble,
    /// the begin- or end-document hooks, or the body, and the environment
    /// it is in (`document · tikzpicture`).
    pub(super) fn phase(&mut self) -> String {
        let hook = self.within.iter().rev().find_map(|(sym, _)| {
            let name = self.name(*sym);
            if name.contains("begindocument") || name == "@begindocumenthook" {
                Some("begin-document hooks")
            } else if name.contains("enddocument") || name == "@enddocumenthook" {
                Some("end-document hooks")
            } else {
                None
            }
        });
        let part = hook.unwrap_or(if self.out.document_depth.is_some() { "document" } else { "preamble" });
        // Peeked: what the progress bar shows is no read of the run. Logged, it entered kept
        // call effects and segments at whichever step the bar was drawn.
        let environment = self.out.interner.lookup("@currenvir").and_then(|sym| self.env.peek(sym.0));
        let environment = environment.and_then(|b| b.meaning.as_macro()).map(|m| m.replacement_text.rc());
        match environment.map(|text| self.text_of(&text)).filter(|e| e != "document" && !e.is_empty()) {
            Some(env) => format!("{part} · {env}"),
            None => part.to_string(),
        }
    }

    /// How much of its file input frame `i` has read, if it reads one.
    pub(super) fn frame_read(&self, i: usize) -> Option<(usize, usize)> {
        match self.input.get(i)? {
            Frame::File { mouth, .. } => Some(mouth.read()),
            _ => None,
        }
    }

    /// The file and line the run is reading.
    pub(super) fn position(&self) -> (String, u32) {
        for frame in self.input.iter().rev() {
            if let Frame::File { mouth, .. } = frame {
                let span = mouth.here();
                return (self.out.short_name(span.file).to_string(), span.line);
            }
        }
        (String::new(), 0)
    }

    /// One token as the main loop reads it, where a conditional may split the
    /// run into paths.
    pub fn command(&mut self) -> bool {
        self.command_level = true;
        self.scratch.approximations_at_command = self.scratch.approximations;
        self.step()
    }

    /// One token from the input. Returns `false` at end of input or budget.
    pub fn step(&mut self) -> bool {
        // A scan that expands what makes it scan again (`\def\a{\number\a}`)
        // nests without end. TeX runs out of input stack there (tex.web § 321,
        // "TeX capacity exceeded"), and so does the run, at `limits.nesting`.
        if self.nested_out(self.step_depth) {
            // satex's own nesting bound, not the document's: an expansion nesting too deep is given up like a
            // stalled loop. Returning `false` ends this nested step so the caller one level up continues; staying
            // here would give up again at every step.
            return false;
        }
        if self.fast_run() {
            return true;
        }
        self.step_depth += 1;
        let stepped = self.step_once(None);
        self.step_depth -= 1;
        stepped
    }

    /// [`Machine::unread_uncounted`] of `token`, just read by a scan, then [`Machine::step`]:
    /// the step that expands it. Where nothing between the two looks at the input, the token
    /// is handed to the step as read again ([`Machine::read_again`]), with no put-back frame.
    pub(crate) fn step_read(&mut self, token: Token) -> bool {
        // Each test is what makes `step` or `step_once` look at the input before the read:
        // the nesting cut, the tier, a repeat cut and a budget check.
        let quiet = !self.command_level
            && !self.cfg.fast
            && self.step_depth < self.cfg.limits.nesting
            && !self.stack_spent()
            && self.scratch.repeat_cut.is_none()
            && !self.halted
            && self.out.steps < self.cfg.limits.steps
            && self.out.steps.wrapping_sub(self.checked_at) < CHECK_INTERVAL
            && self.plain_reread(token);
        if !quiet {
            self.unread_uncounted(token);
            return self.step();
        }
        // [`Machine::fast_run`] takes it and declines: a step below the head, or one at the head
        // that is no command.
        self.fast.many = false;
        self.step_depth += 1;
        let stepped = self.step_once(Some(token));
        self.step_depth -= 1;
        stepped
    }

    /// Where the innermost file being read stands.
    pub(crate) fn position_span(&self) -> Span {
        self.input
            .iter()
            .rev()
            .find_map(|frame| match frame {
                Frame::File { mouth, .. } => Some(mouth.here()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Records that limit `limits.<key>` cut the run at `at`. Once per key,
    /// with a count, so the run can say which limit to raise.
    pub(crate) fn limit_reached(&mut self, key: &'static str, at: Span) {
        if let Some(hit) = self.out.limits.iter_mut().find(|h| h.key == key) {
            hit.count += 1;
            return;
        }
        let value = self.cfg.limits.value(key).unwrap_or_default();
        let hit = LimitHit { key, value, at, count: 1 };
        let value = hit.shown();
        self.out.limits.push(hit);
        self.diagnose(
            Severity::Unsupported,
            "limit-reached",
            at,
            format!("limits.{key} ({value}) was reached. What it cut is not in this analysis"),
        );
    }

    /// Called before a cut pushes its `\unknown` over the token lists it kept, and where a scan read past an end
    /// no path took. Those lists stay tainted until a command is read from the file below them.
    pub(crate) fn taint_after_cut(&mut self) {
        self.soften_call_recs();
        let file = self
            .input
            .iter()
            .rposition(|f| matches!(f, Frame::File { .. } | Frame::Pseudo { .. }))
            .map_or(0, |i| i + 1);
        self.cut_taint = Some(self.cut_taint.map_or(file, |t| t.min(file)));
    }

    /// Whether the input still holds token lists a cut left after its
    /// `\unknown` (see [`Machine::cut_taint`]).
    pub(crate) fn after_cut(&self) -> bool {
        self.cut_taint.is_some_and(|floor| self.input.len() > floor)
            && !matches!(self.input.last(), Some(Frame::File { .. } | Frame::Pseudo { .. }))
    }

    /// Whether the running command came from such lists, read out or not, and from no file they opened: TeX need
    /// not run it, so its errors are possible ones.
    pub(crate) fn behind_cut(&self) -> bool {
        let file = |f: &Frame| matches!(f, Frame::File { .. } | Frame::Pseudo { .. });
        self.cut_taint.is_some_and(|floor| !self.input.iter().skip(floor).any(file))
    }

    /// A TeX error on a path that approximated nothing, or with a cause that
    /// is exact regardless (a name certainly undefined). Under
    /// `analysis.assume_compiles` the path is infeasible and dropped
    /// ([`Machine::explore`]).
    ///
    /// An error reached only after an approximation may not be real. It is a
    /// possible error, and its path is dropped the same way if another path is
    /// exact ([`Machine::explore`]). So what it left open (a group, a
    /// conditional, an argument scan that ran to its file's end) does not
    /// affect the paths without the error. If no path continues without an
    /// error, the dropped ones continue with TeX's recovery ([`Machine::settle`]).
    pub(crate) fn certain_error(&mut self, text: &str, exact: bool, span: Span) {
        if let Some(watch) = &mut self.probe {
            let certain =
                exact || (self.scratch.approximations == self.scratch.approximations_at_command && !self.approximated);
            watch.raised.push((text.to_string(), certain && !text.contains('\u{2}')));
        }
        if !self.halted
            && self.scan_stop.is_none()
            && !self.reading_format()
            && self.dropping.is_none()
            && self.may_refute(span)
        {
            let certain = exact
                || (self.scratch.approximations == self.scratch.approximations_at_command
                    && !self.approximated
                    && !self.read_outside
                    && !self.behind_cut());
            // A message that prints unknown text was built from approximated state.
            let certain = certain && !text.contains('\u{2}');
            // Keep errors from the document's own text, possible or certain, and certain ones library code raises
            // while the document is read. Only library code is assumed to compile.
            if certain && !self.reading_library() {
                return;
            }
            self.dropping_possible = !certain;
            self.dropping = Some(match certain {
                true => text.to_string(),
                false => {
                    format!("{} (the analysis approximated on the way: may not be TeX's)", shown_unknowns(text))
                }
            });
        }
    }

    /// The place an error or message is reported at, by one rule for every kind: where the document's text TeX
    /// was working on stands ([`Machine::raised`]). What a definition or an earlier line has to do with it is
    /// said beside it ([`crate::analysis::facts::Occurrence::written`]).
    /// A token just read from the line of another project file, one the call `\input`s, is where
    /// TeX's `l.` line stands, not the call.
    pub(crate) fn raised_at(&self, span: Span) -> Span {
        let Some(at) = self.raised(span) else { return span };
        let reading = self.input.iter().rev().find_map(|f| match f {
            Frame::File { mouth, .. } => Some(mouth.here()),
            _ => None,
        });
        match reading.is_some_and(|r| (r.file, r.line) == (span.file, span.line)) {
            true if at.file != span.file && self.project_file(span.file) => span,
            _ => at,
        }
    }

    /// That place, if the document has one yet: the erring token `span` if the file call's own text holds it (a
    /// frame's body), else the command of that text it came from or the text set since, else the call. Text
    /// before the document's first command is its own. TeX reads on, never back: past an error of the call, a later one
    /// of its code stands no earlier. Where a page breaks is assumed, not followed, so an error in a text a shipout
    /// writes stands at that text, not where the page went out.
    pub(super) fn raised(&self, span: Span) -> Option<Span> {
        if self.scratch.shipping.is_some() {
            return self.scratch.shipping;
        }
        let Some((_, call)) = self.file_call else { return self.typed_at };
        let text = |s: &Span| self.after_file_call(*s);
        Some(span).filter(text).or_else(|| {
            let last = [self.text_command(span), self.typed_at].into_iter().flatten().filter(text);
            let same = self.out.facts.occurrences.iter().rev().take_while(|o| o.call == self.file_call);
            let erred = || same.filter(|o| o.kind == OccKind::Message).map(|o| o.span).find(text);
            last.max_by_key(|s| (s.line, s.col)).or_else(erred).or(Some(call))
        })
    }

    /// The command of the file call's own text that code at `span` runs for. The one read last
    /// ([`Machine::text_site`]) is over once the macro whose argument held it reads on in its own body: then it is
    /// the innermost such macro the text calls.
    fn text_command(&self, span: Span) -> Option<Span> {
        let (_, last) = self.text_site?;
        let place = |node| self.out.graph.vertex(node).map(|v| v.span);
        let next = self.within.get(self.text_depth).map_or(Some(span), |&(_, node)| place(node));
        let around = &self.within[..self.text_depth.min(self.within.len())];
        let reads_on = |&(sym, _): &(Sym, NodeId)| match self.env.peek(sym.0).map(|b| &b.meaning) {
            Some(Meaning::Macro(mac)) => mac.replacement_text.iter().any(|t| Some(t.span) == next),
            _ => false,
        };
        match next != Some(last) && around.last().is_some_and(reads_on) {
            true => around.iter().rev().filter_map(|&(_, node)| place(node)).find(|s| self.after_file_call(*s)),
            false => Some(last),
        }
    }

    /// Where the document wrote the text the innermost unfinished token list holds, if a library kept that text and runs it
    /// now, after its call: what TeX shows of the list below its message. The body of the document's own macro is no such text,
    /// nor is what the list holds apart from the text of the command read last (a hook's code of another package).
    pub(crate) fn stored_text(&self) -> Option<Span> {
        let lists = self.input.iter().rev().take_while(|f| !matches!(f, Frame::File { .. } | Frame::Pseudo { .. }));
        lists
            .filter_map(|f| match f {
                Frame::Tokens { toks, pos, expanding, .. } if *pos < toks.len() => Some((&toks[..*pos], *expanding)),
                _ => None,
            })
            .filter(|(_, sym)| {
                let made = sym.and_then(|s| self.out.facts.defs.iter().rev().find(|d| d.name == s));
                made.is_none_or(|d| !d.spelled)
            })
            .find_map(|(read, _)| {
                let own = |s: &Span| self.project_file(s.file) && !self.after_file_call(*s);
                let from = last_command(read);
                let met = from + read[from..].iter().position(|t| own(&t.span))?;
                // the text it stands in: what was written on before it, up to other code
                read[..=met].iter().rev().map(|t| t.span).take_while(own).last()
            })
    }

    /// Where the document stands as code at `span` runs: there if the file call's own text holds it, else at the
    /// command of that text read last, else at the call.
    pub(crate) fn stood_at(&self, span: Span) -> Span {
        if self.after_file_call(span) { span } else { self.own_site(span) }
    }

    /// Raises one of the engine's own errors, `text` as TeX prints it, at the
    /// document command that led to it, like `\errmessage`.
    pub(crate) fn tex_error(&mut self, text: &str, span: Span) {
        self.tex_error_at(text, self.raised_at(span), span);
    }

    /// [`Self::tex_error`] at `at` itself: an error of the reader, at the character it read. `cause` is said
    /// beside it where the document holds it: the erring token in a definition, the opener of a group left open.
    pub(super) fn tex_error_at(&mut self, text: &str, at: Span, cause: Span) {
        if let Some(watch) = &mut self.probe {
            let certain = self.scratch.approximations == self.scratch.approximations_at_command && !self.approximated;
            watch.raised.push((text.to_string(), certain && !text.contains('\u{2}')));
        }
        if self.probe.is_some() || self.halted {
            return;
        }
        self.note_raised(text, at);
        // Reported like `\errmessage` errors (`raised-error`).
        let written = if self.own_file(cause.file) { Box::from([cause]) } else { Box::default() };
        self.occurrence_written(
            OccKind::Message,
            text.to_string(),
            Some("errmessage".to_string()),
            at,
            written,
            Box::default(),
        );
        self.count_error(at);
    }

    /// An engine error some concrete runs raise and others do not (an interval whose members err only in part),
    /// or one met after an approximation elsewhere on the path: a possible error. The path stays, its value
    /// covering both outcomes. Only for the document's own code where neither this command approximated nor a
    /// cut left text: there it would only say satex's gap. `span` is the erring command's token, which says whose
    /// code it is: the file read is the document's while a library macro runs from it.
    pub(crate) fn possible_tex_error(&mut self, text: &str, span: Span) {
        let here = self.scratch.approximations != self.scratch.approximations_at_command;
        if self.probe.is_some() || self.halted || self.scan_stop.is_some() || here || !self.own_file(span.file) {
            return;
        }
        if self.behind_cut() {
            return;
        }
        let at = self.raised_at(span);
        if self.said_before(OccKind::Message, text, at).is_none() {
            let mut context = self.occurrence_context();
            (context.certain, context.written) = (false, Box::from([span]));
            self.occurrence_in(OccKind::Message, text.to_string(), Some("errmessage".to_string()), at, &context);
        }
    }

    /// TeX's hundredth error, at which it stops (tex.web § 82); `then` says
    /// how the run goes on.
    pub(crate) fn hundredth_error(&mut self, at: Span, then: &str) {
        self.note_raised(HUNDREDTH, at);
        self.occurrence(OccKind::Message, HUNDREDTH.to_string(), Some("errmessage".to_string()), at);
        let msg = format!("TeX stops at its hundredth error here (tex.web § 82){then}");
        self.diagnose(Severity::Warning, "too-many-errors", at, msg);
    }

    /// tex.web § 82 `error`: counts one more error. The count is per paragraph
    /// (§ 1096 clears it), and TeX ends the run at the hundredth. So does satex
    /// on TeX's own path; elsewhere it ends only the current expansion, like a
    /// stalled loop, and continues from the file: errors caused by its own
    /// approximations must not end the analysis of a document TeX compiles,
    /// and a loop of real errors still ends. After a gap the state the errors
    /// read may be satex's, not TeX's (a run cut by a limit leaves macros half
    /// built), so they are possible errors and end no run either: the linter
    /// doubts them the same way ([`crate::linter::shared::doubt`]).
    pub(crate) fn count_error(&mut self, at: Span) {
        if self.probe.is_some() || self.halted {
            return;
        }
        self.stream_error(at);
        self.tex_errors += 1;
        if self.tex_errors == MAX_ERRORS {
            // on TeX's own path, with no approximation or gap behind it, the run ends as TeX's does
            let certain = self.surely_run() && !self.out.facts.diagnostics.iter().any(|d| d.rest().is_some());
            let then = if certain { ", and so does satex" } else { ". The run gives up the expansion and reads on" };
            self.hundredth_error(at, then);
            self.halted |= certain;
            self.tex_errors = 0;
            // TeX runs nothing after it.
            self.approximated = true;
            // The give-up is no segment's effect: a load recorded to here is stored up to its
            // last checkpoint, and every run reads on to the hundredth error itself.
            self.spoil_recording("the hundredth error gave up the text");
            // The document's command keeps its closing code (`\\include`).
            self.give_up_lists(false, true, false);
        }
    }

    /// tex.web § 395: an argument ran into a `}` that closes a group it did
    /// not open. TeX reports "Argument of \x has an extra }", puts the
    /// brace back (the caller did) and inserts `\par` before it, and makes the call not
    /// `\long` (`long_state:=call`), so the `\par` ends it as a runaway
    /// (§ 396): the call is dropped, and `\par }` is read next.
    pub(super) fn extra_right_brace(&mut self, t: Token) {
        self.unread(Token::new(Tok::Cs(self.par), t.span));
        self.long_argument = false;
        let of = match self.scanner {
            Scanner::Matching(call) => format!(" of \\{}", self.name(call)),
            _ => String::new(),
        };
        self.diagnose(Severity::Warning, "extra-right-brace", t.span, format!("Argument{of} has an extra }}"));
    }

    /// An argument scan meets an unmatched `}` in text a cut left after its `\unknown` ([`Machine::after_cut`]).
    /// The summarized code may have taken the matching `{` as an argument, so this is no engine error. As in
    /// TeX's recovery (§ 395) the call is dropped and `\par }` read next, without an error. The `}` is put back.
    /// What the scan read is returned for [`Machine::loosen_lost_closers`].
    pub(super) fn cut_right_brace(&mut self, at: Span, read: Vec<Token>) -> Vec<Token> {
        self.unread(Token::new(Tok::Cs(self.par), at));
        self.runaway = Runaway::Cut;
        self.diagnose(
            Severity::Imprecision,
            "argument-ends-in-unknown",
            at,
            "an argument ran into a `}` of text a cut left, which the code cut may have taken. The call is dropped"
                .into(),
        );
        read
    }

    /// A call dropped in text a cut left ([`Machine::cut_right_brace`]) took
    /// `dropped` with it. A `\fi` in it that closes a conditional opened below
    /// may be TeX's or the cut code's, so each such level may be closed or
    /// still open, and stands for any number (`many`).
    pub(super) fn loosen_lost_closers(&mut self, arguments: &[Vec<Token>], delimiters: &[Tok], at: Span) {
        let (mut depth, mut lost, mut open) = (0usize, 0usize, None);
        for &tok in arguments.iter().flatten().map(|t| &t.tok).chain(delimiters) {
            let t = Token::new(tok, at);
            if self.sure_prim(t).is_none() {
                open = open.or_else(|| self.name_of(t));
            }
            match CondDepth::role(self.cond_prim(t)) {
                1 => depth += 1,
                2 if depth > 0 => depth -= 1,
                2 => lost += 1,
                _ => {}
            }
        }
        let n = self.conds.len();
        if let Some(sym) = open.filter(|_| n > 0) {
            self.assume_no_conditional(sym, at);
        }
        if lost > 0 {
            self.note_conds(false);
        }
        if lost == 0 || n == 0 {
            return;
        }
        let from = n - lost.min(n);
        for frame in &mut Rc::make_mut(&mut self.conds)[from..] {
            frame.many = true;
        }
        let opened = self.conds[from].at;
        let name = self.out.short_name(opened.file).to_string();
        self.diagnose(
            Severity::Assumption,
            "unbalanced-conditional",
            at,
            format!(
                "a call a cut dropped took {lost} `\\fi` of conditionals open around it, the outermost begun at {name}:{}. Each may be closed or still open",
                opened.line
            ),
        );
    }

    /// tex.web § 328 `begin_file_reading`: whether one more file, or text read as one, can be open.
    /// TeX Live caps them at `max_in_open`, the main file among them. If not, the run ends here.
    pub(crate) fn input_level_free(&mut self, span: Span) -> bool {
        let pseudo = self.expanding.get(self.pseudo_file.0 as usize).copied().unwrap_or(0) as usize;
        let open = 1 + usize::from(self.file_depth) + pseudo;
        // below the least `max_in_open` there is, the installation is not asked
        if open < crate::engine::source::INF_MAX_IN_OPEN {
            return true;
        }
        let most = self.out.distribution.max_in_open(self.out.plugins.engine.program());
        let free = open < most;
        if !free && self.surely_run() {
            let msg =
                format!("TeX capacity exceeded, sorry [text input levels={most}]: TeX stops here, and so does satex");
            self.diagnose(Severity::Warning, "capacity-exceeded", span, msg);
            self.halted = true;
        } else if !free {
            self.halt_capacity("text input levels");
        }
        free
    }

    /// Whether TeX runs the current command as this run does: on its own path, with no
    /// approximation behind it.
    pub(crate) fn surely_run(&self) -> bool {
        self.exact() && !self.approximated && self.scratch.approximations == self.scratch.approximations_at_command
    }

    /// tex.web § 94 `overflow`: "TeX capacity exceeded", which ends the run.
    pub(crate) fn halt_capacity(&mut self, what: &str) {
        if !self.halted {
            self.stop_run();
            let at = self.position_span();
            self.diagnose(
                Severity::Unsupported,
                "budget-exhausted",
                at,
                format!("analysis stopped: TeX capacity exceeded ({what})"),
            );
        }
    }
}

/// Where in `read` its last command outside its groups stands.
fn last_command(read: &[Token]) -> usize {
    let mut depth = 0usize;
    let command = read.iter().rposition(|t| {
        match t.tok {
            Tok::Chr(_, Catcode::End) => depth += 1,
            Tok::Chr(_, Catcode::Begin) => depth = depth.saturating_sub(1),
            Tok::Cs(_) => return depth == 0,
            _ => {}
        }
        false
    });
    command.unwrap_or(0)
}
