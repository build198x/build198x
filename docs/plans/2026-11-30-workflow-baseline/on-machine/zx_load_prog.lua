-- LOAD a released (auto-running) BASIC tape through the 48K ROM and dump the
-- program area as loading ends. Env: OUT, PROG_LEN.
-- The tap is armed only once the ROM has made room for the program: before
-- that, a tiny program's last address can fall inside the header buffer.
out_path = os.getenv("OUT")
prog_len = tonumber(os.getenv("PROG_LEN"))
machine = manager.machine
mem = machine.devices[":maincpu"].spaces["program"]
frame, tap, dumped, done = 0, nil, nil, false
function finish(text)
  done = true
  local f = io.open(out_path, "w"); f:write(text); f:close()
  machine:exit()
end
load_sub = emu.add_machine_frame_notifier(function()
  if done then return end
  frame = frame + 1
  if frame == 150 then
    machine.natkeyboard:post_coded('J""{ENTER}')
  elseif frame == 200 then
    for _, c in pairs(machine.cassettes) do c:play() end
  elseif frame > 300 and not tap then
    local prog = mem:read_u16(23635)
    if mem:read_u16(23627) - prog == prog_len then
      local last = prog + prog_len - 1
      tap = mem:install_write_tap(last, last, "proglast", function(offset, data, mask)
        if not dumped then
          local parts = {}
          for a = prog, last do
            parts[#parts + 1] = string.format("%02x", a == last and data or mem:read_u8(a))
          end
          dumped = { frame = frame, prog = prog, bytes = table.concat(parts) }
        end
      end)
    end
  elseif dumped and frame >= dumped.frame + 150 then
    finish(string.format("prog=%d\nerr_nr=%02x\nbytes=%s\n", dumped.prog, mem:read_u8(23610), dumped.bytes))
  end
  if frame > 50 * 400 and not done then
    finish(string.format("timeout=1\ntap=%s\n", tap and "armed" or "never"))
  end
end)
