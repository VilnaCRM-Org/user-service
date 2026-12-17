-- Atomic increment with a window. KEYS[1] is the counter, ARGV[1] the window in milliseconds.
-- The first increment starts the window; a later one never extends it. A counter that lost its
-- expiry (a crash between the two calls cannot happen inside a script, but a manual PERSIST can)
-- gets the window again, so a key never counts for ever.
-- Answers {count, milliseconds left}.
local count = redis.call('INCR', KEYS[1])
local left = redis.call('PTTL', KEYS[1])
if count == 1 or left < 0 then
  redis.call('PEXPIRE', KEYS[1], ARGV[1])
  left = tonumber(ARGV[1])
end
return {count, left}
