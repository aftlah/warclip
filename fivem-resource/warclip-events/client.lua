-- WarClip events: deteksi kill / death milik pemain sendiri lalu kirim ke NUI.
-- NUI yang meneruskan ke WarClip di 127.0.0.1 (PC pemain, tidak keluar jaringan).

local lastSent = { kill = 0, death = 0 }

local function send(kind)
  local now = GetGameTimer()
  if now - lastSent[kind] < 3000 then return end
  lastSent[kind] = now
  SendNUIMessage({ kind = kind })
end

AddEventHandler('gameEventTriggered', function(name, args)
  if name ~= 'CEventNetworkEntityDamage' then return end

  local victim, attacker = args[1], args[2]
  local me = PlayerPedId()
  if victim == attacker then return end

  if attacker == me and IsPedAPlayer(victim) then
    -- beri jeda sedikit supaya status mati sudah ter-update
    SetTimeout(200, function()
      if IsEntityDead(victim) then send('kill') end
    end)
  elseif victim == me then
    SetTimeout(200, function()
      if IsEntityDead(me) then send('death') end
    end)
  end
end)
