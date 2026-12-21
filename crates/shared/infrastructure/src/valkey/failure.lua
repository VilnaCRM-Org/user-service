-- Atomic failure counter with a lock. KEYS[1] is the counter, KEYS[2] the lock, ARGV[1] the window
-- in milliseconds, ARGV[2] the number of failures that lock, ARGV[3] the lock in milliseconds.
-- While the lock is live nothing is counted and the lock is not touched. The failure that reaches
-- the limit sets the lock (never extended) and removes the counter, which then starts from zero.
-- Answers 1 when the lock stands, 0 otherwise.
if redis.call('EXISTS', KEYS[2]) == 1 then
  return 1
end
local count = redis.call('INCR', KEYS[1])
if count == 1 or redis.call('PTTL', KEYS[1]) < 0 then
  redis.call('PEXPIRE', KEYS[1], ARGV[1])
end
if count < tonumber(ARGV[2]) then
  return 0
end
redis.call('SET', KEYS[2], '1', 'PX', ARGV[3], 'NX')
redis.call('DEL', KEYS[1])
return 1
