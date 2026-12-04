local util = require("app.util")
local Helper = require "app.helper"
require("app.globals")

local M = {}

local function step(n)
  return n + 1
end

-- Each case in its own function.
function M.run()
  util.trim(" a ")
  util.upper("a")
end

function M.build()
  local h = Helper.new()
  -- A value of no known type.
  h:help(2)
end

function M.own()
  M.other()
  step(1)
end

function M.global()
  shout("x")
  Logger.log("x")
end

-- None of these lands anywhere: `clean` is local to util.lua, `trim`
-- belongs to a table, `extra` to another file's `M`, `f` and `cb` are
-- values, `inner` is local to `M.other`.
function M.halt(items, cb)
  clean("x")
  trim("x")
  M.extra()
  string.format("%d", 1)
  for _, f in ipairs(items) do
    f()
  end
  cb()
  inner()
end

function M.other()
  local function inner()
    return step(2)
  end
  inner()
end

return M
