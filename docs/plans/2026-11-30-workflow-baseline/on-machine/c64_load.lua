-- LOAD"NAME",8,1 through the C64's KERNAL and 1541 DOS, then dump the program
-- area and the screen. Env: OUT, NAME, DATA_LEN (PRG length less its load address).
out_path = os.getenv("OUT")
name = os.getenv("NAME")
data_len = tonumber(os.getenv("DATA_LEN"))
machine = manager.machine
mem = machine.devices[":u7"].spaces["program"]
frame, typed, done_at, done = 0, false, nil, false
function finish(extra)
  done = true
  local parts, screen = {}, {}
  local vartab = mem:read_u8(0x2D) + 256 * mem:read_u8(0x2E)
  for a = 0x0801, 0x0801 + data_len - 1 do parts[#parts + 1] = string.format("%02x", mem:read_u8(a)) end
  for a = 0x0400, 0x07E7 do screen[#screen + 1] = string.format("%02x", mem:read_u8(a)) end
  local f = io.open(out_path, "w")
  f:write("frame=", frame, "\nvartab=", vartab, "\n", extra, "bytes=", table.concat(parts), "\nscreen=", table.concat(screen), "\n")
  f:close()
  machine:exit()
end
c64_load_sub = emu.add_machine_frame_notifier(function()
  if done then return end
  frame = frame + 1
  if frame == 200 then
    machine.natkeyboard:post_coded('LOAD"' .. name .. '",8,1{ENTER}')
    typed = true
  elseif typed and not done_at and frame > 260 then
    local vartab = mem:read_u8(0x2D) + 256 * mem:read_u8(0x2E)
    if vartab == 0x0801 + data_len then done_at = frame end
  elseif done_at and frame == done_at + 100 then
    finish("")
  end
  if frame > 50 * 300 and not done then finish("timeout=1\n") end
end)
