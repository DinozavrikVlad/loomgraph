-- Globals: seen by every file once this one is loaded.
function shout(s)
  print(s)
end

Logger = {}

function Logger.log(msg)
  shout(msg)
end
