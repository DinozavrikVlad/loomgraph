-- A module: the table it returns holds its functions.
local M = {}

local function clean(s)
  return s
end

function M.trim(s)
  return clean(s)
end

M.upper = function(s)
  return M.trim(s)
end

return M
