-- Minimal research demo: compare the solved and current exports, then suggest
-- the inverse of the host setup move. It only needs the workspace files.
local solved = json.decode(fs.read("puzzle/solved.json"))
local current = json.decode(fs.read("puzzle/current.json"))
assert(current.definition_id == solved.definition_id, "definition mismatch")
assert(solved.solved == true)

local function flatten_face(rows)
  local out = {}
  for _, row in ipairs(rows) do
    out[#out + 1] = row
  end
  return table.concat(out, "|")
end

local function flatten(faces)
  local rows = {}
  for _, name in ipairs({ "U", "F", "R", "D", "B", "L" }) do
    for _, row in ipairs(faces[name]) do
      rows[#rows + 1] = row
    end
  end
  return table.concat(rows, "|")
end

local target = flatten(solved.state.faces)
local now = flatten(current.state.faces)
local move
local reason
if now == target then
  move = "none"
  reason = "current faces already equal solved"
elseif flatten_face(current.state.faces.L) ~= flatten_face(solved.state.faces.L) then
  -- The U layer moves the L face's top rows; R does not touch L.
  move = "U'"
  reason = "L face changed, so the setup move was U; inverse is U'"
else
  move = "R'"
  reason = "L face unchanged, so the setup move was R; inverse is R'"
end

local summary = {
  puzzle = current.puzzle,
  revision = current.revision,
  solved = current.solved,
  next = move,
  reason = reason,
}
fs.write("summary.json", json.encode(summary))
print("next=" .. move .. " revision=" .. tostring(current.revision))
return summary
