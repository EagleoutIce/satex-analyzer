//! Everything a run holds, a line per fact. A fact of a new kind is a new field of a struct that is written whole or
//! taken apart without `..`, so two runs compared by [`rows`] are compared in it as well.

use std::fmt::Write;
use std::rc::Rc;

use serde::ser::{self, Serialize};

use crate::analysis::machine::Analysis;
use crate::engine::env::NodeId;
use crate::engine::tex::{Sym, codec};

/// What `analysis` says, names and paths in full. What tells only how it was made (caches used, times, sizes) stays out.
pub fn rows(analysis: &Analysis) -> Vec<String> {
    let files = analysis.files.iter().map(|f| Rc::from(f.path.as_str())).collect();
    let mode = codec::Mode::Hash { names: analysis.interner.names(), files, own: Vec::new(), seen: Vec::new() };
    codec::with(mode, || rows_in(analysis)).0
}

fn rows_in(analysis: &Analysis) -> Vec<String> {
    let mut out = Vec::new();
    #[rustfmt::skip]
    let Analysis {
        facts, files, main_file, literate, document_depth, entry, metadata, fonts, font_states, wild, catcodes, trace,
        typeset, limits, exhausted, stopped, written, origins, graph, calls, observed, env, preamble_cost,
        untyped, joined_slots: _,
        // The same for both: what the run was asked, and what it found around the document.
        interner: _, project: _, plugins: _, distribution: _, format: _, config: _, settings: _, kernel_sites: _,
        kernel: _,
        // How the run came to it.
        timings: _, lines: _, steps: _, step_epoch: _, load_steps: _, served_steps: _, started: _, caching: _, journal_size: _,
        held_tokens_left: _, loop_heads: _, peak_paths: _, peak_output_paths: _, forks: _, output_forks: _,
        call_memo: _, call_memo_carried: _, hot: _, memory_reported: _, package_caches: _, class_caches: _,
        cached_files: _, build_runs: _, build_pending: _, build_files: _, written_runs: _, run: _, since: _, stored: _,
        // The end state says it for the body, and this copy is made of the same bindings.
        preamble: _,
        // Answers made of the rest, on demand.
        probes: _, faults: _, sandboxes: _, context_probes: _, takes: _, role_sources: _, tagging: _, probed_roles: _,
        bib: _, defined: _, scope_rows: _, explained: _, said: _,
    } = analysis;
    let mut add = |name: &str, value: &dyn Fn(&mut Text) -> Result<(), Never>, parts: usize| {
        let mut text = Text { out: String::new(), parts, depth: 0 };
        let done = value(&mut text);
        debug_assert!(done.is_ok(), "{name}");
        for field in text.out.split(FIELD).filter(|f| parts < 2 || !f.is_empty()) {
            let (field, rest) = if parts < 2 { (name, field) } else { field.split_once(ITEM).unwrap_or((field, "")) };
            // Below, a line per name.
            if field == "touched" {
                continue;
            }
            let mut lines: Vec<String> =
                rest.split(ITEM).filter(|l| !l.is_empty()).map(|l| format!("{field}|{l}")).collect();
            if UNORDERED.contains(&field) {
                lines.sort();
            }
            out.extend(lines);
        }
    };
    macro_rules! whole {
        ($($name:ident)*) => { $(add(stringify!($name), &|t| $name.serialize(t), 1);)* };
    }
    add("facts", &|t| facts.serialize(t), 2);
    whole!(files main_file literate document_depth entry metadata fonts font_states wild catcodes trace typeset limits
        exhausted stopped written origins preamble_cost untyped);
    out.push(format!("steps|{}", analysis.tex_steps()));
    let list = |v: &dyn Fn(&mut Text) -> Result<(), Never>| {
        let mut text = Text { out: String::new(), parts: 0, depth: 0 };
        let _ = v(&mut text);
        text.out
    };
    // The order edges are added in depends on which kept effects were replayed.
    out.extend(graph.vertices.iter().enumerate().map(|(i, v)| {
        let id = NodeId(i as u32);
        let mut edges = graph.outgoing(id).to_vec();
        edges.sort_by_key(|(to, _)| to.0);
        let edges = list(&|t| (&edges, graph.maker(id)).serialize(t));
        format!("vertex|{i}|{}|{edges}", list(&|t| v.serialize(t)))
    }));
    let mut extents: Vec<String> =
        graph.extents().iter().map(|extent| format!("extent|{}", list(&|t| extent.serialize(t)))).collect();
    extents.sort();
    out.extend(extents);
    let name = |sym: Sym| analysis.interner.name(sym).to_string();
    for (what, graph) in [("calls", calls), ("observed", observed)] {
        let own = graph.own().filter(|(_, to)| !to.is_empty());
        out.extend(
            own.map(|(from, to)| format!("{what}|{}|{:?}", name(from), to.into_iter().map(name).collect::<Vec<_>>())),
        );
    }
    // Not what it read, which only `analysis::footprint` asks. A read that a later write for good makes moot
    // ([`crate::engine::env::Env::moot_reads`]) stays one where a recorded segment ends between them, and a kept call
    // notes each of its reads as one of the whole meaning ([`crate::engine::env::Env::replay_reads`]).
    for (file, crate::engine::env::Touched { reads: _, writes, kept }) in &analysis.facts.touched {
        let file = analysis.file_name(*file);
        for (what, names) in [("writes", writes), ("keeps", kept)] {
            out.extend(names.iter().map(|(sym, bits)| format!("touched|{file}|{what}|{}|{bits:b}", name(*sym))));
        }
    }
    let bound = env.slots.iter().enumerate().filter_map(|(i, b)| Some((name(Sym(i as u32)), b.as_ref()?)));
    let mut bound: Vec<String> = bound.map(|(name, b)| format!("end|{name}|{}", list(&|t| b.serialize(t)))).collect();
    bound.sort();
    out.extend(bound);
    out
}

/// Sets by hash, whose order says nothing.
const UNORDERED: &[&str] = &["paragraph_enders"];
/// Before a field's name of a struct written in parts, and before each item of a value written in lines.
const FIELD: char = '\u{1}';
const ITEM: char = '\u{2}';

/// A value written on one line: structs with their fields' names, maps in the order of their keys.
struct Text {
    out: String,
    /// How many levels are written in parts: 1 each item, 2 each field and its items.
    parts: usize,
    depth: usize,
}

#[derive(Debug)]
struct Never;
impl std::fmt::Display for Never {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a value refused to be written")
    }
}
impl std::error::Error for Never {}
impl ser::Error for Never {
    fn custom<T: std::fmt::Display>(_: T) -> Self {
        Never
    }
}

/// A list, struct or map under way. A map's entries wait to be sorted.
struct Open<'a> {
    text: &'a mut Text,
    close: char,
    items: Option<Vec<String>>,
    from: usize,
}

impl Text {
    fn open(&mut self, name: &str, open: char, close: char, map: bool) -> Result<Open<'_>, Never> {
        self.depth += 1;
        if self.depth > self.parts {
            self.out.push_str(name);
            self.out.push(open);
        }
        let from = self.out.len();
        Ok(Open { text: self, close, items: map.then(Vec::new), from })
    }
}

impl Open<'_> {
    fn item(&mut self, field: Option<&str>, value: &(impl Serialize + ?Sized)) -> Result<(), Never> {
        let (depth, parts) = (self.text.depth, self.text.parts);
        match (field, depth > parts) {
            (Some(field), true) => write!(self.text.out, "{field}:"),
            (None, true) => Ok(()),
            (Some(field), false) if parts > 1 && depth == 1 => write!(self.text.out, "{FIELD}{field}{ITEM}"),
            (Some(field), false) => write!(self.text.out, "{ITEM}{field}:"),
            (None, false) => write!(self.text.out, "{ITEM}"),
        }
        .map_err(|_| Never)?;
        value.serialize(&mut *self.text)?;
        if depth > parts {
            self.text.out.push(' ');
        }
        Ok(())
    }

    fn close(self) -> Result<(), Never> {
        if let Some(mut items) = self.items {
            items.sort();
            items.iter().for_each(|i| self.text.out.push_str(i));
        }
        if self.text.depth > self.text.parts {
            self.text.out.push(self.close);
        }
        self.text.depth -= 1;
        Ok(())
    }
}

macro_rules! open {
    ($($kind:ident $f:ident($($name:ident)?);)*) => {
        $(impl ser::$kind for Open<'_> {
            type Ok = ();
            type Error = Never;
            fn $f<T: Serialize + ?Sized>(&mut self, $($name: &'static str,)? value: &T) -> Result<(), Never> {
                self.item([$(Some($name),)? None][0], value)
            }
            fn end(self) -> Result<(), Never> {
                self.close()
            }
        })*
    };
}
open! {
    SerializeSeq serialize_element();
    SerializeTuple serialize_element();
    SerializeTupleStruct serialize_field();
    SerializeTupleVariant serialize_field();
    SerializeStruct serialize_field(name);
    SerializeStructVariant serialize_field(name);
}

impl ser::SerializeMap for Open<'_> {
    type Ok = ();
    type Error = Never;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Never> {
        if self.text.depth <= self.text.parts {
            self.text.out.push(ITEM);
        }
        // The key itself stands on one line, however deep.
        self.text.depth += self.text.parts;
        key.serialize(&mut *self.text)?;
        self.text.depth -= self.text.parts;
        self.text.out.push_str(" => ");
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Never> {
        self.text.depth += self.text.parts;
        value.serialize(&mut *self.text)?;
        self.text.depth -= self.text.parts;
        self.text.out.push(' ');
        let item = self.text.out.split_off(self.from);
        self.items.get_or_insert_default().push(item);
        Ok(())
    }
    fn end(self) -> Result<(), Never> {
        self.close()
    }
}

macro_rules! plain {
    ($($f:ident $t:ty),*) => {
        $(fn $f(self, v: $t) -> Result<(), Never> {
            write!(self.out, "{v:?}").map_err(|_| Never)
        })*
    };
}

impl<'a> ser::Serializer for &'a mut Text {
    type Ok = ();
    type Error = Never;
    type SerializeSeq = Open<'a>;
    type SerializeTuple = Open<'a>;
    type SerializeTupleStruct = Open<'a>;
    type SerializeTupleVariant = Open<'a>;
    type SerializeMap = Open<'a>;
    type SerializeStruct = Open<'a>;
    type SerializeStructVariant = Open<'a>;

    plain!(serialize_bool bool, serialize_i8 i8, serialize_i16 i16, serialize_i32 i32, serialize_i64 i64,
        serialize_u8 u8, serialize_u16 u16, serialize_u32 u32, serialize_u64 u64, serialize_f32 f32,
        serialize_f64 f64, serialize_char char, serialize_str &str, serialize_bytes &[u8],
        serialize_i128 i128, serialize_u128 u128);

    fn serialize_none(self) -> Result<(), Never> {
        self.serialize_unit()
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<(), Never> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), Never> {
        self.out.push('-');
        Ok(())
    }
    fn serialize_unit_struct(self, name: &'static str) -> Result<(), Never> {
        self.out.push_str(name);
        Ok(())
    }
    fn serialize_unit_variant(self, _: &'static str, _: u32, name: &'static str) -> Result<(), Never> {
        self.out.push_str(name);
        Ok(())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, value: &T) -> Result<(), Never> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        name: &'static str,
        value: &T,
    ) -> Result<(), Never> {
        self.out.push_str(name);
        self.out.push('(');
        value.serialize(&mut *self)?;
        self.out.push(')');
        Ok(())
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Open<'a>, Never> {
        self.open("", '[', ']', false)
    }
    fn serialize_tuple(self, _: usize) -> Result<Open<'a>, Never> {
        self.open("", '(', ')', false)
    }
    fn serialize_tuple_struct(self, name: &'static str, _: usize) -> Result<Open<'a>, Never> {
        self.open(name, '(', ')', false)
    }
    fn serialize_tuple_variant(self, _: &'static str, _: u32, name: &'static str, _: usize) -> Result<Open<'a>, Never> {
        self.open(name, '(', ')', false)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Open<'a>, Never> {
        self.open("", '{', '}', true)
    }
    fn serialize_struct(self, name: &'static str, _: usize) -> Result<Open<'a>, Never> {
        self.open(name, '{', '}', false)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        name: &'static str,
        _: usize,
    ) -> Result<Open<'a>, Never> {
        self.open(name, '{', '}', false)
    }
}
