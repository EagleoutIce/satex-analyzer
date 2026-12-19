/-
The model run on small inputs: reads the cases of `semantics/agreement.tsv`
(and generated ones in the same format) and prints `name<TAB>result`, which
tests/it/lean.rs compares with the Rust engine and with pdftex.
  lake env lean --run test/Agree.lean <file>...

`lex` and `run` use the abstract reader (`alineTok`, `read`). On known input
it computes what TeX does, or it stops. `args` evaluates the conditions of
the rule `MatchParams`, and checks that `scanParams` offers its result too.
-/
import Lean
import Satex
open Satex Satex.Abstract Satex.Soundness

/-! ## Text in and out -/

def codes (s : String) : List CharCode := s.toList.map Char.toNat
/-- A character as the cases print it: itself, or `<code>`. -/
def shown (c : CharCode) : String := if 32 < c ∧ c < 127 then (Char.ofNat c).toString else s!"<{c}>"
def text (cs : List CharCode) : String := String.ofList (cs.map Char.ofNat)
/-- `¶` in a case is a line end. The last line may go without. -/
def linesOf (s : String) : List (List CharCode) :=
  let lines := s.splitOn "¶"
  (if lines.getLast? == some "" then lines.dropLast else lines).map codes

def showTok : Token → String
  | .char c k => s!"{shown c}_{k.toNat}"
  | .cs (.name n) => "\\" ++ String.join ((Concrete.strCodes n).map shown)
  | .cs (.active c) => s!"{shown c}_13"
  | .noexp _ => "noexp"
  | .outParam n => s!"#{n}"

/-! ## INITEX -/

/-- § 232. -/
def initCat (c : CharCode) : Int :=
  if c = 0 then 9 else if c = 13 then 5 else if c = 32 then 10 else if c = 37 then 14 else if c = 92 then 0
  else if c = 127 then 15 else if (65 ≤ c ∧ c ≤ 90) ∨ (97 ≤ c ∧ c ≤ 122) then 11 else 12
def initLc (c : CharCode) : Int :=
  if 65 ≤ c ∧ c ≤ 90 then c + 32 else if 97 ≤ c ∧ c ≤ 122 then c else 0
def initUc (c : CharCode) : Int :=
  if 65 ≤ c ∧ c ≤ 90 then c else if 97 ≤ c ∧ c ≤ 122 then c - 32 else 0

/-- The primitives the cases use. One the model has no transfer for stops it. -/
def primitives : List (String × Cmd) := [
  ("relax", .relax), ("par", .mode "par"), (" ", .mode " "), ("begingroup", .beginGroup), ("endgroup", .endGroup),
  ("global", .pfx 4), ("long", .pfx 1), ("outer", .pfx 2), ("protected", .pfx 8),
  ("def", .defCmd false false), ("gdef", .defCmd true false), ("edef", .defCmd false true), ("xdef", .defCmd true true),
  ("let", .letCmd false), ("futurelet", .letCmd true),
  ("aftergroup", .aftergroup), ("afterassignment", .afterassignment), ("endinput", .endinput),
  ("count", .register .count), ("advance", .advance), ("countdef", .shorthandDef .count 0),
  ("catcode", .codeTable .cat), ("lccode", .codeTable .lc), ("uccode", .codeTable .uc),
  ("endlinechar", .intPar "endlinechar"), ("globaldefs", .intPar "globaldefs"), ("tolerance", .intPar "tolerance"),
  ("escapechar", .intPar "escapechar"), ("expandafter", .expandafter), ("noexpand", .noexpand), ("csname", .csname),
  ("endcsname", .endcsname), ("number", .convert .number), ("the", .the), ("numexpr", .expr .int),
  ("fi", .fiOrElse .fi), ("else", .fiOrElse .elseCode), ("or", .fiOrElse .orCode), ("unless", .unlessCmd),
  ("iftrue", .ifTest .iftrue), ("iffalse", .ifTest .iffalse), ("ifnum", .ifTest .num), ("ifx", .ifTest .ifx),
  ("ifodd", .ifTest .odd), ("ifcase", .ifTest .ifcase), ("if", .ifTest .charIf), ("ifcat", .ifTest .catIf),
  ("ifdefined", .ifTest .defined)]

/-- `\everyeof` puts it behind the last line: reading got to the end, and did not stop before. -/
def theEnd : Token := .cs (.name "end of the case")

def initial : AState where
  level _ := some 1
  eqtb
    | .meaning (.name n) => .meanings [.exact (match primitives.lookup n with | some c => .prim n c | none => .undefined)]
    | .meaning _ => .meanings [.exact .undefined]
    | .code .cat c => .ints [.exact (initCat c)]
    | .code .lc c => .ints [.exact (initLc c)]
    | .code .uc c => .ints [.exact (initUc c)]
    | .intPar "endlinechar" => .ints [.exact 13]
    | .intPar "escapechar" => .ints [.exact 92]
    | .intPar _ | .reg .count _ | .dimPar _ | .reg .dimen _ => .ints [.exact 0]
    | .toksPar "everyeof" => .toks [[.tok theEnd]]
    | .toksPar _ | .reg .toks _ => .toks [[]]
    | _ => .top

/-- The concrete state an exact abstract one stands for: what printing reads. -/
def concrete (a : AState) : State where
  vfs _ := none
  eqtb l := { val := match l, a.eqtb l with
    | .meaning _, .meanings [.exact m] => .meaning m
    | _, .ints [i] => .int i.lo
    | _, _ => .int 0 }

def start (a : AState) (text : String) : GState :=
  { a := { a with input := [.file (match Concrete.openFile (concrete a) "case" (linesOf text) with
    | .file f => f
    | _ => default)] } }

/-! ## lex: category codes and lines -/

/-- `126=13 endlinechar=-1`. -/
def setCodes (a : AState) (s : String) : AState :=
  (s.splitOn " ").foldl (init := a) fun a kv => match kv.splitOn "=" with
    | [k, v] => a.setAt (if k == "endlinechar" then .intPar k else .code .cat k.toNat!) (.ints [.exact v.toInt!]) (some 1)
    | _ => a

/-- The tokens up to the end, or `none` where the model stops. -/
partial def tokens (g : GState) (acc : List Token := []) : Option (List Token) :=
  match g.next with
  | some (t, g') => if t = theEnd then some acc.reverse else tokens g' (t :: acc)
  | none => none

def lex (cats line : String) : String :=
  match tokens (start (setCodes initial cats) line) with
  | some ts => " ".intercalate (ts.map showTok)
  | none => "stops"

/-! ## run: a program, then the values named -/

partial def run (g : GState) : Except String GState :=
  if (g.next).any (·.1 = theEnd) then .ok g
  else match read {} g with
    | some [g'] => run g'
    | some gs => .error s!"{gs.length} paths"
    | none => .error "stops"

def observed (a : AState) (what : String) : String :=
  let number (l : Loc) := match aint a l with | some n => toString n | none => "unknown"
  let index (pre : String) := ((what.dropPrefix? pre).bind (·.toString.toNat?))
  let value := match index "count", index "catcode", index "lccode", index "uccode" with
    | some n, _, _, _ => number (.reg .count n)
    | _, some n, _, _ => number (.code .cat n)
    | _, _, some n, _ => number (.code .lc n)
    | _, _, _, some n => number (.code .uc n)
    | _, _, _, _ =>
      if what ∈ ["endlinechar", "globaldefs", "tolerance"] then number (.intPar what)
      else match ameaningCs a (.name what) with
        | some m => text (Concrete.meaningText (concrete a) m)
        | none => "unknown"
  s!"{what}={value}"

def prelude : String := "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7 "

def program (what source : String) : String :=
  match run (start initial (prelude ++ source)) with
  | .ok g => "; ".intercalate ((what.splitOn " ").map (observed g.a))
  | .error e => e

/-! ## args: parameter text, body, input -/

instance (ts d : TokList) : Decidable (Concrete.firstDelim ts d) := by unfold Concrete.firstDelim; infer_instance
instance (l : Bool) (ts : TokList) : Decidable (Concrete.noParUnlessLong l ts) := by
  unfold Concrete.noParUnlessLong; infer_instance

/-- The only arguments and rest the rules of `MatchParams` allow. -/
partial def matchParams (long : Bool) : List ParamItem → TokList → Option (List TokList × TokList)
  | [], rest => some ([], rest)
  | .tok t :: ps, u :: rest => if t = u then matchParams long ps rest else none
  | .tok _ :: _, [] => none
  | .arg _ :: ps, rest =>
    let (delim, after) := Concrete.leadingToks ps
    let found : Option (TokList × TokList) :=
      if delim.isEmpty then match rest.dropWhile (· = Token.space) with
        | [] => none
        | t :: ts =>
          if t.isEgroup then none
          else if t.isBgroup then
            (List.range ts.length).findSome? fun k =>
              if Concrete.balanced (ts.take k) && (ts.drop k).head?.any Token.isEgroup
              then some (ts.take k, ts.drop (k + 1)) else none
          else some ([t], ts)
      else (List.range (rest.length + 1)).findSome? fun k =>
        if Concrete.firstDelim (rest.take k) delim ∧ delim.isPrefixOf (rest.drop k) = true
        then some (rest.take k, rest.drop (k + delim.length)) else none
    found.bind fun (arg, rest) =>
      if Concrete.noParUnlessLong long arg then
        (matchParams long after rest).map fun (args, r) =>
          ((if delim.isEmpty then arg else Concrete.stripBraces arg) :: args, r)
      else none

/-- Text in the middle of a line, under the category codes `prelude` leaves. -/
def toks (s : String) : TokList :=
  let a := setCodes initial "123=1 125=2 35=6 94=7 endlinechar=-1"
  ((tokens (start a ("x" ++ s ++ "\\relax"))).getD []).tail.dropLast

def paramText : TokList → List ParamItem
  | .char c .param :: .char d .other :: ts => if 49 ≤ d ∧ d ≤ 57 then .arg c :: paramText ts else .tok (.char c .param) :: paramText ts
  | t :: ts => .tok t :: paramText ts
  | [] => []

def bodyText : TokList → TokList
  | .char _ .param :: .char d .other :: ts => .outParam (d - 48) :: bodyText ts
  | t :: ts => t :: bodyText ts
  | [] => []

/-- Whether an abstract argument holds the text: the text itself, or a hole of its classes. -/
def holds (arg : TokList) : AText → Bool
  | [.hole h] => h.cls.c || arg.all fun t => h.cls.has (kindOf t)
  | x => alit x == some arg

def arguments (pre params body input : String) : String :=
  let long := pre == "\\long"
  let stop : Token := .cs (.name "stop")
  let p := toks params
  -- `#{` (§ 476): the brace delimits, and comes back after the body.
  let brace := p.getLast? matches some (.char _ .param)
  let open_ : TokList := if brace then [.char 123 .bgroup] else []
  let ps := paramText (if brace then p.dropLast else p) ++ open_.map .tok
  let given := toks input ++ [stop]
  match matchParams long ps given with
  | none => "r=undefined; s=undefined"
  | some (args, rest) =>
    let s := concrete (setCodes initial "123=1 125=2 35=6")
    let macroOf (b : TokList) := text (Concrete.meaningText s (.call { body := b }))
    let tail := open_ ++ rest
    let after := if stop ∈ tail then macroOf (.char 46 .other :: tail.takeWhile (· ≠ stop)) else "undefined"
    let offered := (scanParams ps (AText.ofList given)).any fun (as, r) =>
      alit r == some rest && as.length == args.length && (args.zip as).all fun (c, x) => holds c x
    let note := if offered then "" else "; scanParams misses it"
    s!"r={macroOf (Concrete.subst args (bodyText (toks body)))}; s={after}{note}"

/-! ## The abstract half -/

def itv (lo hi : String) : Itv := ⟨lo.toInt!, hi.toInt!⟩
def showItv (i : Itv) : String := s!"{i.lo}..{i.hi}"
def parseItv (s : String) : Itv := match s.splitOn ".." with | [a, b] => itv a b | _ => .exact s.toInt!
def parseItvs (s : String) : List Itv := (s.splitOn ",").map parseItv
instance (a b : Itv) : Decidable (Itv.le a b) := by unfold Itv.le; infer_instance
def rel (s : String) : Itv.Rel := if s == "<" then .lt else if s == ">" then .gt else .eq

def showVal : AVal → String
  | .ints ms => ",".intercalate (ms.map showItv)
  | .top => "top"
  | _ => "other"

/-- With and without the limits it once took. -/
def widen : AVal → AVal → AVal := by first | exact AVal.widen | exact AVal.widen {}

def num (op a b : String) : String :=
  let x (_ : Unit) := parseItv a
  match op.splitOn " " with
  | ["join"] => showItv ((x ()).join (parseItv b))
  | ["widen"] => showItv ((x ()).widen (parseItv b))
  | ["le"] => toString (decide (Itv.le (x ()) (parseItv b)))
  | ["full"] => showItv (.full (a == "dimen"))
  | ["compare", r] => toString (((x ()).compare (rel r) (parseItv b)).map toString |>.getD "undecided")
  | ["narrow", r, h] => (((x ()).narrow (rel r) b.toInt! (h == "true")).map showItv).getD "empty"
  | ["set-join"] => showVal (AVal.join {} (.ints (parseItvs a)) (.ints (parseItvs b)))
  | ["set-widen"] => showVal (widen (.ints (parseItvs a)) (.ints (parseItvs b)))
  | ["glue-join"] => match parseItvs a, parseItvs b with
    | [a, b, c, d, e], [a', b', c', d', e'] =>
      let g := GlueHull.join ⟨a, b, c, d, e⟩ ⟨a', b', c', d', e'⟩
      showVal (.ints [g.width, g.stretch, g.stretchOrder, g.shrink, g.shrinkOrder])
    | _, _ => "bad case"
  | _ => "bad case"

/-- A class by the letters `TextClass::spell` uses. -/
def parseClass (s : String) : TClass :=
  let h (c : Char) := s.toList.contains c
  .norm { d := h 'd', s := h 's', l := h 'l', o := h 'o', sp := h '_', b := h 'b', c := h 'c', hex := h 'h' }
def showClass (k : TClass) : String :=
  String.ofList ([(k.d, 'd'), (k.s, 's'), (k.l, 'l'), (k.o, 'o'), (k.sp, '_'), (k.b, 'b'), (k.c, 'c'), (k.hex, 'h')].filterMap
    fun (on, c) => if on then some c else none)

def cls (op a b : String) : String :=
  match op with
  | "union" => showClass ((parseClass a).union (parseClass b))
  | "le" => toString ((parseClass a).le (parseClass b))
  | "of" =>
    let t := Token.char a.toNat! (Cat.ofCode b.toNat!)
    let k := kindOf t
    let one : TClass := { d := k == .digit, s := k == .sign, l := k == .letter, o := k == .other, sp := k == .space, b := k == .brace, c := k == .cs }
    showClass { one with hex := (k == .letter || k == .other) && isHexCode a.toNat! }
  | _ => "bad case"

open Lean Elab Term Meta in
/-- The constructors of an inductive that take nothing, by name: a new one is there by itself. -/
elab "constants% " id:ident : term => do
  let n ← realizeGlobalConstNoOverload id
  let some (.inductInfo i) := (← getEnv).find? n | throwError "{n} is no inductive type"
  let pairs ← i.ctors.filterM (fun c => return (← getConstInfoCtor c).numFields == 0)
  let items ← pairs.mapM fun c => mkAppM ``Prod.mk #[mkStrLit c.getString!, mkConst c]
  mkListLit (← mkAppM ``Prod #[mkConst ``String, mkConst n]) items

def types : List (String × Ty) :=
  let of {α : Type} (pre : String) (f : α → Ty) (l : List (String × α)) := l.map fun (n, k) => (s!"{pre}:{n}", f k)
  constants% Ty ++ of "reg" .reg (constants% RegK) ++ of "named" .named (constants% RegK) ++
    of "key" .key (constants% KeyK) ++ of "file" .file (constants% FileK) ++ of "var" .var (constants% VarK)

def ty (op a b : String) : String :=
  match types.lookup a, types.lookup b with
  | some x, some y => match op with
    | "join" => ((types.find? (·.2 == x.join y)).map (·.1)).getD "unnamed"
    | "le" => toString (x.le y)
    | _ => "bad case"
  | none, _ => s!"no type {a}"
  | _, none => s!"no type {b}"

def limits : String :=
  let l : Limits := {}
  s!"meaning_set={l.meaningSet} value_set={l.valueSet} interval_set={l.intervalSet} meaning_splits={l.meaningSplits} " ++
    s!"choices={l.choices} widen_after={l.widenAfter} call_summary_after={l.callSummaryAfter}"

def answer : List String → String
  | ["lex", _, _, cats, line] => lex cats line
  | ["run", _, _, what, source] => program what source
  | ["args", _, _, pre, params, body, input] => arguments pre params body input
  | ["num", _, _, op, a, b] => num op a b
  | ["class", _, _, op, a, b] => cls op a b
  | ["ty", _, _, op, a, b] => ty op a b
  | ["limits", _, _] => limits
  | _ => "bad case"

def main (files : List String) : IO Unit := do
  for file in files do
    for line in ← IO.FS.lines file do
      if line.isEmpty || line.startsWith "#" then continue
      let cols := line.splitOn "\t"
      IO.println s!"{cols.getD 1 ""}\t{answer cols}"
