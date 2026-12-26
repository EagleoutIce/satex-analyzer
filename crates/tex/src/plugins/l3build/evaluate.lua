-- Runs a build.lua and then l3build's own defaults (src/plugins/l3build/mod.rs). `host` holds what Rust lends:
-- files and folders of the bundle, and the environment variables satex shows.
local source, name, defaults, host = ...
local stub = setmetatable({}, {})
local mt = getmetatable(stub)
mt.__index = function(_, k) if type(k) == "string" then return stub end end
mt.__call = function() return stub end
mt.__concat = function(a, b) if a == stub then return b == stub and "" or b end return a end
mt.__len = function() return 0 end
mt.__tostring = function() return "" end
mt.__eq = function() return false end
local function open(file, mode)
  if mode ~= nil and mode ~= "r" and mode ~= "rb" then return nil, "read-only" end
  local data = host.read(file)
  if not data then return nil, file .. ": No such file or directory" end
  local f = host.file_of(data)
  f.write, f.setvbuf, f.flush = nil, nil, nil
  return f
end
local handle = { read = function() return "" end, close = function() return true end,
  lines = function() return function() return nil end end }
local function is(mode) return function(p) local a = host.stat(p) return a ~= nil and a.mode == mode end end
local safe = {
  string = string, table = table, math = math, pairs = pairs, ipairs = ipairs,
  type = type, tostring = tostring, tonumber = tonumber, select = select,
  next = next, pcall = pcall, error = error, assert = assert, unpack = table.unpack,
  setmetatable = setmetatable, getmetatable = getmetatable, rawget = rawget,
  rawset = rawset, print = function() end, status = { banner = "" },
  os = { date = os.date, time = os.time, clock = os.clock, type = host.system,
    getenv = function(k)
      local shown, value = host.getenv(k)
      if shown then return value end
      return stub
    end,
    execute = function() return 0 end, exit = function() error("exit") end },
  io = { open = open, popen = function() return handle end, read = function() return "" end,
    write = function() end, lines = function() return function() return nil end end },
  lfs = {
    attributes = function(p, field)
      local a = host.stat(p)
      if a and type(field) == "string" then return a[field] end
      return a
    end,
    dir = function(p)
      local all, i = host.list(p) or {}, 0
      table.insert(all, 1, "..")
      table.insert(all, 1, ".")
      return function() i = i + 1 return all[i] end
    end,
    currentdir = function() return host.root end, isdir = is("directory"), isfile = is("file") },
  require = function() return stub end, dofile = function() return stub end,
  loadfile = function() return nil end,
  fileexists = is("file"), direxists = is("directory"),
}
local env = setmetatable({}, { __index = function(_, k)
  local v = safe[k]
  if v ~= nil then return v end
  if type(k) == "string" then return stub end
end })
local chunk, err = load(source, "@" .. name, "t", env)
local ok = chunk ~= nil
if chunk then ok, err = pcall(chunk) end
local set = {}
for k, v in pairs(env) do if rawequal(v, stub) then env[k] = nil else set[k] = true end end
for _, v in pairs(env) do
  if type(v) == "table" then for i, x in ipairs(v) do if rawequal(x, stub) then v[i] = nil end end end
end
getmetatable(env).__index = safe
local filled = defaults and load(defaults, "@l3build-variables.lua", "t", env)
if filled then pcall(filled) end
local function strings(v)
  if type(v) ~= "table" then return nil end
  local out, n = {}, 0
  for _, x in ipairs(v) do if type(x) ~= "string" then return nil end out[#out + 1] = x end
  for _ in next, v do n = n + 1 end
  if n == #out then return out end
end
local out = {}
for k, v in next, env do
  local value = type(v) == "string" and v or strings(v)
  if type(k) == "string" and value then out[#out + 1] = { name = k, value = value, set = set[k] or false } end
end
return not ok and tostring(err) or nil, out
