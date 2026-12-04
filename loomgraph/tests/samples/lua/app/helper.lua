-- A class: a table whose methods take `self`.
local Helper = {}
Helper.__index = Helper

function Helper.new()
  return setmetatable({}, Helper)
end

function Helper:help(n)
  print(n)
end

function Helper:again()
  self:help(1)
  return self
end

return Helper
