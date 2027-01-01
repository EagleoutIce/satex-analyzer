-- The LuaTeX globals over the libraries satex implements (lua_run.rs).
-- A function LuaTeX has and satex does not implement fails the run when
-- it is called; a value satex does not know is the unknown value `marker`,
-- which the patched VM does not let a test, comparison, key, conversion or
-- `type` see; a field LuaTeX does not have is nil.
local libs = ...
local satex = libs.satex
local marker, unknown, failed, tainted = satex.marker, satex.unknown, satex.failed, satex.tainted
local find = string.find
local rawpcall, rawxpcall, rawload, error, type, select = pcall, xpcall, load, error, type, select
local setmetatable, ipairs, pairs = setmetatable, ipairs, pairs
local pack, unpack = table.pack, table.unpack

-- An unknown function: calling it fails the run.
local function unknown_function() unknown() end

-- What LuaTeX has (luatex_fields.txt): `globals[name]` and
-- `fields[library][name]` are the type of the value.
-- `engine_numbers[f]` is the table function `f` returns, number to name.
local globals, fields, engine_numbers = {}, {}, {}
for line in satex.fields:gmatch("[^\r\n]+") do
  local kind, a, b, c = line:match("^([GFT]) (%S+) (%S+) ?(%S*)$")
  if kind == "G" then globals[a] = b
  elseif kind == "F" then fields[a] = fields[a] or {} fields[a][b] = c
  elseif kind == "T" then engine_numbers[a] = engine_numbers[a] or {} engine_numbers[a][tonumber(b)] = c end
end
-- A fresh copy of `engine_numbers[f]`, and its inverse.
local function listed(f) local t = {} for k, v in pairs(engine_numbers[f]) do t[k] = v end return t end
local function inverse(f) local t = {} for k, v in pairs(engine_numbers[f]) do t[v] = k end return t end

-- The value LuaTeX has and satex does not: a function that fails the run
-- when called, anything else the unknown value.
local function lacking(ty)
  if ty == "function" then return unknown_function end
  if ty ~= nil then return marker end
end

-- `t` with the fields LuaTeX's `library` has and `t` lacks; without a
-- library, every field it lacks is a function satex does not implement. Of a table no field is listed of, none is known.
local function partly(t, library)
  local known = fields[library]
  return setmetatable(t or {}, { __index = function(_, k)
    if library == nil then return unknown_function end
    if not known then return marker end
    return lacking(known[k])
  end })
end

-- An unknown is not an error Lua may catch.
local function is_unknown(e)
  return failed() or (rawequal(type(e), "string") and find(e, "satex: unknown", 1, true))
end
local function check(ok, ...)
  if not ok and is_unknown((...)) then error((...), 0) end
  return ok, ...
end
pcall = function(f, ...) return check(rawpcall(f, ...)) end
xpcall = function(f, handler, ...)
  return check(rawxpcall(f, function(e)
    if is_unknown(e) then return e end
    return handler(e)
  end, ...))
end
local resume = coroutine.resume
coroutine.resume = function(co, ...) return check(resume(co, ...)) end
-- LuaTeX's Lua keeps these from 5.1 and 5.2.
-- The text of each chunk loaded from a string: what a dumped format keeps of `lua.bytecode`.
local sources = setmetatable({}, { __mode = "k" })
local function textload(chunk, ...)
  local f, e = rawload(chunk, ...)
  if f and type(chunk) == "string" then sources[f] = chunk end
  return f, e
end
_G.unpack = table.unpack
math.pow = function(x, y) return x ^ y end
math.log10 = function(x) return math.log(x, 10) end
local random, seed, lost = math.random, math.randomseed, false
math.random = function(...) satex.random() if lost then return marker end return random(...) end
-- What follows an unknown seed is unknown.
math.randomseed = function(x) lost = not rawpcall(type, x) if not lost then seed(x) end end
math.ldexp = function(m, e) return m * 2.0 ^ e end
-- Lua checks no bytecode, so none is run: what stands for a dump holds the text of its function.
local DUMP = "\27satex\n"
string.dump = function(f) return sources[f] and DUMP .. sources[f] or satex_unknown_text end
load = function(chunk, name, mode, ...)
  if type(chunk) == "string" and string.byte(chunk) == 27 and (mode == nil or find(mode, "b", 1, true)) then
    if string.sub(chunk, 1, #DUMP) ~= DUMP then unknown() end
    chunk = string.sub(chunk, #DUMP + 1)
  end
  return textload(chunk, name, "t", ...)
end
_G.loadstring = satex.jit and function(...) return load(...) end or load
-- The terminal is not the document.
print = function() end
collectgarbage = function(opt) if opt == "count" then return marker end return 0 end

local function within(file, f, ...)
  satex.enter_file(file)
  local r = pack(rawpcall(f, ...))
  satex.leave_file(r[1])
  if not r[1] then error(r[2], 0) end
  return unpack(r, 2, r.n)
end
loadfile = function(name) return (satex.loadfile(name)) end
dofile = function(name)
  local f, _, file = satex.loadfile(name)
  return within(file, f)
end

-- LuaHBTeX holds its HarfBuzz as a loaded module, LuaTeX has none.
local harfbuzz = { luaharfbuzz = true, luaharfbuzzsubset = true }
-- Lua manual § 6.3, with satex's resolver as the file searcher.
package = { loaded = {}, preload = {}, path = "", cpath = "", config = "/\n;\n?\n!\n-\n",
  searchpath = function() unknown() end, loadlib = function() unknown() end }
package.searchers = {
  function(name)
    local f = package.preload[name]
    if f then return f, ":preload:" end
    return "\n\tno field package.preload['" .. name .. "']"
  end,
  function(name)
    if harfbuzz[name] then return "\n\tno module '" .. name .. "'" end
    local f, path, file = satex.searcher(name)
    -- not found: `f` says so
    if not path then return f end
    return function(...) return within(file, f, ...) end, path
  end,
}
setmetatable(package.loaded, { __index = function(_, name) if harfbuzz[name] then return _G[name] end end })
local take_loader
function require(name)
  local loaded = package.loaded
  if loaded[name] ~= nil then return loaded[name] end
  local why = ""
  for _, searcher in ipairs(package.searchers) do
    local loader, data = searcher(name)
    if type(loader) == "string" then why = why .. loader end
    if type(loader) == "function" then
      local ok, r = rawpcall(loader, name, data)
      -- LuaTeX loads the module satex could not run to its end.
      if not ok and is_unknown(r) then loaded[name] = marker end
      if not ok then error(r, 0) end
      if r ~= nil then loaded[name] = r elseif loaded[name] == nil then loaded[name] = true end
      take_loader()
      return loaded[name]
    end
  end
  error("module '" .. name .. "' not found:" .. why, 2)
end
package.loaders = package.searchers
-- Lua 5.1 manual § 5.3, which LuaTeX's Lua 5.3 keeps.
local getmetatable, rawget, rawset = getmetatable, rawget, rawset
local getinfo, setupvalue, globals_table = satex.debug.getinfo, satex.debug.setupvalue, _G
package.seeall = function(m)
  local meta = getmetatable(m) or {}
  meta.__index = globals_table
  setmetatable(m, meta)
end
function module(name, ...)
  local m = package.loaded[name]
  if type(m) ~= "table" then
    m = globals_table
    for part in name:gmatch("[^.]+") do
      local inner = rawget(m, part)
      if inner == nil then inner = {} rawset(m, part, inner) end
      if type(inner) ~= "table" then error("name conflict for module '" .. name .. "'", 2) end
      m = inner
    end
    package.loaded[name] = m
  end
  if m._NAME == nil then m._M, m._NAME, m._PACKAGE = m, name, name:match("^(.*%.)[^.]*$") or "" end
  setupvalue(getinfo(2, "f").func, 1, m)
  for _, option in ipairs { ... } do option(m) end
end

-- LuaTeX manual, "The token library".
local tok = libs.token
tok.is_token = satex.is_token
tok.type = function(t) if satex.is_token(t) then return "token" end end
local commands = satex.commands
tok.command_id = function(name) return commands[name] end
tok.biggest_char = function() return 0x10FFFF end
for _, f in ipairs { "command", "cmdname", "csname", "active", "expandable", "protected", "mode", "index", "id", "tok" } do
  local name = f == "command" and "get_command" or "get_" .. f
  tok[name] = function(t) return t[f] end
end
token = partly(tok, "token")

-- LuaTeX manual, "The tex library".
local function registers(kind)
  return setmetatable({}, {
    __index = function(_, k) return satex.register_get(kind, k) end,
    __newindex = function(_, k, v) satex.register_set(kind, false, k, v) end,
  })
end
local function setter(kind)
  return function(...)
    if select("#", ...) >= 3 then
      local prefix, k, v = ...
      return satex.register_set(kind, prefix == "global", k, v)
    end
    local k, v = ...
    return satex.register_set(kind, false, k, v)
  end
end
local t = libs.tex
t.count, t.dimen, t.attribute = registers("count"), registers("dimen"), registers("attribute")
t.getattribute, t.setattribute = function(k) return satex.register_get("attribute", k) end, setter("attribute")
t.getcount = function(k) return satex.register_get("count", k) end
t.getdimen = function(k) return satex.register_get("dimen", k) end
t.setcount, t.setdimen, t.settoks = setter("count"), setter("dimen"), setter("toks")
t.hashtokens = function() return partly() end
-- A box of TeX's, nil if void: each call gives another object, as LuaTeX's does. What the node holds, and whether two
-- of them are one node, is unknown; a change to it changes TeX's list.
local held = { __index = function() return marker end, __newindex = unknown, __eq = unknown, __tostring = unknown,
  __name = "luatex.node" }
t.getbox = function(k) if not satex.void(k) then return satex.userdata(held) end end
t.box = setmetatable({}, { __index = function(_, k) return t.getbox(k) end, __newindex = unknown })
-- LuaTeX 1.24: lets a format use the obsolete math primitives; satex never refuses them.
t.permitmathobsolete = function() end
-- `tex.round` and `tex.scale`: halves go up, -2.5 gives -2.
t.round = function(x)
  if type(x) ~= "number" then unknown() end
  return math.floor(x + 0.5)
end
t.scale = function(v, f)
  if type(v) ~= "number" or type(f) ~= "number" then unknown() end
  return t.round(v * f)
end
t.getmodevalues = function() return listed("tex.getmodevalues") end
-- LuaTeX manual, "Nesting": of the semantic nest, satex knows the mode of its top. An inner mode is negative.
local modes = inverse("tex.getmodevalues")
local top = setmetatable({}, {
  __index = function(_, k)
    if k ~= "mode" then return marker end
    local name, inner = satex.mode()
    local n = modes[name]
    if not n then return marker end
    return inner and -n or n
  end,
  __newindex = function() unknown() end,
})
-- `ptr`, whose number is unknown, names the top. A sum with it is an unknown number.
local function sum() return satex_unknown_whole end
local ptr = setmetatable({}, { __add = sum, __sub = sum, __unm = sum, __eq = unknown, __lt = unknown, __le = unknown,
  __concat = function() return satex_unknown_text end, __tostring = unknown, __index = unknown })
t.nest = setmetatable({}, {
  __index = function(_, k)
    if k == "ptr" then return ptr end
    if k == "top" or rawequal(k, ptr) then return top end
    return marker
  end,
  __newindex = function() unknown() end,
  __len = function() unknown() end,
})
-- `tex.get` reads what the field of that name does, `tex.set` writes it.
t.get = function(k, whole) if whole ~= nil then return marker end return satex.tex_index(k) end
t.set = function(...)
  if select("#", ...) ~= 2 or not satex.parameter_set(...) then unknown() end
end
t.forcehmode = function(indented) satex.forcehmode(indented == true) end
t.runtoks = function(f)
  if type(f) ~= "function" then unknown() end
  satex.capture(true)
  local r = pack(rawpcall(f))
  satex.capture(false)
  if not r[1] then error(r[2], 0) end
end
tex = setmetatable(t, {
  __index = function(_, k)
    if fields.tex[k] == "function" then return unknown_function end
    return satex.tex_index(k)
  end,
  __newindex = function(self, k, v) if not satex.parameter_set(k, v) then rawset(self, k, v) end end,
})

texio = partly({ write = function() end, write_nl = function() end }, "texio")
lua = partly({ get_functions_table = function() return satex.functions end,
  newtable = function() return {} end, bytecode = {}, name = {},
  version = satex.jit and "Lua 5.1" or "Lua 5.3" }, "lua")
lua.setbytecode, lua.getbytecode = function(n, f) lua.bytecode[n] = f end, function(n) return lua.bytecode[n] end
font = partly({
  id = libs.font.id,
  current = function(...)
    if select("#", ...) > 0 then unknown() end
    return satex.current_font()
  end,
  define = function() return satex.new_font() end,
}, "font")
-- `kpse.new`: another program's search, which finds what satex does not know.
kpse = partly({ find_file = libs.kpse.find_file, var_value = libs.kpse.var_value, new = function() return marker end }, "kpse")
-- The folders the run made.
local made = {}
local function plain(file) return (string.gsub(string.gsub(file, "/+", "/"), "^%./", "")) end
local function in_made(file) return made[string.match(plain(file), "^(.*)/[^/]*$")] end
local function attributes(file, field)
  if type(file) ~= "string" or not made[plain(file)] then return libs.lfs.attributes(file, field) end
  if field == nil then return { mode = "directory", size = marker, modification = marker } end
  return field == "mode" and "directory" or marker
end
local function file_mode(file) return attributes(file, "mode") end
lfs = partly({
  attributes = attributes,
  isfile = function(p) return file_mode(p) == "file" end,
  isdir = function(p) return file_mode(p) == "directory" end,
}, "lfs")
local backend = { getcreationdate = libs.pdf.getcreationdate }
-- LuaTeX manual, "The PDF backend": these texts have no interaction with TeX's token lists of the same names.
for _, name in ipairs { "catalog", "info", "names", "trailer", "pageattributes", "pageresources", "pagesattributes" } do
  local text
  backend["set" .. name] = function(s) text = s end
  backend["get" .. name] = function() return text end
end
pdf = partly(backend, "pdf")
md5 = partly({ sum = libs.md5.sum }, "md5")
unicode = { utf8 = partly({ char = utf8.char }), ascii = partly(), latin1 = partly(), grapheme = partly() }
-- Status values LuaTeX has are unknown; its functions fail.
status = setmetatable({}, { __index = function(_, k)
  local f = libs.status[k]
  if f then return f() end
  local nth = ({ banner = 1, luatex_version = 2, luatex_revision = 3, development_id = 4 })[k]
  if nth then return (select(nth, satex.release())) end
  return lacking(fields.status[k])
end })
-- `status.list`: every value at once.
libs.status.list = function()
  return function()
    local all = {}
    for k, ty in pairs(fields.status) do if ty ~= "function" then all[k] = status[k] end end
    return all
  end
end

-- LuaTeX manual, "Callbacks": registering one whose effect satex does not
-- read is harmless; any other makes what follows unknown.
local harmless = {}
for _, n in ipairs {
  "pre_dump", "start_run", "stop_run", "wrapup_run", "start_page_number", "stop_page_number",
  "show_error_hook", "show_error_message", "show_lua_error_hook", "show_warning_message",
  "finish_pdffile", "finish_pdfpage", "start_file", "stop_file", "call_edit", "finish_synctex",
  "input_level_string", "page_order_index",
} do harmless[n] = true end
-- Those that see lists TeX has read: nothing of the input or the fonts depends on them, but what they do on the way
-- (`satex.typesets`).
local typesets = {}
for _, n in ipairs {
  "append_to_vlist_filter", "build_page_insert", "buildpage_filter", "contribute_filter", "finish_pdffile", "hpack_filter",
  "hpack_quality", "hyphenate", "insert_local_par", "kerning", "ligaturing", "linebreak_filter", "mlist_to_hlist",
  "new_graf", "post_linebreak_filter", "pre_linebreak_filter", "pre_output_filter", "process_rule", "vpack_filter",
  "vpack_quality",
} do typesets[n] = true end
local registered, numbers = {}, inverse("callback.register")
callback = partly({
  register = function(name, f)
    local number = numbers[name]
    if not number then return nil, "No such callback exists." end
    -- Before anything that ends the run: `find` tells of it.
    registered[name] = marker
    local ty = type(f)
    if ty ~= "function" and f then unknown() end
    registered[name] = f
    if ty == "function" then satex.note("callback", name) end
    if typesets[name] then
      if ty == "function" then satex.typesets(f) end
      return number
    end
    -- Whether `f` names the job as satex's `\jobname` does, as lualatexquotejobname.lua's quotes do.
    local names = name == "process_jobname" and ty == "function" and libs.callback.names_job(f)
    if name == "process_input_buffer" or name == "define_font" then
      if f then satex.unheard(name) end
    elseif not harmless[name] and not names then
      unknown()
    end
    return number
  end,
  find = function(name) return registered[name] end,
}, "callback")

lpeg = libs.lpeg

-- What Lua hands to a program or does to a file is noted, and its result unknown.
local function runs(name) return function(command) satex.program(name, command) return marker end end
-- What is not there is neither moved nor removed.
local function changes(name)
  return function(file, to)
    if (name == "os.rename" or name == "os.remove") and file_mode(file) == nil then
      return nil, file .. ": No such file or directory", 2
    end
    satex.file(name, file)
    if to ~= nil then satex.file(name, to) end
    return marker
  end
end
-- A file opened for writing: what it holds is unknown to a later read.
local function written(name, mode)
  if not (satex.file("io.open", name) or in_made(name)) or find(mode, "+", 1, true) then return marker end
  local f = {}
  function f:write() return self end
  function f:flush() return self end
  function f:setvbuf() return true end
  function f:close() return true end
  f.read, f.lines, f.seek = unknown_function, unknown_function, unknown_function
  return f
end
package.loadlib = runs("package.loadlib")

-- `io`, reading only files the resolver finds.
local file_of = satex.file_of
io = partly({
  open = function(name, mode)
    mode = mode or "r"
    if type(mode) == "string" and find(mode, "[wa+]") then return written(name, mode) end
    if mode ~= "r" and mode ~= "rb" then unknown() end
    local data, err = satex.read_file(name)
    if not data then return nil, err, 2 end
    return file_of(data)
  end,
  lines = function(name, ...)
    if name == nil then unknown() end
    local data, err = satex.read_file(name)
    if not data then error(err, 2) end
    return file_of(data):lines(...)
  end,
  popen = runs("io.popen"),
  output = function(name) if type(name) == "string" then return written(name, "w") end unknown() end,
}, "io")

-- LuaTeX's additions to `string` (its lstrlibext.c).
do
  local sub, byte, char, len = string.sub, string.byte, string.char, string.len
  -- `step(s, i)`: what an iterator gives at byte `i`, then where it goes on.
  local function walking(step)
    return function(s)
      local i = 1
      return function()
        if i > len(s) then return nil end
        local a, b, n = step(s, i)
        i = i + n
        return a, b
      end
    end
  end
  -- What only makes values of its arguments, with the number of values it gives, -1 if that differs.
  for name, n in pairs { byte = -1, char = 1, find = -1, format = 1, gsub = 2, len = 1, lower = 1, match = -1, rep = 1,
    reverse = 1, sub = 1, upper = 1 } do
    string[name] = satex.pure(string[name], n)
  end
  -- `;` parts the paths of a list on Windows, elsewhere `:`: how ConTeXt's libraries tell the systems apart.
  string.find = satex.pure(find, -1, function(_, what, _, plain)
    if what ~= ";" or not plain then unknown() end
    if os.type == "windows" then return satex_unknown_natural end
  end)
  for name, f in pairs(math) do
    if type(f) == "function" and name ~= "random" and name ~= "randomseed" and satex.debug.getinfo(f, "S").what == "C" then
      math[name] = satex.pure(f, name == "modf" and 2 or 1)
    end
  end
  tonumber = satex.pure(tonumber, 1)
  string.bytes = walking(function(s, i) return byte(s, i), nil, 1 end)
  string.characters = walking(function(s, i) return sub(s, i, i), nil, 1 end)
  string.bytepairs = walking(function(s, i) return byte(s, i), byte(s, i + 1), 2 end)
  string.characterpairs = walking(function(s, i) return sub(s, i, i), sub(s, i + 1, i + 1), 2 end)
  string.bytetable = function(s) local t = {} for b in string.bytes(s) do t[#t + 1] = b end return t end
  -- Text that is no UTF-8 is counted and cut in ways of its own.
  local codepoint, count, offset = utf8.codepoint, utf8.len, utf8.offset
  local function whole(s) return count(s) or unknown() end
  string.utflength = whole
  string.utfvalue = function(s) return codepoint(s, 1, whole(s) and -1) end
  string.utfcharacter = function(...) return utf8.char(...) end
  local function values(s, i) return codepoint(s, i), nil, (offset(s, 2, i) or len(s) + 1) - i end
  local utfvalues = walking(values)
  local utfcharacters = walking(function(s, i) local _, _, n = values(s, i) return sub(s, i, i + n - 1), nil, n end)
  string.utfvalues = function(s) return whole(s) and utfvalues(s) end
  string.utfcharacters = function(s) return whole(s) and utfcharacters(s) end
  -- `s` cut at each `sep`, a space as the default; behind a `+` at each run of it.
  string.explode = function(s, sep)
    sep = sep or " +"
    local at, runs, t, from = sub(sep, 1, 1), sub(sep, 2, 2) == "+", {}, 1
    if s == "" then return { "" } end
    if at == "" then for c in string.characters(s) do t[#t + 1] = c end return t end
    for i = 1, len(s) + 1 do
      if i > len(s) or sub(s, i, i) == at then
        if not runs or i > from then t[#t + 1] = sub(s, from, i - 1) end
        from = i + 1
      end
    end
    return t
  end
end
-- LuaTeX's string reading library (big-endian numbers at a position).
sio = partly({}, "sio")
for n = 1, 4 do
  sio["readinteger" .. n] = function(s, at) return (string.unpack(">i" .. n, s, at)) end
  sio["readcardinal" .. n] = function(s, at) return (string.unpack(">I" .. n, s, at)) end
end

-- LuaTeX manual, "The node library": node types and whatsit subtypes are
-- the engine's numbers (luatex-fields.txt); nodes themselves are unknown.
local node_types, whatsits = inverse("node.types"), inverse("node.whatsits")
-- The one properties table, keyed by nodes: which of them are one node is
-- unknown, and so is walking it.
local properties = setmetatable({}, { __pairs = function() unknown() end,
  __index = function(_, n) if type(n) == "userdata" then return marker end end })
node = partly({
  id = function(name) return node_types[name] or unknown() end,
  subtype = function(name) return whatsits[name] or unknown() end,
  types = function() return listed("node.types") end,
  whatsits = function() return listed("node.whatsits") end,
  subtypes = function(kind)
    local f = "node.subtypes." .. kind
    if not engine_numbers[f] then f = "node.subtypes." .. (engine_numbers["node.types"][kind] or "") end
    if not engine_numbers[f] then unknown() end
    return listed(f)
  end,
  get_properties_table = function() return properties end,
  direct = partly({ get_properties_table = function() return properties end }),
}, "node")
-- A node the program made itself, which no list of TeX's holds: what is done to it changes nothing of TeX, and what it
-- holds is unknown. Every function that gives or takes one of TeX's nodes is unknown.
local own = { __index = function() return marker end, __newindex = function() end, __name = "luatex.node" }
local whatsit = { __index = own.__index, __newindex = own.__newindex, __name = own.__name }
local function a_node(kind)
  return satex.userdata((kind == "whatsit" or kind == node_types.whatsit) and whatsit or own)
end
local function on_own(n)
  local of = type(n) == "userdata" and getmetatable(n)
  if of ~= own and of ~= whatsit then unknown() end
  return of
end
for _, library in ipairs { node, node.direct } do
local node_field = getmetatable(library).__index
getmetatable(library).__index = function(t, name)
  local known = node_field(t, name)
  if known ~= unknown_function then return known end
  if name == "new" then return a_node end
  if name == "copy" then return function(n) return satex.userdata(on_own(n)) end end
  if name == "write" then
    return function(...) for _, n in ipairs { ... } do satex.append(on_own(n) == whatsit) end end
  end
  if find(name, "^set") or name == "unset_attribute" or name == "free" then return on_own end
  if find(name, "^get") or name == "has_attribute" then return function(n) on_own(n) return marker end end
  if name == "todirect" or name == "tonode" then return function(n) on_own(n) return n end end
  return known
end
end

-- The clock is unknown but for the assumed date.
local env
env = partly({ selfdir = satex_unknown_path_text, date = libs.os.date, gettimeofday = function() return marker end,
  clock = function() return marker end, time = function() return marker end,
  difftime = function() return marker end,
  execute = function(command) if command ~= nil then satex.program("os.execute", command) end return marker end,
  spawn = runs("os.spawn"), exec = runs("os.exec"), kpsepopen = runs("os.kpsepopen"),
  remove = changes("os.remove"), rename = changes("os.rename"),
  setenv = function(name, value)
    -- Nothing under the restricted shell escape.
    if status.shell_escape ~= 1 then return end
    local get = env.getenv
    env.getenv = function(n) if n == name then return value or nil end return get(n) end
    return true
  end }, "os")
os = env
lfs.chdir = function(dir) if dir ~= "." then satex.chdir() end return marker end
lfs.mkdir = function(dir)
  local old = file_mode(dir)
  local there = satex.file("lfs.mkdir", dir)
  if old ~= nil then return nil, "File exists", 17 end
  if not (there or in_made(dir)) then return marker end
  made[plain(dir)] = true
  return true
end
for _, n in ipairs { "mkdirp", "rmdir", "touch", "link" } do lfs[n] = changes("lfs." .. n) end

arg = setmetatable({}, { __index = function(_, i) return satex.argument(i) end, __pairs = function() unknown() end,
  __len = function() unknown() end })

-- Every other library LuaTeX has, with what satex lacks of it; LuaHBTeX's
-- HarfBuzz only when the engine is known to be LuaHBTeX (below).
for name, ty in pairs(globals) do
  if rawget(_G, name) == nil and not harfbuzz[name] then
    if ty == "table" then _G[name] = partly({}, name) else _G[name] = lacking(ty) end
  end
end
for name in pairs(fields) do
  local t = rawget(_G, name)
  if type(t) == "table" and not getmetatable(t) and not harfbuzz[name] then partly(t, name) end
end
for name, ty in pairs(globals) do
  if ty == "table" and not harfbuzz[name] then package.loaded[name] = rawget(_G, name) end
end

-- `luaotfload.main`, which LuaLaTeX's `\everyjob` calls, starts the font loader: fonts and shaping are satex's own
-- (native.rs). What Lua and TeX see of it, from TeX Live 2026: the attributes it takes, its callbacks, what a package asks
-- it of a font, and which fields the installed files set (loader.rs). The rest is unknown.
local function loader_table(t, name)
  return setmetatable(t, { __pairs = function() unknown() end, __index = function(self, k)
    local kind = type(k) ~= "string" and "maybe" or satex.loader_field(name, k)
    if kind == "table" then rawset(self, k, loader_table({}, k)) return rawget(self, k) end
    if kind == "function" then return unknown_function end
    if type(kind) == "string" then return marker end
    return kind
  end })
end
-- Which of its files sets it differs between releases: `luaotfload-main.lua` in 2019, later `luaotfload.lua`.
local taken
function take_loader()
  local loader = rawget(_G, "luaotfload")
  if type(loader) ~= "table" then return end
  local main = rawget(loader, "main")
  if main == nil or rawequal(main, taken) then return end
  taken = function()
    if rawget(loader, "aux") then return end
    for _, name in ipairs { "luaotfload@noligature", "luaotfload_color_attribute", "luaotfload.letterspace_done" } do
      luatexbase.new_attribute(name)
    end
    local named = pack(satex.loader_callbacks())
    for i = 1, named.n, 2 do
      if not luatexbase.callbacktypes[named[i]] then
        luatexbase.create_callback(named[i], named[i + 1], unknown_function)
      end
    end
    -- Each of the loader's own descriptions starts with its name.
    local text = satex_unknown_loader_text
    local function entry(name)
      local text = satex.loader_added(name) or text
      return setmetatable({}, { __index = function(_, k) if k == "func" then return unknown_function end return text end })
    end
    for _, name in ipairs {
      "define_font", "find_opentype_file", "find_truetype_file", "finish_pdffile", "glyph_info", "glyph_stream_provider",
      "hpack_filter", "post_linebreak_filter", "pre_linebreak_filter", "wrapup_run",
      "luaotfload.patch_font", "luaotfload.patch_font_unsafe",
    } do
      if numbers[name] then registered[name] = marker end
      -- luatexbase's own list of it: `in_callback`, `callback_descriptions` and `remove_from_callback` read what satex does
      -- not hold, under whatever field (`description`, since 2026-11 `identifier`). The other table `in_callback` reads has
      -- the name.
      for _, lists in ipairs(satex.held(luatexbase.in_callback)) do
        if lists[name] == nil then lists[name] = { entry(name) } end
      end
    end
    if rawget(_G, "fonts") == nil then rawset(_G, "fonts", loader_table({}, "fonts")) end
    if rawget(_G, "nodes") == nil then rawset(_G, "nodes", loader_table({ nuts = loader_table({}, "nuts") }, "nodes")) end
    local provides = satex.font_provides
    -- Whose color stack a font's transparency goes on, and what sets a glyph's color: no analysis asks.
    for name, set in pairs { set_transparent_colorstack = function() end,
      set_colorhandler = function(f) if f then satex.typesets(f) end end } do
      if loader_table({}, "luaotfload")[name] == unknown_function then loader[name] = set end
    end
    loader.aux = loader_table({
      provides_script = function(id, script) return provides(id, script) end,
      provides_language = function(id, script, language) return provides(id, script, language) end,
      provides_feature = function(id, script, language, feature) return provides(id, script, language, feature) end,
      font_has_glyph = function(id, c) return satex.font_has_glyph(id, c) end,
      slot_of_name = function(id, name) return satex.font_slot_of_name(id, name) end,
    }, "aux")
    loader_table(loader, "luaotfload")
  end
  loader.main = taken
end

-- What LuajitTeX's globals are beside LuaTeX's (`luajittex --luaonly`).
if satex.jit then
  _VERSION, utf8 = "Lua 5.1", nil
  for _, name in ipairs { "bit", "jit" } do _G[name] = partly({}) package.loaded[name] = _G[name] end
  for _, name in ipairs { "gcinfo", "getfenv", "setfenv", "newproxy" } do _G[name] = unknown_function end
end

-- A global no run satex finished may have set is unknown.
setmetatable(_G, { __index = function(_, k)
  if harfbuzz[k] then
    local engine = status.luatex_engine
    if engine == "luahbtex" or engine == "luajithbtex" then
      local t = partly({}, k)
      rawset(_G, k, t)
      package.loaded[k] = t
      return t
    end
    return nil
  end
  -- LuaSocket, there with `-shell-escape` alone: each call is noted.
  if k == "socket" and status.shell_escape == 1 then
    return setmetatable({}, { __index = function(_, f)
      return function() satex.note("socket", f) unknown() end
    end })
  end
  if tainted(k) then unknown() end
end })

-- LuaTeX manual, "Lua bytecode registers": `\dump` runs `pre_dump` and stores the registers
-- in the format, the one Lua state a job finds. Here: each register's text, and back.
return function()
  local pre, kept = registered.pre_dump, {}
  if pre then pre() end
  for n, f in pairs(lua.bytecode) do
    if sources[f] then kept[#kept + 1] = n kept[#kept + 1] = sources[f] end
  end
  return kept
end, function(n, text) lua.bytecode[n] = textload(text, nil, "t") end
