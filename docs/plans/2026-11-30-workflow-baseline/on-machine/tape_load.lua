-- Load a Spectrum tape through the real ROM and record what arrived in memory.
-- Env: OUT (result file), CODE_START, CODE_LEN.
local out_path = os.getenv("OUT")
local code_start = tonumber(os.getenv("CODE_START"))
local code_len = tonumber(os.getenv("CODE_LEN"))
local last = code_start + code_len - 1
local machine = manager.machine
local mem = machine.devices[":maincpu"].spaces["program"]
frame, tap, dumped, done = 0, nil, nil, false

local function hex(from, to, patch_at, patch)
  local parts = {}
  for a = from, to do
    local b = (a == patch_at) and patch or mem:read_u8(a)
    parts[#parts + 1] = string.format("%02x", b)
  end
  return table.concat(parts)
end

frame_sub = emu.add_machine_frame_notifier(function()
  frame = frame + 1
  if frame % 500 == 0 then print("frame " .. frame .. (tap and " tap armed" or "") .. (dumped and " dumped" or "")) end
  if frame == 150 then
    machine.natkeyboard:post_coded('J""{ENTER}')
  elseif frame == 200 then
    for _, c in pairs(machine.cassettes) do c:play() end
  elseif frame == 260 and not tap then
    -- After the ROM's start-up RAM test, which writes every address.
    tap = mem:install_write_tap(last, last, "lastbyte", function(offset, data, mask)
      if not dumped then
        dumped = { screen = hex(16384, 23295), code = hex(code_start, last, last, data), frame = frame }
      end
    end)
  elseif dumped and not done and frame >= dumped.frame + 150 then
    done = true
    local f = io.open(out_path, "w")
    f:write("frame=", dumped.frame, "\n", "err_nr=", string.format("%02x", mem:read_u8(23610)), "\n",
            "screen=", dumped.screen, "\n", "code=", dumped.code, "\n")
    f:close()
    machine:exit()
  elseif frame > 50 * 240 and not done then
    done = true
    local f = io.open(out_path, "w")
    f:write("frame=", frame, "\n", "err_nr=", string.format("%02x", mem:read_u8(23610)), "\n", "timeout=1\n")
    f:close()
    machine:exit()
  end
end)
