-- A file handle that reads `data` and nothing else (Lua manual § 6.8). `unknown` is called for what it does not do.
local unknown = ...
local pack, unpack = table.pack, table.unpack
return function(data)
  local at, closed = 1, false
  local f = {}
  local function one(fmt)
    if type(fmt) == "number" then
      if at > #data then return nil end
      local s = data:sub(at, at + fmt - 1)
      at = at + #s
      return s
    end
    fmt = fmt:gsub("^%*", "")
    local c = fmt:sub(1, 1)
    if c == "a" then
      local s = data:sub(at)
      at = #data + 1
      return s
    elseif c == "l" or c == "L" then
      if at > #data then return nil end
      local e = data:find("\n", at, true)
      local s = data:sub(at, e or #data)
      at = (e or #data) + 1
      if c == "l" then s = s:gsub("\n$", "") end
      return s
    end
    unknown()
  end
  function f:read(...)
    if closed then error("attempt to use a closed file") end
    local n = select("#", ...)
    if n == 0 then return one("l") end
    local r = {}
    for i = 1, n do
      r[i] = one((select(i, ...)))
      if r[i] == nil then return unpack(r, 1, i) end
    end
    return unpack(r, 1, n)
  end
  function f:lines(...)
    local fmts = pack(...)
    if fmts.n == 0 then fmts = { "l", n = 1 } end
    return function() return self:read(unpack(fmts, 1, fmts.n)) end
  end
  function f:close() closed = true return true end
  function f:seek(whence, offset)
    whence, offset = whence or "cur", offset or 0
    if whence == "set" then at = offset + 1
    elseif whence == "end" then at = #data + offset + 1
    elseif whence == "cur" then at = at + offset
    else unknown() end
    return at - 1
  end
  function f:write() unknown() end
  f.setvbuf, f.flush = f.write, f.write
  return f
end
