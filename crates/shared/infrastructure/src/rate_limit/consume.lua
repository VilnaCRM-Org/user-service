-- Takes one token from each bucket of a sequence, in order, and stops at the first bucket that is
-- empty: KEYS[i] the bucket, and for it ARGV[3i-2] its capacity (and the tokens one interval
-- refills), ARGV[3i-1] the interval in seconds, ARGV[3i] now in seconds since the epoch.
-- Answers {0, 0} when every bucket gave a token and {i, retry_after_ms} when bucket i is empty;
-- the buckets after it are not read or written, and those before it have lost their token.
-- A bucket is the hash {t = tokens, u = the time the tokens were counted}; a bucket that is not
-- there starts full, and one that has not been used for a whole interval is full and expires.
for position = 1, #KEYS do
  local capacity = tonumber(ARGV[3 * position - 2])
  local interval = tonumber(ARGV[3 * position - 1])
  local now = tonumber(ARGV[3 * position])

  local state = redis.call('HMGET', KEYS[position], 't', 'u')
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

  redis.call('HSET', KEYS[position], 't', string.format('%.17g', tokens), 'u', string.format('%.17g', updated))
  redis.call('PEXPIRE', KEYS[position], math.ceil(interval * 1000))
  if accepted == 0 then
    return {position, retry}
  end
end
return {0, 0}
