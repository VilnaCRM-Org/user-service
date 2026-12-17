-- Takes one token from a bucket: KEYS[1] the bucket, ARGV[1] its capacity (and the tokens one
-- interval refills), ARGV[2] the interval in seconds, ARGV[3] now in seconds since the epoch.
-- Answers {1, 0} when a token was taken and {0, retry_after_ms} when the bucket is empty.
-- The bucket is the hash {t = tokens, u = the time the tokens were counted}; a bucket that is not
-- there starts full, and one that has not been used for a whole interval is full and expires.
local capacity = tonumber(ARGV[1])
local interval = tonumber(ARGV[2])
local now = tonumber(ARGV[3])

local state = redis.call('HMGET', KEYS[1], 't', 'u')
local tokens = tonumber(state[1])
local updated = tonumber(state[2])

if tokens == nil or updated == nil then
  tokens = capacity
  updated = now
else
  local elapsed = now - updated
  if elapsed < 0 then
    elapsed = 0
  end
  tokens = math.min(capacity, tokens + elapsed * capacity / interval)
  if now > updated then
    updated = now
  end
end

local accepted = 0
local retry = 0
if tokens >= 1 then
  tokens = tokens - 1
  accepted = 1
else
  retry = math.ceil((1 - tokens) * interval / capacity * 1000)
end

redis.call('HSET', KEYS[1], 't', string.format('%.17g', tokens), 'u', string.format('%.17g', updated))
redis.call('PEXPIRE', KEYS[1], math.ceil(interval * 1000))
return {accepted, retry}
