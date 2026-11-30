-- LOAD a no-autorun program through the ROM, LIST it, dump the display file.
-- Env: OUT, PROG_LEN.
out_path = os.getenv("OUT")
prog_len = tonumber(os.getenv("PROG_LEN"))
machine = manager.machine
mem = machine.devices[":maincpu"].spaces["program"]
frame, loaded_at, listed_at, done = 0, nil, nil, false
list_sub = emu.add_machine_frame_notifier(function()
  if done then return end
  frame = frame + 1
  if frame == 150 then
    machine.natkeyboard:post_coded('J""{ENTER}')
  elseif frame == 200 then
    for _, c in pairs(machine.cassettes) do c:play() end
  elseif frame > 300 and not loaded_at then
    if mem:read_u16(23627) - mem:read_u16(23635) == prog_len then loaded_at = frame end
  elseif loaded_at and not listed_at and frame == loaded_at + 250 then
    machine.natkeyboard:post_coded('K')
  elseif loaded_at and not listed_at and frame == loaded_at + 300 then
    machine.natkeyboard:post_coded('{ENTER}')
    listed_at = frame
  elseif listed_at and frame == listed_at + 200 then
    done = true
    local parts = {}
    for a = 16384, 22527 do parts[#parts + 1] = string.format("%02x", mem:read_u8(a)) end
    local f = io.open(out_path, "w")
    f:write("err_nr=", string.format("%02x", mem:read_u8(23610)), "\nbitmap=", table.concat(parts), "\n")
    f:close()
    machine:exit()
  end
  if frame > 50 * 200 and not done then
    done = true
    local f = io.open(out_path, "w"); f:write("timeout=1\n"); f:close(); machine:exit()
  end
end)
