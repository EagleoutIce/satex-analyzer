//! Running a document: setup, build passes, begin and conclude.

use super::*;
use crate::analysis::facts::Code;
use crate::util::ends::{Ends as _, class_file, package_file};
use crate::util::slot::Held;

/// The file a bibliography or index tool makes: where, and its text, None where the tool writes none.
type Made = Option<(PathBuf, Option<String>)>;

/// The names a machine holds, the first after the empty one whatever the engine. No file can
/// spell the odd ones with the catcodes a run starts with.
///
/// Names a learned run's writes use (`calls::HANDED`) are among them: made when first learned,
/// they numbered every later name by how the earlier calls ran.
const FIRST_NAMES: [&str; 18] = [
    "\u{2}handed argument:0",
    "\u{2}handed argument:1",
    "\u{2}handed argument:2",
    "\u{2}handed argument:3",
    "\u{2}handed argument:4",
    "\u{2}handed argument:5",
    "\u{2}handed argument:6",
    "\u{2}handed argument:7",
    "\u{2}handed argument:8",
    "\u{2}cut texts:",
    "\u{2}notexpanded:",
    "par",
    END_TEMPLATE,
    crate::engine::tex::UNKNOWN_CS,
    "\u{2}unknown digits:",
    "\u{2}unknown more digits:",
    "\u{2}pseudo file:",
    "output",
];

/// A finding of the run as a whole, made where no machine is at hand to diagnose it.
fn finding(code: Code, span: Span, message: String) -> crate::analysis::facts::Diagnostic {
    crate::analysis::facts::Diagnostic {
        severity: code.severity(),
        code,
        span,
        message,
        count: 1,
        origin: None,
        opened: None,
        after: 0,
        uses: 0,
    }
}

impl<'a> Machine<'a> {
    /// The names and meanings `engine` starts INITEX with.
    fn initex(cfg: &Config, engine: crate::project::config::Engine) -> (Interner, Env) {
        let binary = crate::caches::programs::program(cfg, engine.as_str());
        crate::engine::builtins::absent_primitives(engine, binary.as_deref(), |probe, ask| {
            // The question is part of the topic: another catalog asks anew.
            let topic = format!("primitives-{:016x}", format::digest(probe.as_bytes()));
            let cache = format::enabled_cache_dir(cfg);
            let binary = binary.as_deref().map(|b| b.to_string_lossy().into_owned()).unwrap_or_default();
            crate::caches::distribution::probed(&binary, &topic, cache.as_deref(), ask)
        });
        let mut interner = Interner::default();
        // Sym(0) is the empty name, used where an event has no subject.
        interner.intern("");
        let [.., unknown, unknown_digits, unknown_more, _, _] = FIRST_NAMES.map(|name| interner.intern(name));
        let table = kernel_meanings(&mut interner, engine);
        let mut env = Env::with_capacity(interner.len());
        for (sym, meaning) in table {
            env.set(sym, Binding::builtin(meaning), true);
        }
        set_primitive_aliases(&mut env, &mut interner, engine);
        env.set(unknown, Binding::builtin(Meaning::Unknown), true);
        for digits in [unknown_digits, unknown_more] {
            let digit = Meaning::Char(crate::engine::tex::UNKNOWN_CHAR, Catcode::Other);
            env.set(digits, Binding::builtin(digit), true);
        }
        (interner, env)
    }

    pub fn new(cfg: &'a Config, base: PathBuf) -> Self {
        crate::analysis::graph::use_call_rows(cfg.call_rows);
        let project = Project::discover_with(&base, &cfg.l3build);
        let plugins = Plugins::resolve(cfg, &project);
        // TEXINPUTS etc., in kpathsea's own precedence: environment, then
        // the project's `latexmkrc`/Makefile, then `satex.yaml`'s `paths.*`.
        let resolver = Resolver::for_project(cfg, &project);
        let engine = plugins.engine;
        let (mut interner, env) = Self::initex(cfg, engine);
        let [
            ..,
            cut_texts,
            dont_expand,
            par,
            end_template,
            unknown,
            unknown_digits,
            unknown_more,
            pseudo_file,
            output_sym,
        ] = FIRST_NAMES.map(|name| interner.intern(name));
        // No format yet: INITEX's table. A format installs its own.
        let mut catcodes = CatcodeTable::initex();
        catcodes.at_letter(cfg.at_letter);
        Self {
            cfg: std::borrow::Cow::Borrowed(cfg),
            base_cfg: cfg,
            settings_scopes: Vec::new(),
            carried: Carried::default(),
            scratch: Scratch::default(),
            limits: cfg.limits.clone(),
            pressure: 0,
            hyph_cache: None,
            name_index: Default::default(),
            one_of_open: Default::default(),
            kp: Default::default(),
            degraded_at: None,
            out: Analysis {
                config: cfg.source.clone(),
                settings: cfg.clone(),
                metadata: Vec::new(),
                kernel_sites: Default::default(),
                interner,
                graph: DependencyGraph::with_cap(cfg.limits.vertices),
                calls: Default::default(),
                observed: Default::default(),
                files: Vec::new(),
                literate: None,
                main_file: 0,
                project,
                plugins,
                distribution: crate::caches::distribution::Distribution {
                    index_cache: None,
                    roots: Vec::new(),
                    discovery: crate::caches::distribution::Discovery::None,
                    bin: None,
                    year: None,
                    format_version: None,
                    indexed: 0,
                    index_cached: false,
                    bundle: None,
                    installation: Default::default(),
                    input_levels: Default::default(),
                },
                document_depth: None,
                preamble_cost: None,
                entry: Vec::new(),
                format: None,
                fonts: Default::default(),
                font_states: vec![crate::analysis::facts::FontState::default()],
                env: Env::default().into(),
                wild: Default::default(),
                catcodes: CatcodeTable::latex(),
                timings: Timings::new(cfg.timings),
                facts: Facts::default(),
                trace: Default::default(),
                typeset: String::new(),
                steps: 0,
                step_epoch: 0,
                load_steps: 0,
                served_steps: 0,
                limits: Vec::new(),
                lines: 0,
                exhausted: false,
                stopped: Vec::new(),
                started: None,
                caching: std::time::Duration::ZERO,
                journal_size: 0,
                held_tokens_left: 0,
                loop_heads: 0,
                peak_paths: 0,
                peak_output_paths: 0,
                forks: 0,
                output_forks: 0,
                call_memo: [0; 4],
                call_memo_carried: [0; 3],
                hot: super::counted().then(Default::default),
                joined_slots: 0,
                memory_reported: 0,
                untyped: 0,
                package_caches: Vec::new(),
                written: Vec::new(),
                origins: None,
                written_runs: Vec::new().into(),
                build_runs: 1,
                build_pending: None,
                build_files: Vec::new(),
                class_caches: Default::default(),
                cached_files: Default::default(),
                preamble: None,
                kernel: None,
                probes: Default::default(),
                faults: Default::default(),
                sandboxes: Default::default(),
                context_probes: Default::default(),
                role_sources: Default::default(),
                tagging: Default::default(),
                probed_roles: Default::default(),
                bib: Default::default(),
                defined: Default::default(),
                scope_rows: Default::default(),
                explained: Default::default(),
                said: Default::default(),
                run: 0,
                since: None,
                stored: None,
            },
            env,
            catcodes: Kept::new(catcodes),
            end_line: EndLineChar::default(),
            input: Input::default(),
            prefixes: Prefixes::default(),
            after_assignment: None,
            long_argument: true,
            runaway: Runaway::No,
            scan_abandoned: false,
            scan_fuzzy: None,
            delimiter_met: false,
            arm_assumed: false,
            unknown_chars: HashMap::default(),
            cds: Kept::default(),
            parted_by: None,
            within: Kept::default(),
            env_stack: Rc::default(),
            quantity: Kept::default(),
            text_broken: true,
            box_chars: Default::default(),
            box_saves: Vec::new(),
            box_inexact: 0,
            fetched: Vec::new(),
            carried_chars: Vec::new(),
            aside: Vec::new(),
            script_pending: None,
            math_operand: None,
            script_groups: Kept::default(),
            redefines_hint: None,
            text_apart: false,
            text_breaks: [0; 3],
            text_fill: None,
            text_pose: None,
            packages: Rc::default(),
            load_start: None,
            expanding: Vec::new(),
            loaded: Rc::default(),
            readers: Rc::default(),
            class_options: Vec::new(),
            identifying: None,
            resolver,
            asked_installation: false,
            base,
            file_depth: 0,
            script: Vec::new(),
            choices: Vec::new(),
            runs: 0,
            replayable: false,
            unit: Unit::Command,
            lone: false,
            scans: Scans::default(),
            fate: Fate::Open,
            undo: Vec::new(),
            undo_mark: 0,
            undo_kept: 0,
            waiting: 0,
            loop_cut: None,
            loop_watch: LoopWatch::default(),
            fast_loop: Default::default(),
            fast: Default::default(),
            apart: None,
            parted: false,
            abs: None,
            abs_exact: None,
            abs_odd: None,
            graph_full_noted: false,
            abs_parts: None,
            abs_from: None,
            abs_lin: None,
            amb: None,
            amb_base: None,
            compared: None,
            abs_whole: false,
            abs_spell: None,
            spell_owner: (0, 0),
            read_whole: Default::default(),
            ranged: None,
            narrowing: None,
            relating: None,
            diag_seen: Default::default(),
            diag_raised: Vec::new(),
            diag_raised_base: 0,
            raise_marks: Vec::new(),
            row_logged_at: Vec::new(),
            last_raised: 0,
            diag_live: Vec::new(),
            conds: Kept::default(),
            testing: Vec::new(),
            testing_kind: Vec::new(),
            verbatim_environments: crate::fixed::HashSet::default(),
            section: None,
            streams: Rc::default(),
            streams_used: Default::default(),
            streams_read: Default::default(),
            outer_calls_used: Default::default(),
            recent_sites_used: Default::default(),
            shell_escape_used: Default::default(),
            state_used: Default::default(),
            stream_writes: 0,
            streams_written: Rc::default(),
            outputs: Rc::default(),
            output_uses: Default::default(),
            pending: Rc::default(),
            alone: None,
            lua: Default::default(),
            pinned: crate::fixed::HashSet::default(),
            halted: false,
            missing_prompt: false,
            kernel_lacks: false,
            letters_depth: None,
            currenvir: Default::default(),
            budget: None,
            format_progress: None,
            building_kernel: false,
            opened_names: Default::default(),
            unrecorded: false,
            cached_lines: 0,
            progress_next: 0,
            lines_seen: HashMap::default(),
            stream_lines: HashMap::default(),
            held_tokens: 0,
            align_state: 0,
            uncounted: Vec::new(),
            noted: Vec::new(),
            reread: false,
            cell_base: None,
            noexpanded: None,
            read_at: Span::default(),
            reading: None,
            last_named_cs: None,
            name_slot: None,
            font_watch: FontWatch::default(),
            dont_expand,
            par,
            end_template,
            unknown,
            call_runs: Default::default(),
            memos: Default::default(),
            memo_codes: Default::default(),
            memo_seen: Default::default(),
            memo_carry: None,
            memo_stats: Default::default(),
            memo_said: Vec::new(),
            memo_ops: Vec::new(),
            memo_uses: Vec::new(),
            memo_uses_open: 0,
            memo_uses_base: 0,
            memo_use_parts: Default::default(),
            memo_use_recent: calls::recent_uses(),
            memo_uses_count: (0, None),
            side_effects: 0,
            mints: 0,
            file_writes: 0,
            call_recs: Kept::default(),
            learn_forks: 0,
            guard_seen: GuardSeen::default(),
            job_ended: false,
            ran_off: None,
            path_id: 0,
            path_ids: 0,
            checked_at: 0,
            walked: 0,
            unknown_digits,
            unknown_more,
            cut_texts,
            typed_syms: None,
            kind_constants: Default::default(),
            minted: Default::default(),
            def_body_depth: None,
            definition_sites: Default::default(),
            site_one_ofs: Default::default(),
            expansion_sites: Default::default(),
            site_writes: Default::default(),
            shape_memo: super::empty_shape_memo(),
            spare_tokens: Vec::new(),
            spare_start: Spare(Vec::new()),
            cond_sites: Default::default(),
            source_progress: 0,
            pages: 0,
            doc_mark: 0,
            lines_read: 0,
            call_shape: None,
            edef_depth: 0,
            copy_target: None,
            copies: Vec::new(),
            holes: Vec::new(),
            moving: None,
            scanning: 0,
            scan_undecided: false,
            cacheable_load: None,
            watched: Vec::new(),
            served_inside: None,
            building: None,
            par_kept: false,
            open_spaces: Vec::new(),
            taken_space: None,
            gaps: HashSet::default(),
            pdf_string: false,
            last_file: None,
            read: 0,
            may_have_ended: HashSet::default(),
            recent_file_spans: Kept::default(),
            file_call: None,
            color_specs: Default::default(),
            project_site: None,
            project_call: None,
            typed_at: None,
            text_site: None,
            text_depth: 0,
            built_name: None,
            file_calls: Kept::default(),
            written_lines: Vec::new(),
            name_reads: Default::default(),
            line_sandbox: None,
            line_defined: None,
            stream_files: HashMap::default(),
            call_parts: None,
            nullfont_ends: Default::default(),
            body: Vec::new(),
            spare_args: Default::default(),
            key_names: Vec::new(),
            held: Vec::new(),
            command_level: false,
            package_capture: None,
            suspended: Vec::new(),
            rehearsals: Default::default(),
            rehearsal: None,
            popping_in_read: false,
            reading_command: false,
            head_call: false,
            name_token: None,
            def_command: None,
            own_files: Vec::new(),
            looked: Default::default(),
            hash_files: Default::default(),
            file_ids: HashMap::default(),
            read_marks: HashMap::default(),
            digits_made: (0, 0),
            line_seq: Default::default(),
            gaps_raised: 0,
            tex_errors: 0,
            join_commands: Vec::new(),
            join_hooks: Vec::new(),
            at_join: None,
            fi_mark: None,
            mode_split: None,
            dropping: None,
            dropping_possible: false,
            dropping_breaks: false,
            dropping_nested: false,
            keep_errors: false,
            approximated: false,
            stack_cut: false,
            blind: false,
            on_joined: false,
            arm: false,
            enclosing_unknown_arm: false,
            read_outside: false,
            cut_taint: None,
            gap_depth: None,
            started: std::time::Instant::now(),
            region: Region::default(),
            guard: LineGuard::default(),
            scan_starts: Kept::default(),
            scan_cut: false,
            scan_stop: None,
            skip_log: None,
            clock: None,
            clock_read_at: None,
            stubs: None,
            stub_said: HashSet::default(),
            mode: crate::engine::mode::Modes::VERTICAL,
            par_inserted: None,
            list: crate::engine::mode::Modes::VERTICAL,
            step_depth: 0,
            read_depth: 0,
            quantity_depth: 0,
            stack_base: 0,
            scanner: Scanner::Normal,
            pseudo_file,
            output_sym,
            call_in_library: false,
            ending_output: false,
            probe: None,
            probe_cap: u64::MAX,
            command_text: None,
            material: Default::default(),
            page_touched: false,
            page_grew: false,
            // tex.web § 991: the job starts with an empty page.
            // Its items are recorded for the page's marks.
            natural: crate::engine::mode::Looked::new(Some({
                let mut n = crate::engine::mode::Natural {
                    tail: [crate::engine::mode::Last::Empty; crate::engine::mode::TAIL],
                    ..Default::default()
                };
                n.para.items = Some(0);
                n
            })),
            main_tail: crate::engine::mode::Looked::new(crate::engine::mode::Last::UNKNOWN),
            main_depth: crate::engine::mode::Looked::new(crate::engine::mode::Dim::ANY),
            wild: Wild::default(),
            trace_full: false,
            traced: Some(0),
            checkpoints: Default::default(),
        }
    }

    /// [`Machine::run`], where a bug in satex ends the run with a gap
    /// instead of a crash: what was read so far is still reported.
    pub(super) fn run_guarded(&mut self) {
        let Err(bug) = crate::util::guard::caught(|| self.run()) else { return };
        self.out.exhausted = true;
        let span = self.position_span();
        self.diagnose(Code::InternalError, span, bug.message("here"));
    }

    /// [`Machine::analyze_expecting`], or what the document cache
    /// ([`crate::caches::document`]) holds of it.
    pub fn analyze(source: &str, path: Option<&Path>, cfg: &'a Config) -> Analysis {
        Machine::analyze_after(source, path, cfg, None)
    }

    /// [`Machine::analyze`], numbering its names as `last` did, the names of the run before an edit: what that run
    /// left about names can then be compared ([`crate::analysis::probe::carry_ends`]).
    pub fn analyze_after(source: &str, path: Option<&Path>, cfg: &'a Config, last: Option<&Interner>) -> Analysis {
        let (analysis, later) = Machine::analyze_named(source, path, cfg, last);
        later.into_iter().for_each(Deferred::store);
        analysis
    }

    /// [`Machine::analyze`] without writing the checkpoints yet; the caller stores them later
    /// ([`Deferred::store`]). Written aside and renamed, so a stopped process leaves them whole.
    /// The command line's run: a text piped in is built like a file, as the job `texput`.
    pub fn analyze_later(source: &str, path: Option<&Path>, cfg: &'a Config) -> (Analysis, Option<Deferred<'a>>) {
        Machine::analyze_named(source, path.or(Some(Path::new(NO_FILE))), cfg, None)
    }

    fn analyze_named(
        source: &str,
        path: Option<&Path>,
        cfg: &'a Config,
        last: Option<&Interner>,
    ) -> (Analysis, Option<Deferred<'a>>) {
        use crate::caches::document::{Lookup, lookup};
        match lookup(source, path, cfg) {
            Lookup::Served(analysis) => (*analysis, None),
            Lookup::Record(recording, pending) => {
                let (mut analysis, later) = Machine::analyze_expecting(source, path, cfg, pending, true, last);
                recording.store(&mut analysis);
                (analysis, later)
            }
            Lookup::Off => (Machine::analyze_expecting(source, path, cfg, None, false, last).0, None),
        }
    }

    /// [`Machine::analyze_once`]. A package or class that uses names it never
    /// defines runs once more, after what the packages on disk expect loaded
    /// (`load.expect_detect`), kept when that run defines more. With `disk`, the
    /// build resumes from the last process's checkpoints ([`checkpoint::disk`]).
    pub(super) fn analyze_expecting(
        source: &str,
        path: Option<&Path>,
        cfg: &'a Config,
        pending: Option<Unfinished>,
        disk: bool,
        last: Option<&Interner>,
    ) -> (Analysis, Option<Deferred<'a>>) {
        let mut later = None;
        let first = match path.filter(|_| cfg.limits.build_runs > 1) {
            Some(path) => {
                let mut checkpoints = match disk {
                    true => checkpoint::Checkpoints::from_disk(cfg, path),
                    false => checkpoint::Checkpoints::new(cfg),
                };
                checkpoints.pending = pending;
                checkpoints.names = last.cloned();
                let analysis = Machine::build(&mut checkpoints, source, path, cfg, false);
                if disk && !analysis.crashed() && analysis.tex_steps() >= cfg.limits.checkpoint_disk_steps {
                    later = Some(Deferred { checkpoints, path: path.to_path_buf() });
                }
                analysis
            }
            None => Machine::without_what_crashed(|| Machine::analyze_single(source, path, cfg)),
        };
        let own = matches!(
            crate::project::config::Profile::of_name(path),
            Some(crate::project::config::Profile::Package | crate::project::config::Profile::Class)
        );
        if !own || !cfg.load.expect.is_empty() || !cfg.load.expect_detect {
            return (first, later);
        }
        let class = crate::project::config::Profile::of_name(path) == Some(crate::project::config::Profile::Class);
        let run = |engine: Option<crate::project::config::Engine>, expect: &[String]| {
            let mut with = cfg.clone();
            with.engine = engine.or(with.engine);
            with.load.expect = expect.to_vec();
            Machine::analyze_once(source, path, &with)
        };
        let main = |a: &Analysis| Some(a.main_file);
        let assume = |a: &mut Analysis, message: String| {
            let at = Span { file: a.main_file, line: 1, col: 1 };
            a.facts.diagnostics.push(finding(Code::ExpectedLoad, at, message));
        };
        let (mut best, mut engine) = (first, None);
        if let Some((program, of, names)) = Machine::expected_engine(&best) {
            let second = run(Some(of), &[]);
            if Unmet::of(&second, main).meets(&Unmet::of(&best, main), &second) {
                (best, engine) = (second, Some((program, of)));
                let names: Vec<String> = names.iter().map(|n| format!("`\\{n}`")).collect();
                let message = format!(
                    "read with {program}, whose engine has the primitives this file uses: {}. \
                     Set `engine: {program}` to say so, or `load.expect_detect: false`",
                    names.join(", ")
                );
                assume(&mut best, message);
            }
        }
        if let Some((mut second, expected)) =
            Machine::expecting(&best, main, class, |expect| run(engine.map(|e| e.1), expect))
        {
            // the premises of the run before hold for this one too
            let said = best.facts.diagnostics.iter().filter(|d| d.code == Code::ExpectedLoad);
            second.facts.diagnostics.extend(said.cloned().collect::<Vec<_>>());
            assume(&mut second, expected.message());
            best = second;
        }
        (best, later)
    }

    /// The LaTeX program whose engine has every primitive the main file runs and this run's engine lacks, with them.
    /// Only where nothing named an engine.
    fn expected_engine(first: &Analysis) -> Option<(&'static str, crate::project::config::Engine, Vec<String>)> {
        use crate::project::config::Engine;
        if first.plugins.source(crate::plugins::Kind::Engine) != "default" {
            return None;
        }
        let mut names = Unmet::of(first, |a| Some(a.main_file)).names;
        names.retain(|n| crate::engine::exec::primitive_of_any(n).is_some());
        let has = |engine: Engine| {
            let all = crate::engine::builtins::primitive_names(engine);
            names.iter().all(|n| all.contains_key(n.as_str()))
        };
        let mut programs = Engine::PROGRAMS.iter().filter(|(p, _)| p.ends_with("latex"));
        let (program, engine) = programs.find(|(_, e)| !names.is_empty() && has(*e)).copied()?;
        Some((program, engine, names))
    }

    /// `first` run again after what the package `own` finds in it needs, where that leaves it less unmet. What it needs
    /// is what its code says, never which file happens to load it:
    ///
    /// * a class it tests for, names in an error of its own, or tests a command of, where it raises an error without
    /// * a class whose command it runs
    /// * the packages whose commands it runs. Where those do not work alone, the class they are a part of.
    pub fn expecting(
        first: &Analysis,
        own: impl Fn(&Analysis) -> Option<FileId> + Copy,
        class: bool,
        mut run: impl FnMut(&[String]) -> Analysis,
    ) -> Option<(Analysis, Expected)> {
        /// Classes tried, a run each.
        const TRIED: usize = 3;
        let lacks = Unmet::of(first, own);
        if lacks.names.is_empty() && lacks.errors.is_empty() {
            return None;
        }
        let file = own(first)?;
        let path = Path::new(&first.files.get(usize::from(file))?.path);
        let name = path.file_name()?.to_string_lossy().into_owned();
        // a primitive is an engine's, whatever file writes over it
        let names: Vec<&String> =
            lacks.names.iter().filter(|n| crate::engine::exec::primitive_of_any(n).is_none()).collect();
        if names.is_empty() && lacks.errors.is_empty() {
            return None;
        }
        let cache = crate::caches::format::enabled_cache_dir(&first.settings);
        let definers = crate::caches::exports::definers(first, &first.settings.conventions.definers);
        let exports = crate::caches::exports::Exports::of(
            &first.distribution.roots,
            cache.as_deref(),
            &definers,
            &first.settings.limits,
        );

        // what the file asked for before it raised an error
        let mut tested: Vec<&str> = Vec::new();
        if !lacks.errors.is_empty() {
            for (_, touched) in first.facts.touched.iter().filter(|(f, _)| *f == file) {
                let open = |sym: &Sym| {
                    matches!(first.env.meaning(*sym), Meaning::Undefined)
                        || touched.writes.iter().any(|(written, _)| written == sym)
                };
                tested.extend(
                    touched.reads.iter().map(|(sym, _)| sym).filter(|s| open(s)).map(|s| first.interner.name(*s)),
                );
            }
            tested.sort_unstable();
            tested.dedup();
        }
        let loads = first.facts.loads.iter().filter(|l| l.file.is_some());
        let loaded: HashSet<String> = loads.filter_map(|l| l.kind.file(&l.name)).collect();
        let fits = |file: &str| file != name && !loaded.contains(file) && !exports.reaches(file, &name);
        let known = |file: &str| exports.files.iter().any(|f| f == file);

        // classes by how much of what the file says they answer
        let mut classes: Vec<(String, usize)> = Vec::new();
        let mut vote = |class: &str, by: usize| {
            if fits(&class_file(class)) {
                match classes.iter_mut().find(|(c, _)| c == class) {
                    Some((_, votes)) => *votes = votes.saturating_add(by),
                    None => classes.push((class.to_string(), by)),
                }
            }
        };
        if !class {
            let asked = tested.iter().filter_map(|t| t.strip_prefix("ver@")?.class_stem());
            asked.for_each(|c| vote(c, usize::MAX));
            let words = lacks.errors.iter().flat_map(|e| e.split(|c: char| !c.is_alphanumeric() && c != '-'));
            let words = words.flat_map(|w| [w].into_iter().chain(w.split('-').filter(move |p| *p != w)));
            words.filter(|w| !w.is_empty() && known(&class_file(w))).for_each(|w| vote(w, usize::MAX));
            let of = names.iter().map(|n| n.as_str()).chain(tested.iter().copied());
            of.for_each(|n| exports.classes_for(n).iter().for_each(|c| vote(c, 1)));
        }
        classes.sort_by_key(|(_, votes)| std::cmp::Reverse(*votes));

        let mut packages: Vec<String> = names.iter().filter_map(|n| exports.package_for(n)).collect();
        packages.retain(|p| fits(&package_file(p)));
        packages.sort();
        packages.dedup();
        let asked = tested.iter().filter_map(|t| t.strip_prefix("ver@")?.package_stem());
        let asked: Vec<String> = asked.filter(|p| fits(&package_file(p))).map(str::to_string).collect();

        // a second run and whether what it read first lacks names itself, which is then no file to read alone
        let mut attempt = |class: Option<&String>, packages: &[String], among: &[String]| {
            let files: Vec<String> = class.into_iter().chain(packages).cloned().collect();
            let second = run(&files);
            let left = Unmet::of(&second, own);
            let expected =
                Expected { files, among: among.to_vec(), names: lacks.names.len(), defined: lacks.defined_in(&second) };
            let broken = left.around > lacks.around;
            let met = !broken && left.meets(&lacks, &second);
            (met.then_some((second, expected)), broken, left.names.is_empty() && left.errors.is_empty())
        };
        // packages that answer all of it need no class
        let (partly, broken) = match packages.is_empty() {
            true => (None, false),
            false => match attempt(None, &packages, &[]) {
                (Some(met), _, true) => return Some(met),
                (met, broken, _) => (met, broken),
            },
        };
        for (class, votes) in classes.iter().take(TRIED) {
            let among: Vec<String> = classes.iter().filter(|c| c.1 == *votes).map(|c| c.0.clone()).collect();
            if let (Some(met), ..) = attempt(Some(class), &packages, &among) {
                return Some(met);
            }
        }
        if partly.is_some() {
            return partly;
        }
        if broken && !class {
            let among = exports.classes_around(&packages, &name);
            if let Some(met) = among.iter().take(TRIED).find_map(|c| attempt(Some(c), &[], &among).0) {
                return Some(met);
            }
        }
        asked.iter().take(TRIED).find_map(|p| attempt(None, std::slice::from_ref(p), &[]).0)
    }

    /// The build as latexmk runs it (challenge 11): runs until the files read back
    /// (`.aux`, `.toc`, ...) match the run before. The files live in the overlay,
    /// never on disk. A run resumes from the last checkpoint before the first read
    /// of a changed file. Past `limits.build_runs`, still changing files are read as unknown text.
    pub fn analyze_build(source: &str, path: Option<&Path>, cfg: &'a Config) -> Analysis {
        match path.filter(|_| cfg.limits.build_runs > 1) {
            Some(path) => Machine::build(&mut checkpoint::Checkpoints::new(cfg), source, path, cfg, false),
            None => Machine::analyze_single(source, path, cfg),
        }
    }

    /// [`Machine::analyze_once`], for a build of one run (`limits.build_runs` 1). TeX would run again where the run
    /// wrote a file it looked for, or cited or indexed for one: then the limit cut the build.
    fn analyze_single(source: &str, path: Option<&Path>, cfg: &'a Config) -> Analysis {
        let Some(path) = path else { return Machine::analyze_once(source, None, cfg) };
        let (mut analysis, reads) = crate::project::overlay::logged(|| Machine::analyze_once(source, Some(path), cfg));
        let base = Machine::base_of(Some(path));
        let looked = |at: &Path| reads.iter().any(|r| r.path.components().eq(at.components()));
        // An empty text is as good as no file.
        let filled = |text: &Option<String>| text.as_ref().is_none_or(|t| !t.trim().is_empty());
        let again = |(at, text): (PathBuf, Option<String>)| filled(&text) && looked(&at);
        let tool = |at: Option<PathBuf>, made: &dyn Fn() -> Made| {
            let at = at.filter(|at| looked(at))?;
            Machine::contained("", Some(at), made).0.filter(|(_, text)| text.is_some())
        };
        let stale = !analysis.exhausted
            && (analysis.written.iter().any(|(name, text)| again((base.join(name), text.clone())))
                || tool(Machine::bbl_path(&base, path), &|| {
                    Machine::virtual_bbl(&analysis, &base, path, &mut Vec::new())
                })
                .into_iter()
                .chain(tool(Some(Machine::job_file(path, "ind")), &|| Machine::virtual_ind(&analysis, path)))
                .any(again));
        if stale {
            analysis.limits.push(LimitHit { key: "build_runs", value: 1, at: Span::default(), count: 1 });
        }
        analysis
    }

    /// `run`, and once more where it hit a bug with packages served from their caches: those are read live then and
    /// stored anew ([`package_cache::LIVE`]). What was kept may be what is wrong, and a document read to its end says
    /// more than one read up to the bug. A run served nothing hits the same bug again, so it is not repeated.
    fn without_what_crashed(mut run: impl FnMut() -> Analysis) -> Analysis {
        let (analysis, served) = crate::util::slot::within(&package_cache::SERVED, false, &mut run);
        if !served || !analysis.crashed() || crate::analysis::probe::unwanted() {
            return analysis;
        }
        crate::util::progress::message(format_args!(
            "satex: a run on cached packages hit a bug, so it runs once more without them. Please report it: {}",
            analysis
                .facts
                .diagnostics
                .iter()
                .find(|d| d.code == Code::InternalError)
                .map_or("", |d| d.message.as_str())
        ));
        crate::util::slot::within(&package_cache::LIVE, true, run).0
    }

    /// [`Machine::build_from`], once more from nothing kept where a bug ended it ([`Machine::without_what_crashed`]).
    pub fn build(
        checkpoints: &mut checkpoint::Checkpoints<'a>,
        source: &str,
        path: &Path,
        cfg: &'a Config,
        keep: bool,
    ) -> Analysis {
        Machine::without_what_crashed(|| {
            if checkpoints.kept_any() {
                package_cache::SERVED.set(true);
            }
            let analysis = Machine::build_from(checkpoints, source, path, cfg, keep);
            if analysis.crashed() {
                checkpoints.forget();
            }
            analysis
        })
    }

    /// [`Machine::analyze_build`] from `checkpoints`. With `keep`, they hold the build's
    /// files for the next build of an edit (the language server's). The overlay has
    /// them only while the build runs, else another run would read them as project files.
    fn build_from(
        checkpoints: &mut checkpoint::Checkpoints<'a>,
        source: &str,
        path: &Path,
        cfg: &'a Config,
        keep: bool,
    ) -> Analysis {
        let mut runs = u32::from(cfg.limits.build_runs).max(1);
        let mut confirms = false;
        let base = Machine::base_of(Some(path));
        let mut files = BuildOverlay::default();
        let mut widened: HashSet<PathBuf> = HashSet::default();
        // The widened files a run wrote exact, each once: the run after reads what that one wrote.
        let mut narrowed: HashSet<PathBuf> = HashSet::default();
        // Each file's texts the runs wrote, to tell a cycle from growth.
        let mut written: HashMap<PathBuf, HashSet<String>> = HashMap::default();
        // Each file's line keys the last run changed ([`line_changes`]).
        let mut moved: HashMap<PathBuf, HashSet<String>> = HashMap::default();
        let mut run = 1;
        // `limits.seconds` bounds the build, not each run: a run starts only if
        // the time left fits one as long as the last. The clock starts once the
        // kernel is in place. Package caching is no part of the budget ([`Analysis::caching`]).
        (checkpoints.build_started, checkpoints.build_caching) = (None, std::time::Duration::ZERO);
        checkpoints.least = if keep { 0 } else { cfg.cache.rejoin_steps };
        let elapsed = |c: &Checkpoints| {
            c.build_started.map_or(std::time::Duration::ZERO, |s| s.elapsed()).saturating_sub(c.build_caching)
        };
        let budget = std::time::Duration::from_secs(cfg.limits.seconds);
        // Later runs replay the caches the first stored: the build reports the first.
        let mut caches = None;
        // The last run that was not stopped by a budget, encoded ([`Report`]).
        let mut complete: Option<Report> = None;
        let mut history = Vec::new();
        // The files of a finished build before this one, until run 1 says which it writes too.
        let mut left: Vec<PathBuf> = Vec::new();
        let mut leftovers = false;
        // The finished build that left them: its files and runs.
        let mut before = BuildPending::default();
        // Stopped for a newer text, the build leaves the last one's files ([`Checkpoints::analyze`]).
        let last = checkpoints.pending.clone().filter(|(run, _)| keep && run.is_none());
        // A build an earlier process left between two runs goes on from there. One it finished
        // left its files, as latexmk finds the last build's on disk: run 1 reads them.
        if let Some((earlier, pending)) = checkpoints.pending.take() {
            run = (pending.run + 1).min(runs);
            if pending.run == 0 {
                before = BuildPending { files: pending.files.clone(), runs: pending.runs, ..Default::default() };
            }
            for (at, text) in pending.files {
                files.given.extend(crate::project::overlay::text(&at).map(|t| (at.clone(), t)));
                crate::project::overlay::set_written(&at, text);
                files.placed.push(at);
            }
            if pending.run == 0 {
                left = files.placed.clone();
                leftovers = !left.is_empty();
            }
            widened = pending.widened.into_iter().collect();
            written = pending.written.into_iter().map(|(at, texts)| (at, texts.into_iter().collect())).collect();
            history = earlier.as_ref().map(|e| (*e.written_runs).clone()).unwrap_or_default();
            complete = earlier.and_then(|e| Report::keep(*e, cfg.verbose >= 2));
        }
        let in_build = (Held::new(&IN_BUILD, true), Held::new(&LINE_CHOICES, cfg.limits.line_choices.into()));
        let first = run;
        // What keeping the last run for the report took ([`Report`]), said with the next run.
        let mut kept_in = std::time::Duration::ZERO;
        let mut analysis = loop {
            let before = elapsed(checkpoints);
            let stat = RunStat::now().filter(|_| cfg.verbose >= 1);
            crate::util::progress::set_run(run, runs);
            crate::util::work::did("build run");
            let mut laps = crate::util::progress::Laps::new(cfg.verbose >= 2, "build run");
            let mut early: Vec<PathBuf> =
                Machine::bbl_path(&base, path).into_iter().chain([Machine::job_file(path, "ind")]).collect();
            early.retain(|at| !crate::project::overlay::holds(at));
            // Each build file as it was before this run, where the build changes it after
            // ([`Report::Files`]): a `.bbl` the run makes itself was not there.
            let mut undo: Vec<(PathBuf, Option<String>)> = early.iter().map(|at| (at.clone(), None)).collect();
            let (mut analysis, _) =
                crate::util::slot::within(&CUT_NOW, RUN_CUT.get() == run, || checkpoints.analyze(source, path));
            laps.lap("run");
            analysis.build_runs = run;
            // A `.bbl` or `.ind` the run made when it looked for one ([`Machine::early_tool_file`]) is
            // the build's. One the run did not read is gone, so the one made below counts as new.
            for at in early.iter().filter(|at| crate::project::overlay::holds(at)) {
                files.placed.push(at.clone());
                if !analysis.files.iter().any(|f| Path::new(&f.path).components().eq(at.components())) {
                    crate::project::overlay::remove(at);
                }
            }
            crate::util::progress::phase("bibliography and index");
            let mut gone = Machine::tool_files(&mut analysis, &base, path);
            // One this document does not write any more is gone, as in a build from nothing.
            let writes = |at: &PathBuf| analysis.written.iter().any(|(name, _)| base.join(name) == *at);
            let dead = |at: &PathBuf| !analysis.stopped() && !writes(at) && !gone.contains(at);
            let dead: Vec<PathBuf> = std::mem::take(&mut left).into_iter().filter(dead).collect();
            gone.extend(dead);
            laps.lap("bibliography, index");
            history.push(analysis.written.clone());
            caches.get_or_insert_with(|| (analysis.package_caches.clone(), analysis.format.clone()));
            // A budget stopped it: no other run, and the last one that ran
            // to its end says more than this one.
            if analysis.exhausted {
                let bugs: Vec<Diagnostic> =
                    (analysis.facts.diagnostics.iter().filter(|d| d.code == Code::InternalError))
                        .map(|d| Diagnostic { span: Span::default(), origin: None, ..d.clone() })
                        .collect();
                // A hit's place names a file of this run's table: kept by path.
                let hits = |a: &mut Analysis| -> Vec<(LimitHit, Option<String>)> {
                    let hits = std::mem::take(&mut a.limits);
                    let path = |h: &LimitHit| a.files.get(h.at.file as usize).map(|f| f.path.clone());
                    hits.into_iter().map(|h| (path(&h), h)).map(|(at, h)| (h, at)).collect()
                };
                let (mut earlier, hits) = match complete.take() {
                    Some(Report::Files(before)) => {
                        // This run goes before the last runs again: two runs are never held at once.
                        let hits = hits(&mut analysis);
                        drop(analysis);
                        let again =
                            Machine::run_again(checkpoints, source, path, run - 1, [&undo, &before], cfg.verbose >= 1);
                        (again, hits)
                    }
                    Some(Report::Encoded(e)) => match e.open() {
                        Some(earlier) => (earlier, hits(&mut analysis)),
                        None => break analysis,
                    },
                    None => break analysis,
                };
                // Not a green: the file table may differ, so said at no place.
                for (mut hit, path) in hits {
                    hit.at = match earlier.files.iter().position(|f| Some(&f.path) == path.as_ref()) {
                        Some(id) => Span { file: id as FileId, ..hit.at },
                        None => Span::default(),
                    };
                    earlier.limits.push(hit);
                }
                earlier.exhausted = true;
                // Time cut the run, not the build: a later process starts this run again
                // from the files it read, with its own time.
                if cfg.limits.seconds > 0 && earlier.limits.iter().any(|hit| hit.key == "seconds") {
                    earlier.build_pending =
                        Some(Box::new(Machine::pending(run - 1, &mut files.placed, &widened, &written)));
                }
                let why = if bugs.is_empty() { "a budget" } else { "a bug of satex" };
                earlier.facts.diagnostics.extend(bugs);
                earlier.facts.diagnostics.push(Diagnostic {
                    severity: Severity::Imprecision,
                    ..finding(
                    Code::BudgetExhausted,
                    Span::default(),
                    format!(
                        "build run {run} stopped at {why}. This report is of run {} of the build, which read an older state of the build's files",
                        run - 1
                    ),
                    )
                });
                break earlier;
            }
            // the run started with the earlier runs' caching ([`Checkpoints::build_caching`])
            checkpoints.build_caching = analysis.caching;
            let took = elapsed(checkpoints).saturating_sub(before);
            // What the run read or defined that a build file defines: keys (`\ref`
            // tests `\r@⟨key⟩`), expanded macros (`\@abspage@last`), and defined ones
            // (`\slnc@note`, for lines its read loop would run). A changed line naming none of them changes nothing the run depends on.
            // Built for the first changed line only.
            let referenced = std::cell::LazyCell::new(|| -> crate::fixed::HashSet<String> {
                let read = |o: &&Occurrence| matches!(o.kind, OccKind::Ref | OccKind::Cite | OccKind::KeyUse);
                analysis.facts.occurrences.iter().filter(read).map(|o| format!("{{{}}}", o.key)).collect()
            });
            let expanded = std::cell::LazyCell::new(|| -> crate::fixed::HashSet<&str> {
                (analysis.facts.expansions.iter().map(|e| e.name))
                    .chain(analysis.facts.defs.iter().map(|d| d.name))
                    .map(|n| analysis.interner.name(n))
                    .collect()
            });
            // A line that names nothing (counttexruns' run count) is data a `\read`
            // takes as it stands: what the run made of it is not seen here.
            let reads = |line: &str| {
                !line.trim().is_empty() && !line.contains('\\')
                    || referenced.iter().any(|key| line.contains(key.as_str()))
                    || line.split('\\').skip(1).any(|cs| {
                        let end = cs.find(|c: char| !(c.is_ascii_alphabetic() || c == '@')).unwrap_or(cs.len());
                        end > 0 && expanded.contains(&cs[..end])
                    })
            };
            // A run on the files of the build before reports what it read there: those must set the
            // same things in the same order, as a build from nothing reads this document's own.
            let joined = |t: &str| t.chars().any(crate::engine::tex::written_join);
            let others = |old: &str, new: &str| {
                leftovers && run == first && !joined(old) && !old.lines().map(line_key).eq(new.lines().map(line_key))
            };
            let matters = |old: &str, new: &str| {
                let (old, new): (crate::fixed::HashSet<&str>, crate::fixed::HashSet<&str>) =
                    (old.lines().collect(), new.lines().collect());
                old.symmetric_difference(&new).any(|line| reads(line))
            };
            // Only a file the run read, or looked for, sends it round again.
            // Still goes to the overlay, as TeX leaves it on disk.
            let looked = checkpoints.looked();
            let read_files: Vec<&Path> =
                analysis.files.iter().filter(|f| !f.sought).map(|f| Path::new(&f.path)).collect();
            let missing = |at: &Path| !read_files.iter().any(|p| p.components().eq(at.components()));
            let mut narrows = false;
            // The run before the last moved no line that the one before it moved, and none is read as a join: the
            // build is settling. So the next run reads the files as they stand, and ends the build where it leaves
            // them so. Only where it moves a line once more does one run past the bound read the join: read
            // earlier, page numbers that are settling would be any number.
            if run + 1 == runs && run > u32::from(cfg.limits.build_widen_after) && !confirms && widened.is_empty() {
                let moves_on = analysis.written.iter().any(|(name, text)| {
                    let at = base.join(name);
                    let now = crate::project::overlay::text(&at).unwrap_or_default();
                    let again = |k: &String| moved.get(&at).is_some_and(|before| before.contains(k));
                    // A line of data that came with the last run and is gone again moved twice too.
                    let gone = |t: &str| data_lines(t, &now).any(|l| again(&l.to_string()));
                    joined(&now) || text.as_ref().is_some_and(|t| line_changes(&now, t).iter().any(again) || gone(t))
                });
                if !moves_on {
                    (runs, confirms) = (runs + 1, true);
                }
            }
            // Files this run left changed, and whether that means another run.
            let mut changed: Vec<(PathBuf, Option<String>, bool)> = analysis
                .written
                .iter()
                // A file a program made (`\write18`) is not text the run wrote:
                // what is known of it (a PDF's size) is kept apart, not in the overlay.
                .filter(|(name, text)| text.is_some() || cfg.load.is_build_file(&base.join(name)))
                .filter_map(|(name, text)| {
                    let at = base.join(name);
                    // The run's own copy only: one on disk is an engine's.
                    let now = crate::project::overlay::text(&at);
                    // A file not there yet is an empty one. One the run looked
                    // for and did not find gets read whole next time: the commands
                    // in it (`\contentsline`) were never expanded, so no line of it
                    // can be judged by what the run read.
                    // A file only `\read` took lines of (logreq checks the head of its `.run.xml`)
                    // is read alike while the lines taken stand: the read saw no other.
                    let taken = crate::project::overlay::lines_taken(checkpoints.reads(), &at).map(|k| k as usize);
                    let alike =
                        |old: &str, new: &str| taken.is_some_and(|k| old.lines().take(k).eq(new.lines().take(k)));
                    let again = text.as_ref().is_none_or(|new| {
                        let old = now.as_deref().unwrap_or_default();
                        looked.iter().any(|p| p.components().eq(at.components()))
                            && (missing(&at) && !new.trim().is_empty()
                                || others(old, new)
                                || !alike(old, new) && matters(old, new))
                    });
                    // A line changed again by a rerun (a label's page that moves on) is
                    // read as the join of both texts: a widening, so the build settles.
                    // Lines only added (`\bibcite`) or changed once stay exact. A widened
                    // file is only joined, so its text only grows, and a file the build before
                    // left joined stays so. One written exact from the join does not hang on which
                    // text it read, so it is written so from itself: one more run reads it exact.
                    let left_joined = || run == first && now.as_deref().is_some_and(joined);
                    let changes = text.as_ref().map(|t| line_changes(now.as_deref().unwrap_or_default(), t));
                    // -vv: what kind of line moved, to see what keeps a build from settling.
                    if cfg.verbose >= 2
                        && let Some(moved) = changes.as_ref().filter(|c| !c.is_empty())
                    {
                        let mut kinds: std::collections::BTreeMap<&str, usize> = Default::default();
                        for key in moved {
                            let name = key.trim_start();
                            let ends = |(_, c): &(usize, char)| !c.is_ascii_alphabetic() && *c != '@';
                            let end = name.char_indices().skip(1).find(ends).map_or(name.len(), |(i, _)| i);
                            *kinds.entry(&name[..end]).or_default() += 1;
                        }
                        crate::util::progress::note!(
                            "satex: build run {run} moved {} lines of {name}: {kinds:?}",
                            moved.len()
                        );
                    }
                    let mut marks = changes.clone().unwrap_or_default();
                    if let Some(t) = &text {
                        marks.extend(data_lines(now.as_deref().unwrap_or_default(), t).map(str::to_string));
                    }
                    let before = moved.insert(at.clone(), marks).unwrap_or_default();
                    let widen = widened.contains(&at)
                        || left_joined()
                        || run > u32::from(cfg.limits.build_widen_after)
                            // The first run wrote every line anew: a second run's change is one again.
                            && changes.is_some_and(|c| c.iter().any(|k| run == 2 || before.contains(k)));
                    if widen {
                        widened.insert(at.clone());
                    }
                    let fresh: Vec<String> = text.iter().flat_map(|t| texts_of(t)).map(str::to_string).collect();
                    let seen = written.entry(at.clone()).or_default();
                    let exact = |t: &str| widen && now.as_deref().is_some_and(joined) && !joined(t);
                    let text = match text {
                        Some(t) if run + 1 < runs && !widen => t.clone(),
                        // Not past the bound: there the build ends on the join, which holds this text.
                        // Nor for an edit's run: a build from nothing ends on the join too, and the key would wait
                        // for a whole run more.
                        Some(t)
                            if run < runs && exact(t) && !(keep && left_joined()) && narrowed.insert(at.clone()) =>
                        {
                            narrows = true;
                            t.clone()
                        }
                        Some(t) => {
                            let orders: HashSet<u64> = seen.iter().map(|x| line_order(x)).collect();
                            let ordered = |x: &str| orders.contains(&line_order(x));
                            let old = now.as_deref().unwrap_or_default();
                            crate::util::slot::within(&LAST_JOIN, run + 1 >= runs, || {
                                widen_text(old, t, |x| seen.contains(x), ordered)
                            })
                            .0
                        }
                        None => crate::engine::tex::UNKNOWN_ANY.to_string(),
                    };
                    seen.extend(fresh);
                    (now.as_deref() != Some(text.as_str())).then_some((at, Some(text), again))
                })
                .collect();
            // A build from nothing ends with its first run where no file that run looked for got a line. A run on files
            // the last build left, or on what a run made of them, goes again without them then: that one found none.
            let looked_for = |at: &Path| looked.iter().any(|p| p.components().eq(at.components()));
            let blank = |text: &Option<String>| text.as_ref().is_some_and(|t| t.trim().is_empty());
            if leftovers
                && !analysis.stopped()
                && !analysis.written.iter().any(|(name, text)| looked_for(&base.join(name)) && !blank(text))
            {
                changed.retain(|(at, ..)| !looked_for(at));
                let mine = analysis.written.iter().map(|(name, _)| base.join(name));
                gone.extend(mine.filter(|at| looked_for(at) && crate::project::overlay::holds(at)));
            }
            for at in gone {
                let again = looked.iter().any(|p| p.components().eq(at.components()));
                changed.push((at, None, again));
            }
            laps.lap("files changed");
            drop(laps);
            if cfg.verbose >= 1 {
                let names: Vec<_> = (changed.iter().filter(|c| c.2).filter_map(|(at, ..)| at.file_name()))
                    .map(|n| n.to_string_lossy())
                    .collect();
                let a = &analysis;
                let resident = stat.as_ref().map_or(0, |s| s.resident);
                let stat = stat.zip(RunStat::now()).map(|(s, e)| e.since(&s)).unwrap_or_default();
                crate::util::progress::note!(
                    "satex: build run {run} took {:.1}s ({} of {} steps run, {} served, replays saved {}, carried {}, \
                     {} MiB resident at start, {:.1}s cpu, {} faults, report kept in {:.2}s), changed: {}",
                    took.as_secs_f64(),
                    checkpoints.ran.0,
                    a.steps,
                    a.served_steps,
                    a.call_memo[2],
                    a.call_memo_carried[2],
                    resident >> 20,
                    stat.cpu,
                    stat.faults,
                    kept_in.as_secs_f64(),
                    names.join(", ")
                );
            }
            if cfg.verbose >= 2 {
                for (at, text, _) in &changed {
                    let text = text.as_deref().unwrap_or_default();
                    let now = crate::project::overlay::text(at).unwrap_or_default();
                    let old: HashSet<&str> = now.lines().collect();
                    text.lines().filter(|l| !old.contains(l)).for_each(|l| crate::util::progress::note!("  + {l}"));
                    let new: HashSet<&str> = text.lines().collect();
                    now.lines().filter(|l| !new.contains(l)).for_each(|l| crate::util::progress::note!("  - {l}"));
                }
            }
            // A run that read a join: the report holds for every value the join names, and says so.
            let read_joined = |at: &&PathBuf| crate::project::overlay::text(at).is_some_and(|t| joined(&t));
            let mut names: Vec<_> = (files.placed.iter().filter(read_joined).filter_map(|at| at.file_name()))
                .map(|n| n.to_string_lossy().into_owned())
                .collect();
            names.sort();
            names.dedup();
            let ends = !changed.iter().any(|c| c.2) || run >= runs && !narrows;
            if ends && !names.is_empty() {
                analysis.facts.diagnostics.push(finding(Code::BuildWidened,
                    Span::default(),
                    format!(
                        "the last build run read {} as the join of what the runs before wrote: a number that moved is any number of its sign, a text any of its kind",
                        names.join(", ")
                    ),
                ));
            }
            if !changed.iter().any(|c| c.2) {
                break analysis;
            }
            // A file read back that gained a line not known: the next run would read less than
            // this one did, so it cannot settle. The build ends here, as at its last run.
            let worse = changed.iter().filter(|c| c.2).find(|(at, text, _)| {
                let now = crate::project::overlay::text(at).unwrap_or_default();
                text.as_deref()
                    .is_some_and(|t| t.lines().any(|l| is_unknown_line(l) && !now.lines().any(is_unknown_line)))
            });
            if let Some((at, ..)) = worse {
                let name = at.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                analysis.facts.diagnostics.push(finding(Code::BuildUnsettled,
                    Span::default(),
                    format!("build run {run} wrote lines of {name} it did not know: the build ends at this run, which read the files of the run before"),
                ));
                break analysis;
            }
            // files still change at the last run: TeX would run again
            if run >= runs && !narrows {
                analysis.limits.push(LimitHit {
                    key: "build_runs",
                    value: u64::from(cfg.limits.build_runs.max(1)),
                    at: Span::default(),
                    count: 1,
                });
                break analysis;
            }
            // A rerun of the files this run read may rejoin its states ([`Machine::rejoin`]),
            // costing only the stretches it cannot skip. A cut ends it soundly: the report
            // is this run's, and a later process goes on from the files.
            let rejoins = cfg.cache.rejoin && changed.iter().filter(|c| c.2).all(|(at, ..)| !missing(at));
            let names = changed.iter().filter(|c| c.2).filter_map(|(at, ..)| at.file_name());
            crate::util::progress::again(&names.map(|n| n.to_string_lossy().into_owned()).collect::<Vec<_>>());
            for (at, text, _) in changed {
                let was = crate::project::overlay::text(&at);
                if !files.placed.contains(&at) {
                    files.given.extend(was.clone().map(|t| (at.clone(), t)));
                }
                undo.push((at.clone(), was));
                match text {
                    Some(text) => crate::project::overlay::set_written(&at, text),
                    None => crate::project::overlay::remove(&at),
                }
                files.placed.push(at);
            }
            // No time for a run as long as the last (or none left for one that may rejoin): the
            // build stops between two runs, and a later process goes on from its files.
            let next = if rejoins { std::time::Duration::ZERO } else { took };
            if cfg.limits.seconds > 0 && (elapsed(checkpoints) + next >= budget || BUILD_CUT.get() == run) {
                analysis.limits.push(LimitHit {
                    key: "seconds",
                    value: cfg.limits.seconds,
                    at: Span::default(),
                    count: 1,
                });
                analysis.build_pending = Some(Box::new(Machine::pending(run, &mut files.placed, &widened, &written)));
                break analysis;
            }
            if let Some(hear) = &checkpoints.between_runs {
                hear(&analysis);
            }
            let reading = std::time::Instant::now();
            super::stream::passed(&analysis);
            // the reader's time is none of the build's
            if let Some(started) = checkpoints.build_started.as_mut() {
                *started += reading.elapsed();
            }
            run += 1;
            // Its tables would stay beside the next run's, so only its files are kept, to
            // run it again should the next stop. If the time left cannot hold two runs as
            // long as this one, the run is kept encoded.
            let clock = std::time::Instant::now();
            complete = match cfg.limits.seconds > 0 && elapsed(checkpoints) + took * 2 >= budget {
                true => Report::keep(analysis, cfg.verbose >= 2),
                false => Some(Report::Files(undo)),
            };
            kept_in = clock.elapsed();
            checkpoints.meet = false;
        };
        drop(in_build);
        checkpoints.meet = true;
        checkpoints.memo_carry = None;
        crate::util::progress::set_run(1, 1);
        if !analysis.stopped() {
            analysis.build_files = Machine::build_files(&mut files.placed);
        }
        // A build whose runs wrote the last one's files as they found them, not joined into them,
        // is at that one's fixpoint: the runs that led there, a cycle among them, stand for its own.
        let found = |name: &String, text: &String| before.files.iter().any(|(at, t)| at.ends_with(name) && t == text);
        let same =
            |run: &Vec<(String, Option<String>)>| run.iter().all(|(n, t)| t.as_ref().is_some_and(|t| found(n, t)));
        if !before.runs.is_empty() && !analysis.stopped() && history.iter().all(same) {
            history = before.runs;
        }
        if keep {
            let kept = Machine::build_files(&mut files.placed);
            let made = (None, BuildPending { files: kept, runs: history.clone(), ..Default::default() });
            checkpoints.pending = Some(match analysis.exhausted && crate::analysis::probe::unwanted() {
                true => last.unwrap_or(made),
                false => made,
            });
        }
        drop(files);
        // the user's dependency file, not the one depp wrote during the build
        analysis.plugins.depp = crate::plugins::depp::needs(&analysis);
        (analysis.package_caches, analysis.format) = caches.unwrap_or_default();
        analysis.written_runs = history.into();
        analysis
    }

    /// The bibliography tool's and makeindex's files, made from what the run wrote, added to
    /// it. One a tool makes no more is gone, as in a fresh build: a copy an earlier build left
    /// stays no input (an entry removed from the `.bib` leaves its `\cite` undefined).
    fn tool_files(analysis: &mut Analysis, base: &Path, path: &Path) -> Vec<PathBuf> {
        let mut gone = Vec::new();
        let mut unreadable = Vec::new();
        let bbl = Machine::contained("making the bibliography", Machine::bbl_path(base, path), || {
            Machine::virtual_bbl(analysis, base, path, &mut unreadable)
        });
        let ind = Machine::contained("making the index", Some(Machine::job_file(path, "ind")), || {
            Machine::virtual_ind(analysis, path)
        });
        let (made, bugs): (Vec<_>, Vec<_>) = [bbl, ind].into_iter().unzip();
        analysis.facts.diagnostics.extend(bugs.into_iter().flatten());
        for file in unreadable {
            analysis.facts.diagnostics.push(finding(
                Code::BibUnreadable,
                Span::default(),
                format!("cannot read {}: the citations from it are not known", file.display()),
            ));
        }
        for (at, text) in made.into_iter().flatten() {
            match (text, at.file_name()) {
                (Some(text), Some(name)) => analysis.written.push((name.to_string_lossy().into(), Some(text))),
                (None, _) if crate::project::overlay::holds(&at) => gone.push(at),
                _ => {}
            }
        }
        gone
    }

    /// The file a tool makes at `at`, or, where a bug in satex ends its making, any text and the finding that says so:
    /// the document's runs and lints stand, and nothing is claimed about what the file holds.
    pub(super) fn contained(
        doing: &str,
        at: Option<PathBuf>,
        make: impl FnOnce() -> Made,
    ) -> (Made, Option<crate::analysis::facts::Diagnostic>) {
        match crate::util::guard::caught(make) {
            Ok(made) => (made, None),
            Err(bug) => {
                let any = at.map(|at| (at, Some(format!("{}\n", crate::engine::tex::UNKNOWN_ANY))));
                (any, Some(finding(Code::InternalError, Span::default(), bug.message(doing))))
            }
        }
    }

    /// Build run `run` once more, from the files it read ([`Report::Files`]). `undo` holds the
    /// files as before each later run, latest first. Its time is its own, not the build's.
    fn run_again(
        checkpoints: &mut checkpoint::Checkpoints<'a>,
        source: &str,
        path: &Path,
        run: u32,
        undo: [&[(PathBuf, Option<String>)]; 2],
        verbose: bool,
    ) -> Analysis {
        let put = |files: Vec<(PathBuf, Option<String>)>| {
            for (at, text) in files {
                match text {
                    Some(text) => crate::project::overlay::set_written(&at, text),
                    None => crate::project::overlay::remove(&at),
                }
            }
        };
        let now = undo.iter().flat_map(|u| u.iter()).map(|(at, _)| (at.clone(), crate::project::overlay::text(at)));
        let now: Vec<_> = now.collect();
        // Each file's first change is taken back last: it is left as before run `run`.
        put(undo.iter().flat_map(|u| u.iter().rev()).cloned().collect());
        if verbose {
            crate::util::progress::note!("satex: build run {run} again, for the report");
        }
        checkpoints.build_started = None;
        let mut analysis = checkpoints.analyze(source, path);
        analysis.build_runs = run;
        Machine::tool_files(&mut analysis, &Machine::base_of(Some(path)), path);
        put(now);
        analysis
    }

    /// The build after its run `run`, for a later process to go on from.
    pub(super) fn pending(
        run: u32,
        placed: &mut Vec<PathBuf>,
        widened: &HashSet<PathBuf>,
        written: &HashMap<PathBuf, HashSet<String>>,
    ) -> BuildPending {
        let mut written: Vec<_> =
            written.iter().map(|(at, texts)| (at.clone(), texts.iter().cloned().collect::<Vec<_>>())).collect();
        written.iter_mut().for_each(|(_, texts)| texts.sort());
        written.sort();
        let mut widened: Vec<_> = widened.iter().cloned().collect();
        widened.sort();
        BuildPending { run, files: Machine::build_files(placed), widened, written, runs: Vec::new() }
    }

    /// The build's files in the overlay, by path.
    pub(super) fn build_files(placed: &mut Vec<PathBuf>) -> Vec<(PathBuf, String)> {
        placed.sort();
        placed.dedup();
        placed.iter().filter_map(|at| Some((at.clone(), crate::project::overlay::text(at)?))).collect()
    }

    /// The file with extension `ext` the job at `path` names: that of a piped text ([`NO_FILE`]) is `texput`.
    fn job_file(path: &Path, ext: &str) -> PathBuf {
        if path == Path::new(NO_FILE) { Path::new("texput") } else { path }.with_extension(ext)
    }

    /// Where the build's bibliography tool leaves its `.bbl`.
    pub(super) fn bbl_path(base: &Path, path: &Path) -> Option<PathBuf> {
        Some(base.join(Machine::job_file(path, "bbl")))
    }

    /// The build's `.bbl` or `.ind`, made when its first run looks for it, from the citations or index entries so far.
    /// Where `\bibliography` or `\printindex` stands after them, the tool's input is complete, so
    /// the build needs a run less. At the run's end the file is made from the whole run and
    /// compared: a later citation changes it, and the build goes round again.
    pub(crate) fn early_tool_file(&mut self, name: &str) {
        let name = name.trim();
        if self.building_kernel
            || ![".bbl", ".ind"].iter().any(|ext| name.ends_with(ext))
            || !IN_BUILD.get()
            || !self.cfg.bib.early
            || self.cfg.load.build_files
        {
            return;
        }
        let Some(main) = self.out.file_path(self.out.main_file).map(Path::to_path_buf) else { return };
        let base = Machine::base_of(Some(&main));
        let index = name.ends_with(".ind");
        let at = if index { Some(Machine::job_file(&main, "ind")) } else { Machine::bbl_path(&base, &main) };
        let Some(at) = at else { return };
        if at.file_name() != Path::new(name).file_name() || crate::project::overlay::holds(&at) {
            return;
        }
        // What the run wrote so far, related as its end relates it: the same keys, the same file.
        // Entries wait for their page to ship: the page set now.
        let mut so_far = self.clone();
        // a bug here is told at the run's end, where the file is made again
        let made = || match index {
            true => {
                crate::util::seen::own(|| so_far.ship_pending());
                let as_written = |t: &str| crate::engine::source::as_written(t).into_owned();
                let written = so_far.outputs.iter().filter(|(name, _)| name.ends_with(".idx"));
                so_far.out.written = written.map(|(n, t)| (n.clone(), t.as_deref().map(as_written))).collect();
                Machine::virtual_ind(&so_far.out, &main)
            }
            false => {
                crate::analysis::observe::relate(&mut so_far);
                Machine::virtual_bbl(&so_far.out, &base, &main, &mut Vec::new())
            }
        };
        if let Some((at, Some(text))) = Machine::contained("", Some(at), made).0 {
            crate::project::overlay::set_written(&at, text);
        }
    }

    /// The `.bbl` the build's bibliography tool would make from the
    /// entries the document cites, as satex writes it: where it goes and
    /// its text. None without a bibliography database or a citation.
    /// A database that cannot be read is pushed to `unreadable`, and the file is then any text: its
    /// entries may be cited, so a `.bbl` made from the readable ones would be a claim about them.
    pub(super) fn virtual_bbl(analysis: &Analysis, base: &Path, path: &Path, unreadable: &mut Vec<PathBuf>) -> Made {
        let cites = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Cite);
        let keys: Vec<&str> = cites.map(|o| o.key.as_str()).collect();
        let mut files: Vec<PathBuf> = Vec::new();
        for o in crate::plugins::bib::named(analysis) {
            let Some(file) = crate::plugins::bib::resolve(analysis, &o.key, o.detail.as_deref()) else { continue };
            if !files.contains(&file) {
                files.push(file);
            }
        }
        let mut texts: Vec<String> = Vec::new();
        for file in files {
            match crate::plugins::bib::text(analysis, &file) {
                Some(text) => texts.push(crate::engine::source::foreign(&text).unwrap_or(text)),
                None => unreadable.push(file),
            }
        }
        let at = Machine::bbl_path(base, path)?;
        // The `.bbl` as any text, unless an editor holds it.
        let any_text = |at: PathBuf| {
            let text = || format!("{}\n", crate::engine::tex::UNKNOWN_ANY);
            (!crate::project::overlay::holds(&at)).then(|| (at, Some(text())))
        };
        if !unreadable.is_empty() && !keys.is_empty() {
            return any_text(at);
        }
        let all = keys.contains(&"*");
        if texts.is_empty() || keys.is_empty() {
            return Some((at, None));
        }
        let model = crate::plugins::bib::model::of(analysis, &path.to_string_lossy());
        let (known, preamble) = crate::plugins::bib::database(
            texts.iter().map(String::as_str),
            crate::plugins::bib::reader(analysis),
            &model.macros,
        );
        // The entry of each key, the first of a name; `*` cites every entry left.
        let mut named: HashMap<String, usize> = HashMap::default();
        // a `@control` hands the style its settings (biblatex, REVTeX), no work
        for (i, e) in known.iter().enumerate().filter(|(_, e)| e.kind != "control") {
            model.names(e).for_each(|k| _ = named.entry(model.key(k)).or_insert(i));
        }
        let rest: Vec<&str> = if all { known.iter().map(|e| e.key.as_str()).collect() } else { Vec::new() };
        let mut cited: Vec<crate::plugins::bib::Entry> = Vec::new();
        let mut taken: HashSet<usize> = HashSet::default();
        let mut missing: Vec<&str> = Vec::new();
        for key in keys.into_iter().chain(rest) {
            let Some(&i) = named.get(&model.key(key)) else {
                missing.extend(Some(key).filter(|k| *k != "*"));
                continue;
            };
            if !taken.insert(i) {
                continue;
            }
            // BibTeX writes the key as first cited, biber as the entry spells it
            let key = if model.biblatex { known[i].key.as_str() } else { key };
            cited.push(crate::plugins::bib::Entry { key: key.to_string(), ..known[i].clone() });
        }
        if cited.is_empty() {
            return Some((at, None));
        }
        // a `crossref` parent's fields: every one with BibTeX, biblatex's rules with biber
        let to = |parent: &str, kind: &str, f: &str| match model.biblatex {
            true => model.inherited(parent, kind, f),
            false => vec![f.to_string()],
        };
        let inherited: Vec<crate::plugins::bib::Entry> =
            cited.iter().map(|e| crate::plugins::bib::inherit(e, &known, to)).collect();
        let cited: Vec<&crate::plugins::bib::Entry> = inherited.iter().collect();
        let loaded = |name: &str| analysis.facts.loads.iter().any(|l| l.name == name);
        // biblatex names its list in the `.bcf` it wrote.
        // With BibTeX its control entry (`\jobname-blx.bib`) ends in the sorting that names the list.
        let written =
            |end: &str| analysis.written.iter().find(|(n, _)| n.ends_with(end)).and_then(|(_, t)| t.as_deref());
        let bcf = written(".bcf");
        let control: Option<Vec<&str>> = written("-blx.bib")
            .and_then(|t| Some(t.split("options = {").nth(1)?.split('}').next()?.split(':').collect()));
        let named = control.as_ref().and_then(|c| c.last());
        let named = named.map(|sorting| format!("{sorting}/global//global/global/global"));
        let list =
            loaded("biblatex").then(|| named.as_deref().map_or_else(|| crate::plugins::bib::bcf_datalist(bcf), Some));
        // A list not known: the last `.bbl` stays, or with none the file is any text.
        let Some(list) = list.map_or(Some(None), |l| l.map(Some)) else { return any_text(at) };
        let option = |key: &str| bcf?.split(&format!("<bcf:key>{key}</bcf:key>")).nth(1).map(str::trim_start);
        // The control entry gives its options by place: the macro that writes it names each place.
        let writer = analysis.interner.lookup("blx@ctrl").map(|sym| analysis.env.meaning(sym));
        let value = |key: &str| match &control {
            Some(c) => {
                let Some(crate::engine::tex::Meaning::Macro(writer)) = &writer else { return None };
                c.get(control_place(&writer.replacement_text, &analysis.interner, key)?).copied()
            }
            None => option(key)?.strip_prefix("<bcf:value>")?.split('<').next(),
        };
        let on = |key: &str| value(key) == Some("1");
        let number = |key: &str| value(key)?.parse().ok();
        let sort_names = number("maxsortnames").zip(number("minsortnames"));
        let (dates, prefix, natbib) = (on("labeldateparts"), on("useprefix"), loaded("natbib"));
        // BibTeX says it in its log alone
        missing.retain(|_| control.is_none());
        let style = crate::plugins::bib::Style { list, dates, natbib, sort_names, prefix, model, preamble, missing };
        let text = crate::plugins::bib::virtual_bbl(&cited, &style);
        Some((at, Some(text)))
    }

    /// One `\indexentry` argument split by makeindex's special characters: per level its sort key and
    /// its shown text (they differ after the actual character), and the page format after the
    /// encapsulator. A quoted character is plain.
    fn index_entry(entry: &str, marks: IndexMarks) -> (Vec<String>, Vec<String>, Option<String>) {
        let (mut keys, mut shown) = (Vec::new(), Vec::new());
        let (mut key, mut text, mut after_actual) = (String::new(), String::new(), false);
        let mut chars = entry.chars();
        let mut format = None;
        while let Some(c) = chars.next() {
            match c {
                c if c == marks.quote => {
                    if let Some(c) = chars.next() {
                        if !after_actual {
                            key.push(c);
                        }
                        text.push(c);
                    }
                }
                c if c == marks.level => {
                    keys.push(std::mem::take(&mut key).to_lowercase());
                    shown.push(std::mem::take(&mut text));
                    after_actual = false;
                }
                c if c == marks.actual && !after_actual => {
                    after_actual = true;
                    text.clear();
                }
                c if c == marks.encap => {
                    format = Some(chars.collect::<String>());
                    break;
                }
                c => {
                    if !after_actual {
                        key.push(c);
                    }
                    text.push(c);
                }
            }
        }
        keys.push(key.to_lowercase());
        shown.push(text);
        (keys, shown, format)
    }

    /// The `.ind` makeindex makes from the `.idx` the run wrote, in its default style:
    /// sorted by sort key (`key@shown`), sub-entries after `!`, one entry's pages merged,
    /// a page format after `|` (`|textbf`). None without index entries.
    pub(super) fn virtual_ind(analysis: &Analysis, path: &Path) -> Option<(PathBuf, Option<String>)> {
        let at = Machine::job_file(path, "ind");
        let idx = analysis.written.iter().find(|(name, _)| name.ends_with(".idx")).and_then(|(_, t)| t.as_deref());
        let Some(idx) = idx else { return Some((at, None)) };
        // (sort keys, shown levels, page as printed)
        let mut entries: Vec<(Vec<String>, Vec<String>, String)> = Vec::new();
        // `doc` writes its entries for makeindex's `gind.ist`, any other class for the default style.
        let marks = match analysis.files.iter().any(|f| f.path.ends_with("/doc.sty")) {
            true => IndexMarks::GIND,
            false => IndexMarks::DEFAULT,
        };
        for line in idx.lines() {
            let Some(rest) = line.trim().strip_prefix("\\indexentry{") else { continue };
            let Some((entry, page)) = rest.rsplit_once("}{") else { continue };
            let page = page.trim_end_matches('}');
            let (keys, shown, format) = Self::index_entry(entry, marks);
            let page = match format {
                Some(f) if !f.starts_with('(') && !f.starts_with(')') => format!("\\{f}{{{page}}}"),
                _ => page.to_string(),
            };
            entries.push((keys, shown, page));
        }
        if entries.is_empty() {
            return Some((at, None));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let mut text = String::from("\\begin{theindex}\n");
        let (mut last, mut letter): (Vec<String>, Option<char>) = (Vec::new(), None);
        for (keys, shown, page) in &entries {
            let first = keys[0].chars().next();
            if letter.is_some() && first != letter {
                text.push_str("\n  \\indexspace\n");
            }
            letter = first;
            if *keys == last {
                // another page of the same entry
                if !text.ends_with(&format!(", {page}")) {
                    text.push_str(&format!(", {page}"));
                }
                continue;
            }
            for (level, item) in
                shown.iter().enumerate().skip(keys.iter().zip(&last).take_while(|(a, b)| a == b).count())
            {
                let cmd = ["item", "subitem", "subsubitem"][level.min(2)];
                text.push_str(&format!("\n  \\{cmd} {item}"));
                if level + 1 < shown.len() {
                    continue;
                }
                text.push_str(&format!(", {page}"));
            }
            last.clone_from(keys);
        }
        text.push_str("\n\n\\end{theindex}\n");
        Some((at, Some(text)))
    }

    /// What the project around `base` holds, empty where discovery is off.
    pub fn discovered(cfg: &Config, base: &Path) -> crate::plugins::Discovery {
        match cfg.plugins.discovery {
            true => crate::plugins::discovery::around(base, cfg.limits.walkers(), cfg),
            false => Default::default(),
        }
    }

    /// The directory a run of the file at `path` reads from. `-f doc.tex`
    /// has an empty parent, not a missing one, so the filter is what keeps
    /// a bare name rooted at the working directory.
    pub fn base_of(path: Option<&Path>) -> PathBuf {
        path.and_then(|p| p.parent().map(Path::to_path_buf))
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
    }

    pub fn analyze_once(source: &str, path: Option<&Path>, cfg: &'a Config) -> Analysis {
        // Memory is counted per run, apart from runs beside it in the process.
        let (_run, _entered) = crate::analysis::budget::Run::start();
        let (mut m, id) = Machine::begin(source, path, cfg);
        m.stream(id, source, None);
        m.run_guarded();
        m.stream_end();
        m.conclude(id, source)
    }

    /// Runs the batch program `source` (a docstrip `.ins`, or a `.dtx` that unpacks itself) under `cfg`
    /// ([`crate::project::literate::unpack`]): what it writes is kept with the place each line came from
    /// ([`Analysis::origins`]).
    pub fn unpack(source: &str, batch: &Path, cfg: &Config) -> Analysis {
        let (_run, _entered) = crate::analysis::budget::Run::start();
        crate::project::literate::unpacking(|| {
            let (mut m, id) = Machine::begin(source, Some(batch), cfg);
            m.out.origins = Some(Default::default());
            m.run_guarded();
            m.conclude(id, source)
        })
    }

    /// The files docstrip makes of `dtx` ([`crate::project::literate::products`]).
    pub fn products(dtx: &Path, source: &str, cfg: &Config) -> crate::project::literate::Products {
        let project = Project::discover_with(&Machine::base_of(Some(dtx)), &cfg.l3build);
        crate::project::literate::products(dtx, source, &crate::project::literate::project_batches(&project, cfg), cfg)
    }

    /// A run of `source` set up to read it: the format installed, the
    /// file's frame pushed, `\everyjob` run.
    pub(super) fn begin(source: &str, path: Option<&Path>, cfg: &'a Config) -> (Self, FileId) {
        Self::begin_after(source, path, cfg, None, false)
    }

    /// The control words of `source` that plain.tex writes and the LaTeX of the run `out` lacks, as `\magnification`
    /// and `\headline`. Not those the source defines itself, nor what a document's class makes (`\bf`, `load.alone`).
    fn plain_words<'s>(out: &Analysis, cfg: &Config, source: &'s str) -> Vec<&'s str> {
        let (Some(kernel), true) = (&out.kernel, out.plugins.kernel_assumed()) else { return Vec::new() };
        let written = |file: &str| -> Option<String> {
            let path = out.distribution.tex_file(file)?;
            crate::project::overlay::read_bytes(&path).ok().map(|b| crate::engine::source::decode(&b))
        };
        let words = crate::plugins::code_words(source);
        let primitives = crate::engine::builtins::primitive_names(out.plugins.engine);
        let defines = |(name, rest): &(&str, &str), next: &str| {
            matches!(primitives.get(*name), Some(Primitive::Def { .. } | Primitive::Let { .. }))
                && rest.trim_start().strip_prefix('\\').is_some_and(|r| r.starts_with(next))
        };
        let own: HashSet<&str> = words.windows(2).filter(|w| defines(&w[0], w[1].0)).map(|w| w[1].0).collect();
        let lacks = |w: &str| !out.interner.lookup(w).is_some_and(|sym| kernel.is_defined(sym));
        let mut found: Vec<&str> = words.iter().map(|w| w.0).filter(|w| !own.contains(w) && lacks(w)).collect();
        for (file, holds) in [("plain.tex".to_string(), true), (class_file(&cfg.load.alone), false)] {
            if !found.is_empty() {
                // without the file (a playground without a class) nothing is told apart
                let Some(text) = written(&file) else { return Vec::new() };
                let there: HashSet<&str> = crate::plugins::code_words(&text).into_iter().map(|w| w.0).collect();
                found.retain(|w| there.contains(w) == holds);
            }
        }
        found
    }

    /// Whether `source`, which names no format and was begun as LaTeX in `self`, is plain TeX: it uses commands only plain
    /// TeX defines, and a run under plain TeX finds each command of the project's files defined.
    fn reads_as_plain(&self, source: &str, path: Option<&Path>, cfg: &'a Config) -> bool {
        let words = Self::plain_words(&self.out, cfg, source);
        if words.is_empty() || self.out.format.is_none() {
            return false;
        }
        let (mut m, id) = Self::begin_after(source, path, cfg, None, true);
        m.run_guarded();
        let plain = m.conclude(id, source);
        let defined = |w: &&str| {
            let sym = plain.interner.lookup(w);
            plain.kernel.as_ref().zip(sym).is_some_and(|(kernel, sym)| kernel.is_defined(sym))
        };
        words.iter().any(defined)
            && !plain.exhausted
            && !plain.facts.expansions.iter().any(|e| e.meaning.undefined() && plain.project_file(e.span.file))
    }

    /// Whether `source`, which names no class, is a document by way of a file it reads: a run with nothing around it
    /// opens one.
    pub(super) fn reads_document(source: &str, path: Option<&Path>, cfg: &Config) -> bool {
        let mut by_itself = cfg.clone();
        by_itself.load.alone.clear();
        let (mut m, _) = Machine::begin(source, path, &by_itself);
        m.run_guarded();
        m.inputs_document()
    }

    /// Whether a run of `source` would start from the format the run `out` did, where the commands decide it.
    pub(super) fn keeps_format(out: &Analysis, cfg: &Config, source: &str) -> bool {
        out.plugins.source(crate::plugins::Kind::Kernel) != crate::plugins::BY_COMMANDS
            && Self::plain_words(out, cfg, source).is_empty()
    }

    /// [`Machine::begin`], after a run that built and stored the kernel, where `built`
    /// ([`Machine::install_format`]). `plain`: under plain TeX ([`Machine::reads_as_plain`]).
    fn begin_after(
        source: &str,
        path: Option<&Path>,
        cfg: &'a Config,
        built: Option<FormatInfo>,
        plain: bool,
    ) -> (Self, FileId) {
        use crate::project::literate::{self, Literate};
        let mut m = Machine::new(cfg, Machine::base_of(path));
        let engine = m.out.plugins.engine;
        // A `.dtx` is the documentation `latex` makes of it as written, or (`load.product`) one of the files
        // docstrip makes of it, read as written there with every line standing where the `.dtx` holds it.
        // A `.ins` is a batch file and runs as written.
        let literate = path.and_then(Literate::of);
        let mut product = None;
        if let (Some(Literate::Dtx), Some(path), false) = (literate, path, cfg.load.product.is_empty()) {
            let also = literate::project_batches(&m.out.project, cfg);
            let made = literate::product(path, source, &cfg.load.product, &also, cfg).unwrap_or_default();
            // The run's own source stands for each file made of it, before what the project's batch files say.
            for (name, made) in made.iter() {
                m.resolver.unpack(name, made.stands(Some(path)), made.clone(), true);
            }
            product = made.get_key_value(&cfg.load.product).map(|(name, made)| (name.clone(), made.clone()));
        }
        // Magic comments stay with the file as written: they live in comment lines,
        // where a `.dtx` keeps its documentation.
        let code = product.as_ref().map_or(source, |(_, made)| made.text.as_str());
        // The file the run reads as: the product's name for a part of a `.dtx`.
        let named = product.as_ref().map(|(name, _)| Path::new(name.as_str())).or(path);
        m.out.timings.start(Phase::Discovery);
        m.out.distribution = m.resolver.distribution().clone();
        m.out.timings.start(Phase::Format);
        let kind = match crate::project::config::Profile::of_name(named) {
            Some(crate::project::config::Profile::Package) => LoadKind::Package,
            Some(crate::project::config::Profile::Class) => LoadKind::Class,
            _ => LoadKind::Input,
        };
        let name = path.map_or_else(|| NO_FILE.to_string(), |p| p.display().to_string());
        let id = m.register_file(name, kind);
        m.out.main_file = id;
        m.out.literate = literate;
        if kind.is_package() {
            m.catcodes.at_letter(true);
        }
        m.out.plugins.discovery = Self::discovered(&m.cfg, &m.base);
        m.read_plugins(source, path);
        if plain {
            m.out.plugins.use_plain();
        }
        // `Plugins::resolve` ran before the source was read, so a magic
        // comment may have named a different engine than the table installed
        // in `Machine::new` assumed.
        if m.out.plugins.engine != engine {
            // No name is held yet but those every engine starts with, so the run starts as one
            // configured for this engine does and shares its kernel.
            (m.out.interner, m.env) = Self::initex(cfg, m.out.plugins.engine);
        }
        // The engine is settled: every source read from here on, the kernel
        // and the document included, is decoded the way it reads a file.
        crate::engine::source::set_encoding(m.out.plugins.engine.encoding());
        m.catcodes.follow_engine();
        let (code, invalid) = crate::engine::source::recode_read(code, path);
        let code = code.as_ref();
        if m.cfg.plugins.preload {
            let project = m.out.project.clone();
            let base = m.base.clone();
            let configured = m.cfg.preload.clone();
            m.out.plugins.read_preload(source, &project, &base, configured.as_deref());
        }
        m.install_parameters();
        if m.install_format(built, path) {
            let (mut next, id) = Self::begin_after(source, path, cfg, m.out.format.take(), plain);
            next.out.timings.after(m.out.timings);
            return (next, id);
        }
        m.install_clock();
        m.install_ambient();
        m.env.sets = set_limits(&m.cfg.limits);
        // What the kernel wrote (latex.ltx's `texsys.aux` holds the clock) is the
        // format build's: kept, it made every package cache root differ per minute.
        m.outputs = Rc::default();
        // Building the kernel happens once and is its own phase: the document's
        // budget starts once the format is in place. Charging it to the document
        // reported a `budget-exhausted` gap that warm runs never had.
        m.started = std::time::Instant::now();
        // The engine's `-interaction` overrides what the format dumped
        // (tex.web § 1337).
        let mode = m.intern("interactionmode");
        m.env.set_value(mode, crate::engine::value::Value::Int(m.cfg.interaction as i64), true);
        m.install_output();
        m.out.kernel = Some(Box::new(m.env.snapshot()));
        if !plain && literate.is_none() && kind == LoadKind::Input && m.reads_as_plain(source, path, cfg) {
            let (mut next, id) = Self::begin_after(source, path, cfg, None, true);
            next.out.timings.after(m.out.timings);
            return (next, id);
        }
        // A batch file's run names what it makes.
        if literate == Some(Literate::Ins) {
            m.out.origins.get_or_insert_default();
        }
        m.out.timings.start(Phase::Document);
        m.out.timings.enter_file(id);
        if let Some(invalid) = invalid {
            let name = path.map_or("the document".into(), |p| p.file_name().unwrap_or_default().to_string_lossy());
            m.note_invalid(&name, invalid, Some(id), Span { file: id, line: 1, col: 1 });
        }
        if m.resolver.cut {
            m.limit_reached("search_entries", Span { file: id, line: 1, col: 1 });
        }
        match &product {
            Some((name, made)) if made.assumed => m.diagnose(
                Code::ProductAssumed,
                Span { file: id, line: 1, col: 1 },
                format!(
                    "no batch file makes a file of this source: `{name}` is assumed to be all its code but \
                     the guard `driver` (all-but-driver)"
                ),
            ),
            None if literate == Some(Literate::Dtx) && !cfg.load.product.is_empty() => m.diagnose(
                Code::ProductNotMade,
                Span { file: id, line: 1, col: 1 },
                format!("no batch run makes `{}` of this source: it is read as written", cfg.load.product),
            ),
            _ => {}
        }
        // A package or class alone is loaded by a document made for it, which the load then reads.
        let around = path
            .filter(|_| literate.is_none() || product.is_some())
            .and_then(|path| m.document_around(named.unwrap_or(path), path, kind));
        let (text, file) = match &around {
            Some(document) => {
                m.alone = Some((code.into(), Rc::default()));
                (document.as_str(), m.register_file(ALONE.to_string(), LoadKind::Input))
            }
            None => (code, id),
        };
        let mouth = match &product {
            Some((_, made)) if around.is_none() => Mouth::file(text, file).from_origins(m.origins_of(made)),
            _ => Mouth::file(text, file),
        };
        let body = around.is_none().then(|| m.body_around(source, code, path, kind)).flatten();
        let made = if body.is_some() { m.register_file(ALONE.to_string(), LoadKind::Input) } else { id };
        let (before, after) = body.unwrap_or_default();
        // The main file lies between the two halves, as one the document reads.
        if !after.is_empty() {
            m.input.push(Frame::file(Mouth::file(&after, made)));
        }
        m.input.push(Frame::file(mouth));
        if !before.is_empty() {
            m.input.push(Frame::file(Mouth::file(&before, made)));
        } else if around.is_none() {
            m.push_expected(kind);
        }
        // tex.web § 1337: `\everyjob` runs after the format is in place, so what it
        // sets from the clock (expl3's `\c_sys_year_int`) is the run's, not the cache's.
        let job = m.intern("everyjob");
        if let crate::engine::value::Value::Toks(toks) = m.env.value(job)
            && !toks.is_empty()
        {
            m.run_tokens(toks);
            m.rebase_steps(0);
        }
        let cfg = m.base_cfg;
        if !cfg.pretex.is_empty() {
            let toks = m.tokenize(&cfg.pretex);
            m.push_tokens(toks.into());
        }
        // `--steps` counts the document's tokens, not the job's nor what
        // installing the format took.
        m.read = 0;
        (m, id)
    }

    /// What the document's run leaves, once it ran: the hooks after it,
    /// and the facts drawn from all it recorded.
    pub(super) fn conclude(self, id: FileId, source: &str) -> Analysis {
        let mut m = self;
        let mut laps = crate::util::progress::Laps::new(m.cfg.verbose >= 2, "conclude");
        m.out.run = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        // Dated back by the time the run has spent, so what follows it shares what is left.
        let now = std::time::Instant::now();
        m.out.started = Some(now.checked_sub(m.clocked()).unwrap_or(m.started));
        m.report_missing_end(source);
        m.report_assumed_kernel(id);
        m.out.facts.job_ended = m.job_ended;
        // tex.web § 1054: `\end` ships out what is left, deferred writes too.
        m.ship_pending();
        let mut written: Vec<(String, Option<String>)> =
            (m.outputs.iter().filter(|(n, _)| *n != ANY_OUTPUT && *n != MOVED))
                .map(|(n, t)| {
                    (
                        n.trim_start_matches(MAY_OUTPUT).to_string(),
                        t.as_deref().map(|t| crate::engine::source::as_written(t).into_owned()),
                    )
                })
                .collect();
        written.sort_unstable_by(|a, b| (&a.0, a.1.is_none()).cmp(&(&b.0, b.1.is_none())));
        written.dedup_by(|a, b| a.0 == b.0);
        m.out.written = written;
        // The document's own run only: nested runs read part of it.
        m.report_unread_inputs();
        crate::analysis::observe::text_break(&mut m);
        laps.lap("end");
        m.out.timings.enter_file(id);
        m.out.timings.leave_file();
        m.out.timings.start(Phase::Hooks);
        m.out.journal_size = m.env.journal_len();
        m.out.held_tokens_left = m.held_tokens;
        if let Some(start) = m.load_start.take() {
            m.out.load_steps += m.out.steps.saturating_sub(start);
        }
        if m.cfg.plugins.tools {
            use crate::analysis::facts::LoadStatus;
            let loads = m.out.facts.loads.iter().filter(|load| load.kind.is_package());
            let read =
                |status| matches!(status, LoadStatus::Read | LoadStatus::AlreadyLoaded | LoadStatus::Reconfigured);
            let unread: Vec<&str> = loads.filter(|load| !read(load.status)).map(|load| load.name.as_str()).collect();
            let project = m.out.project.clone();
            fn extension(file: &String) -> Option<&str> {
                std::path::Path::new(file).extension()?.to_str()
            }
            let opened = m.out.written.iter().map(|(name, _)| name);
            let written: Vec<&str> = m.out.facts.written_files.iter().chain(opened).filter_map(extension).collect();
            let read = m.out.facts.loads.iter().map(|load| &load.name);
            let asked: Vec<&str> = m.out.facts.absent.iter().chain(read).filter_map(extension).collect();
            m.out.plugins.read_tools(&unread, &written, &asked, &project, &m.cfg);
        }
        if let Some(dir) = m.cache_dir() {
            crate::caches::format::tidy(&dir, m.cfg.eviction());
        }
        crate::util::progress::clear();
        if let Some((key, at)) = m.degraded_at {
            let (percent, times) = (m.limits.degrade_at_percent, m.pressure);
            m.diagnose(
                Code::PrecisionDegraded,
                at,
                format!(
                    "{percent}% of limits.{key} used: the limits that only cost time (paths, sets, choices, \
                     loop and recursion widening, fork and line budgets) were halved {times} time(s) from here \
                     so the run finishes"
                ),
            );
        }
        laps.lap("tools");
        m.out.plugins.depp = crate::plugins::depp::needs(&m.out);
        m.say_clock();
        m.out.timings.finish();
        laps.lap("depp");
        m.link_csname_calls();
        laps.lap("csname calls");
        m.out.calls.finish();
        m.out.observed.finish();
        laps.lap("call graphs");
        crate::analysis::observe::relate(&mut m);
        laps.lap("relate");
        m.link_cross_references();
        laps.lap("cross references");
        m.collect_fonts();
        laps.lap("fonts");
        // Hover and `explain` read a joined fact's texts from its token's binding.
        let joined: Vec<(Sym, Rc<[Rc<MacroDef>]>)> = m.site_one_ofs.iter().map(|(s, d)| (*s, d.clone())).collect();
        for (sym, defs) in joined {
            let may = defs.iter().map(|d| explore::text_meaning(d.replacement_text.rc())).collect::<Vec<_>>();
            m.env.constant(sym, Binding { may: Some(may.into()), ..Binding::builtin(Meaning::Unknown) });
        }
        m.env.run_over();
        m.out.env = std::mem::take(&mut m.env).into();
        m.out.wild = std::mem::take(&mut m.wild);
        m.out.catcodes = (*m.catcodes).clone();
        let live = std::mem::take(&mut m.diag_live);
        let mut row = 0..;
        m.out.facts.diagnostics.retain(|_| live.get(row.next().unwrap_or_default()).is_none_or(|&n| n > 0));
        // A place named by what its line sets ([`Mouth::kept_lines`]) is shown where the file holds that line now.
        let shown = |at: Option<Span>| at.map_or(0, |at| m.out.shown_line(at.file, at.line));
        let lines: Vec<[u32; 3]> =
            m.out.facts.diagnostics.iter().map(|d| [Some(d.span), d.origin, d.opened].map(shown)).collect();
        let hits: Vec<u32> = m.out.limits.iter().map(|hit| shown(Some(hit.at))).collect();
        for (d, [at, origin, opened]) in m.out.facts.diagnostics.iter_mut().zip(lines) {
            d.span.line = at;
            d.origin.iter_mut().for_each(|o| o.line = origin);
            d.opened.iter_mut().for_each(|o| o.line = opened);
        }
        m.out.limits.iter_mut().zip(hits).for_each(|(hit, line)| hit.at.line = line);
        laps.lap("diagnostics");
        drop(laps);
        m.out
    }

    /// Expand a value for reporting. With no list, everything the gullet can
    /// expand is expanded. A list narrows that to the macros it names.
    pub(super) fn expand_reported(&mut self, tokens: &[Token]) -> Vec<Token> {
        let allowed = self.cfg.expand_in_reports.clone();
        if allowed.is_empty() {
            return self.expand_tokens(Rc::from(tokens.to_vec()));
        }
        let mut out = Vec::with_capacity(tokens.len());
        for token in tokens {
            let Tok::Cs(sym) = token.tok else {
                out.push(*token);
                continue;
            };
            if !allowed.iter().any(|name| name == self.name(sym)) {
                out.push(*token);
                continue;
            }
            let body = Rc::from(vec![*token]);
            out.extend(self.expand_tokens(body));
        }
        out
    }

    /// The field name and the internal macro (`\title`, `\author`, `\date`) store the
    /// argument in. Rendered through hyperref's `\pdfstringdef` when loaded, which drops
    /// what only sets type; `Metadata::source` keeps the raw tokens. `\maketitle` reads
    /// them inside the body, so each is rendered as it is set, while the body's macros are defined.
    pub(super) const METADATA: [(&'static str, &'static str); 3] =
        [("title", "@title"), ("author", "@author"), ("date", "@date")];

    /// Render one metadata field, if this name is one.
    /// `copied`: made by `\let`, as `\maketitle` empties `\@title` once it has set it.
    pub(super) fn record_metadata(&mut self, sym: Sym, copied: bool) {
        let Some(&(field, _)) = Self::METADATA.iter().find(|(_, name)| self.name(sym) == *name) else {
            return;
        };
        let Some(macro_def) = self.env.meaning(sym).as_macro().cloned() else { return };
        let source = crate::engine::tex::detokenize(&macro_def.replacement_text, &self.out.interner);
        let source = squeeze(&source);
        let tokens = macro_def.replacement_text.to_vec();
        // A field the run never set holds the format's default. Its own
        // definitions stand where the field was set (`\gdef\@title`).
        let Some(at) = self.out.facts.defs.iter().rev().find(|d| d.name == sym).map(|d| d.span) else { return };
        // A default no document text is in and that only says something (`\@latex@error{No \title given}`) is no value.
        let given = tokens.iter().any(|t| self.project_file(t.span.file));
        let says = !given && self.aside(|m| m.expand_tokens(Rc::from(&tokens[..])).iter().any(|t| m.speaks(*t)));
        let expanded = if says { Vec::new() } else { self.aside(|m| m.expand_as_pdf_string(&tokens, at)) };
        let text = squeeze(&self.pdf_string_text(&expanded));
        // `\maketitle` empties `\@title` by `\let` once it has set it: the title is what it
        // held before. `\title{}` sets no title.
        if text.is_empty() && copied {
            return;
        }
        self.out.metadata.retain(|entry| entry.field != field);
        if !text.is_empty() {
            self.out.metadata.push(Metadata { field, text, source });
        }
    }

    /// Whether `token` writes to the terminal or a file: what follows is no text of the page.
    fn speaks(&self, token: Token) -> bool {
        use crate::engine::builtins::Primitive;
        let prim = token.cs().and_then(|cs| self.env.meaning(cs).prim());
        matches!(prim, Some(Primitive::Message { .. } | Primitive::Write))
    }

    /// `f`, run as satex's own work that no TeX run does (`\title` rendered
    /// as a PDF string), then the path put back as it was: the groups and
    /// conditionals it left open, its writes, cuts and errors (siunitx's
    /// `\day` is `d` in a PDF string) are not the document's.
    pub(super) fn aside<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        // The facts whole: a list left out here said `\today` undefined that only this run expanded.
        let (state, env, limits) = (self.save_path(), self.env.clone(), self.out.limits.clone());
        let kept = (self.out.facts.clone(), self.tex_errors);
        // A served load would leave what its recording logged here.
        let log = self.package_capture.as_ref().map(|rec| rec.log.clone());
        // All that name a fact by its place in the list.
        let texts = self.scratch.site_texts.clone();
        let sites = (self.definition_sites.clone(), self.expansion_sites.clone(), self.cond_sites.clone());
        let rows = (self.diag_seen.clone(), self.diag_live.clone(), self.row_logged_at.clone(), self.last_raised);
        let (raised, undo) = ((self.diag_raised.clone(), self.diag_raised_base), self.undo.len());
        let out = f(self);
        self.restore_path(state);
        // The uses go on: a copy starts without them ([`crate::engine::env::LastUse`]).
        let take = std::mem::take::<crate::engine::env::LastUse>;
        let touched = (take(&mut self.env.touched), take(&mut self.env.kind_touched), take(&mut self.env.tested));
        (self.env, self.out.limits) = (env, limits);
        (self.env.touched, self.env.kind_touched, self.env.tested) = touched;
        (self.out.facts, self.tex_errors) = kept;
        if let (Some(rec), Some(log)) = (&mut self.package_capture, log) {
            rec.log.back_to(log);
        }
        self.scratch.site_texts = texts;
        (self.definition_sites, self.expansion_sites, self.cond_sites) = sites;
        (self.diag_seen, self.diag_live, self.row_logged_at, self.last_raised) = rows;
        (self.diag_raised, self.diag_raised_base) = raised;
        self.undo.truncate(undo);
        self.undo_kept = self.undo_kept.min(self.undo.len());
        out
    }

    /// The document-properties form of a token list: hyperref's `\pdfstringdef\⟨cs⟩{⟨text⟩}`
    /// (hyperref manual, "PDF strings") makes it when loaded, else the expanded list's
    /// characters. Run it in [`Machine::aside`]: it changes the state.
    pub(super) fn expand_as_pdf_string(&mut self, tokens: &[Token], span: Span) -> Vec<Token> {
        // hyperref's PDF string, else what LaTeX writes text with
        // (`\protected@edef`, `\protect` as `\noexpand`): a robust `\\`
        // stays a command.
        let definer = ["pdfstringdef", "protected@edef"]
            .into_iter()
            .filter_map(|name| self.out.interner.lookup(name))
            .find(|&sym| self.env.meaning(sym).as_macro().is_some());
        if let Some(define) = definer {
            // A name of satex's own (`\u{4}`), which no query shows.
            let target = self.intern("\u{4}pdfstring");

            let mut run = vec![Token::new(Tok::Cs(define), span), Token::new(Tok::Cs(target), span)];
            run.push(Token::new(Tok::Chr('{', Catcode::Begin), span));
            run.extend_from_slice(tokens);
            run.push(Token::new(Tok::Chr('}', Catcode::End), span));
            self.run_tokens(Rc::from(run));
            let body = self.env.meaning(target).as_macro().map(|m| m.replacement_text.to_vec()).unwrap_or_default();
            if self.name(define) != "pdfstringdef" {
                return body;
            }
            return decode_pdf_string(&self.text_of(&body))
                .chars()
                .map(|c| Token::new(Tok::Chr(c, text_catcode(c)), span))
                .collect();
        }
        self.pdf_string = true;
        let expanded = self.expand_reported(tokens);
        self.pdf_string = false;
        expanded
    }

    /// The text an expanded token list contributes to a PDF string: its characters
    /// and spaces. Other commands set type, and hyperref removes them after
    /// expanding what it can (hyperref.sty, `\HyPsd@CheckCatcodes`). Math goes with its delimiters.
    pub(super) fn pdf_string_text(&self, tokens: &[Token]) -> String {
        let mut out = String::new();
        let mut i = 0;
        while i < tokens.len() {
            let token = tokens[i];
            i += 1;
            match token.tok {
                Tok::Chr(c, Catcode::Letter | Catcode::Other | Catcode::Active) => out.push(c),
                Tok::Chr(_, Catcode::Space | Catcode::Eol) => out.push(' '),
                Tok::Chr(_, Catcode::Math) => {
                    while let Some(token) = tokens.get(i) {
                        i += 1;
                        if token.is_cat(Catcode::Math) {
                            break;
                        }
                    }
                }
                // A command that survived expansion, a parameter, a brace, a
                // sub- or superscript: none of them is a character.
                Tok::Cs(sym) => {
                    let scan = self.env.meaning(sym).prim().and_then(pdf_string_skip);
                    if let Some(scan) = scan {
                        skip_scanned(tokens, &mut i, scan);
                    }
                }
                Tok::Chr(..) | Tok::Param(_) => {}
            }
        }
        out
    }
}

/// The build's files in the overlay, taken out again when the build ends, however it does: another run would read
/// them as the project's.
#[derive(Default)]
struct BuildOverlay {
    placed: Vec<PathBuf>,
    /// What stood for such a file before the build (an edit of `--fix`).
    given: Vec<(PathBuf, String)>,
}

impl Drop for BuildOverlay {
    fn drop(&mut self) {
        self.placed.iter().for_each(|p| crate::project::overlay::remove(p));
        self.given.drain(..).for_each(|(at, text)| crate::project::overlay::set_written(&at, text));
    }
}

/// What the process spent so far, from `/proc/self/stat` (Linux): CPU seconds, page faults
/// and resident bytes. Reported per build run at `-v`.
#[derive(Default)]
struct RunStat {
    cpu: f64,
    faults: u64,
    resident: usize,
}

impl RunStat {
    fn now() -> Option<RunStat> {
        let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
        // Fields after the command name (which may hold spaces); state is field 3 of proc(5).
        let at = |i: usize| stat.rsplit_once(')')?.1.split_whitespace().nth(i - 3)?.parse::<u64>().ok();
        let (minor, major, user, system) = (at(10)?, at(12)?, at(14)?, at(15)?);
        // Clock ticks: USER_HZ is 100 on every Linux ABI.
        // Pages of 4 KiB, as on every Linux ABI satex is built for.
        let resident = at(24)? as usize * 4096;
        Some(RunStat { cpu: (user + system) as f64 / 100.0, faults: minor + major, resident })
    }

    fn since(&self, start: &RunStat) -> RunStat {
        RunStat { cpu: self.cpu - start.cpu, faults: self.faults.saturating_sub(start.faults), resident: self.resident }
    }
}

/// The checkpoints a run leaves on disk, written when the caller has said what it found.
pub struct Deferred<'a> {
    checkpoints: checkpoint::Checkpoints<'a>,
    path: PathBuf,
}

impl Deferred<'_> {
    /// Writes them ([`checkpoint::Checkpoints::to_disk`]).
    pub fn store(self) {
        self.checkpoints.to_disk(&self.path, super::Packing::Fast);
    }
}

/// The special characters of a makeindex style: what `\index` arguments are split by.
#[derive(Clone, Copy)]
struct IndexMarks {
    actual: char,
    quote: char,
    level: char,
    encap: char,
}

/// The place of option `key` in a BibTeX control entry, as `writer`, the text of the macro that writes it,
/// lists them: each `:`-separated part of its `options` names what it prints (`\blx@KEY`, `{blx@KEY}`).
fn control_place(writer: &[Token], it: &Interner, key: &str) -> Option<usize> {
    let mut text = String::new();
    for token in writer {
        match token.tok {
            Tok::Cs(sym) => text.extend([" ", it.name(sym), " "]),
            // a group's end ends a name: `{blx@debug}{1}`
            Tok::Chr(_, Catcode::Begin | Catcode::End) => text.push(' '),
            Tok::Chr(c, _) => text.push(c),
            Tok::Param(_) => {}
        }
    }
    let listed = text.split_once("options")?.1.split_once('{')?.1;
    let name = format!("blx@{key}");
    listed.split(':').position(|part| part.split(['\\', ' ']).any(|word| word == name))
}

impl IndexMarks {
    const GIND: Self = Self { actual: '=', quote: '!', level: '>', encap: '|' };
    const DEFAULT: Self = Self { actual: '@', quote: '"', level: '!', encap: '|' };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::machine::bare_config;

    /// A bug in the making of a `.bbl` costs what the file holds, never the findings of the whole document. Pins a name
    /// list the reader crashed on: `satex lint` ended without one finding.
    #[test]
    fn a_bug_in_a_tool_step_leaves_a_file_of_any_text() {
        let at = PathBuf::from("main.bbl");
        let (made, bug) = Machine::contained("making the bibliography", Some(at.clone()), || panic!("lost"));
        let (place, text) = made.expect("a file");
        assert!(place == at && text.is_some_and(|t| t.starts_with(crate::engine::tex::UNKNOWN_ANY)));
        let bug = bug.expect("a finding");
        assert!(bug.code == Code::InternalError && bug.message.contains("making the bibliography"), "{}", bug.message);
        let (made, bug) = Machine::contained("", None, || Some((at, None)));
        assert!(made.is_some() && bug.is_none());
    }

    /// The `.idx` of `doc` is written for `gind.ist`: `=` shows another text than the sort key, `!` quotes the next
    /// character and `>` opens a sublevel. Read with the default style, makeindex's `!` split an entry like
    /// `\verb*&!\x&` into levels and the `.ind` the run read back was garbage (a `&` outside any table).
    #[test]
    fn a_doc_index_entry_splits_by_the_gind_style() {
        let (keys, shown, format) =
            Machine::index_entry(r"environments>save=\ttfamily save|hdpindex{usage}", IndexMarks::GIND);
        assert_eq!(keys, ["environments", "save"]);
        assert_eq!(shown, ["environments", r"\ttfamily save"]);
        assert_eq!(format.as_deref(), Some("hdpindex{usage}"));
        let (keys, shown, _) = Machine::index_entry(r"x=\verb*&!\x&", IndexMarks::GIND);
        assert_eq!(
            (keys.as_slice(), shown.as_slice()),
            (["x".to_string()].as_slice(), [r"\verb*&\x&".to_string()].as_slice())
        );
    }

    /// Without `doc`, makeindex's default style holds: `@` shows another text, `"` quotes and `!` opens a sublevel.
    #[test]
    fn a_default_index_entry_splits_by_the_default_style() {
        let (keys, shown, format) = Machine::index_entry(r#"b@\emph{B}!c"!d"#, IndexMarks::DEFAULT);
        assert_eq!(keys, ["b", "c!d"]);
        assert_eq!(shown, [r"\emph{B}", "c!d"]);
        assert_eq!(format, None);
    }

    /// The places of a BibTeX control entry's options are read off `\blx@ctrl` as blx-bibtex.def writes it,
    /// and off one patched to list one more before them.
    #[test]
    fn a_control_entry_is_read_by_what_writes_it() {
        let written = r"\noexpand\iftoggle{blx@debug}{1}{0}:\noexpand\iftoggle{blx@useprefix}{1}{0}:%
\noexpand\iftoggle{blx@labeldateparts}{1}{0}:\noexpand\csuse{blx@sorting@\noexpand\blx@sorting}:%
\noexpand\blx@maxsortnames:\noexpand\blx@minsortnames";
        for (listed, shift) in [(written.to_string(), 0), (format!("0:{written}"), 1)] {
            let source = format!(
                "\\catcode123=1 \\catcode125=2 \\catcode64=11 \\def\\blx@bcfversion{{3.11}}\n\
                 \\edef\\blx@ctrl{{@Control\\string{{biblatex-control, options = \\string{{\\blx@bcfversion:%\n\
                 {listed}\\string}},\\string}}}}\n"
            );
            let run = Machine::analyze(&source, None, &bare_config());
            let sym = run.interner.lookup("blx@ctrl").expect("defined");
            let crate::engine::tex::Meaning::Macro(writer) = run.env.meaning(sym) else { panic!("a macro") };
            let place = |key| control_place(&writer.replacement_text, &run.interner, key);
            assert_eq!(place("useprefix"), Some(2 + shift));
            assert_eq!(place("labeldateparts"), Some(3 + shift));
            assert_eq!(place("maxsortnames"), Some(5 + shift));
            assert_eq!(place("minsortnames"), Some(6 + shift));
        }
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// Index entries, however their special characters fall, make an index or none.
    #[test]
    fn no_index_entry_is_too_broken() {
        const OWN: [&str; 9] = ["\\indexentry{", "}{", "!", "@", "|", "\"", "|(", "|)", "="];
        for text in crate::util::broken(&OWN, 14, 10_000) {
            for marks in [IndexMarks::DEFAULT, IndexMarks::GIND] {
                Machine::index_entry(&text, marks);
            }
        }
        let mut cfg = crate::Config::default();
        cfg.load.format = false;
        let mut analysis = crate::analyze("", None, &cfg);
        for text in crate::util::broken(&OWN, 14, 5000) {
            let written = format!("\\indexentry{{{text}}}{{1}}\n{text}\n\\indexentry{{a!{text}}}{{{text}}}\n");
            analysis.written = vec![("a.idx".into(), Some(written))];
            Machine::virtual_ind(&analysis, std::path::Path::new("a.tex"));
        }
    }
}

/// What a file lacks in a run of it.
struct Unmet {
    /// The names it runs that nothing defines.
    names: Vec<String>,
    /// The errors its own code raises.
    errors: Vec<String>,
    /// How many names the rest of the run lacks.
    around: usize,
}

impl Unmet {
    fn of(a: &Analysis, own: impl Fn(&Analysis) -> Option<FileId>) -> Self {
        let own = own(a);
        let sorted = |mut all: Vec<String>| {
            all.sort();
            all.dedup();
            all
        };
        let undefined = |mine: bool| {
            let lacking = a.facts.expansions.iter().filter(|e| e.meaning == MeaningKind::Undefined && e.cds.is_empty());
            let lacking = lacking.filter(|e| (Some(e.span.file) == own) == mine);
            sorted(lacking.map(|e| a.interner.name(e.name).to_string()).collect())
        };
        let raised = a.facts.raised.iter().filter(|r| r.certain && Some(r.span.file) == own);
        Unmet {
            names: undefined(true),
            errors: sorted(raised.map(|r| r.text.clone()).collect()),
            around: undefined(false).len(),
        }
    }

    /// Whether the run `after` that left this needs less than `before`: it defines a name that one lacked, or its file
    /// raises fewer errors. A name only no longer reached is not defined.
    fn meets(&self, before: &Unmet, after: &Analysis) -> bool {
        let (names, errors) = (self.names.len(), self.errors.len());
        names < before.names.len() && before.defined_in(after) > 0
            || names <= before.names.len() && errors < before.errors.len()
    }

    /// How many of the names the run `after` defines.
    fn defined_in(&self, after: &Analysis) -> usize {
        let defined =
            |n: &&String| after.interner.lookup(n).is_some_and(|s| !matches!(after.env.meaning(s), Meaning::Undefined));
        self.names.iter().filter(defined).count()
    }
}

/// What a file was read after ([`Machine::expecting`]).
pub struct Expected {
    /// The class or packages.
    pub files: Vec<String>,
    /// The classes that fit as well, this one among them.
    among: Vec<String>,
    /// How many names the file uses without defining them, and how many of them `files` define.
    names: usize,
    defined: usize,
}

impl Expected {
    fn message(&self) -> String {
        /// Classes named, the rest are counted.
        const NAMED: usize = 5;
        let files = self.files.join(", ");
        let why = match self.defined {
            0 => "without which this file raises an error".to_string(),
            n => format!("which defines {n} of the {} names this file uses without defining them", self.names),
        };
        let others: Vec<&str> = self.among.iter().filter(|c| !self.files.contains(c)).map(String::as_str).collect();
        let set = match others.len() {
            0 => String::new(),
            n if n <= NAMED => format!(" It may also be {}.", others.join(", ")),
            n => format!(" It may also be {} or one of {} more.", others[..NAMED].join(", "), n - NAMED),
        };
        format!(
            "read after {files}, {why}.{set} Set `load.expect: [{files}]` to say so, or `load.expect_detect: false`"
        )
    }
}
