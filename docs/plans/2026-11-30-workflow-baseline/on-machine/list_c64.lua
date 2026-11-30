-- Place a PRG's bytes as built (no relinking), LIST it with the ROM, dump screen RAM.
-- Env: OUT, PRG.
out_path = os.getenv("OUT")
local fh = io.open(os.getenv("PRG"), "rb"); prg = fh:read("*a"); fh:close()
machine = manager.machine
mem = machine.devices[":u7"] and machine.devices[":u7"].spaces["program"] or machine.devices[":maincpu"].spaces["program"]
frame, done = 0, false
c64_sub = emu.add_machine_frame_notifier(function()
  if done then return end
  frame = frame + 1
  if frame == 200 then
    local load = prg:byte(1) + 256 * prg:byte(2)
    for i = 3, #prg do mem:write_u8(load + i - 3, prg:byte(i)) end
    local finish = load + #prg - 2
    for _, zp in ipairs({0x2D, 0x2F, 0x31}) do
      mem:write_u8(zp, finish % 256); mem:write_u8(zp + 1, finish // 256)
    end
  elseif frame == 230 then
    machine.natkeyboard:post_coded("LIST{ENTER}")
  elseif frame == 450 then
    done = true
    local parts = {}
    for a = 0x0400, 0x07E7 do parts[#parts + 1] = string.format("%02x", mem:read_u8(a)) end
    local f = io.open(out_path, "w"); f:write("screen=", table.concat(parts), "\n"); f:close()
    machine:exit()
  end
end)
