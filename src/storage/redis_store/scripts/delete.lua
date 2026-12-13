if #KEYS ~= 2 and #KEYS ~= 10 and #KEYS ~= 11 then
    return redis.error_reply('IRONFLOW_INVALID_CATALOG_KEYS')
end
-- Ordinary deletion takes only the ID. Pruning must supply both the mode
-- and the expected start: a missing guard must never become a plain delete.
local pruning = #ARGV == 3 and ARGV[2] == 'prune' and ARGV[3] ~= ''
if #ARGV ~= 1 and not pruning then return redis.error_reply('IRONFLOW_INVALID_DELETE_ARGUMENTS') end
local seen = {}
for _, key in ipairs(KEYS) do
    if seen[key] then return redis.error_reply('IRONFLOW_STATE_KEY_ALIAS') end
    seen[key] = true
end

local index_type = redis.call('TYPE', KEYS[2]).ok
if index_type ~= 'none' and index_type ~= 'set' then
    return redis.error_reply('IRONFLOW_INVALID_RUN_INDEX_TYPE')
end
local catalog_enabled = #KEYS == 10 or #KEYS == 11
local lease_index_enabled = #KEYS == 11
if lease_index_enabled then
    local lease_index_type = redis.call('TYPE', KEYS[11]).ok
    if lease_index_type ~= 'none' and lease_index_type ~= 'zset' then
        return redis.error_reply('IRONFLOW_INVALID_RUN_LEASE_KEY_TYPE')
    end
end
if catalog_enabled then
    local members_type = redis.call('TYPE', KEYS[3]).ok
    if members_type ~= 'none' and members_type ~= 'hash' then
        return redis.error_reply('IRONFLOW_INVALID_ORDERED_MEMBERS_TYPE')
    end
    for index = 4, 10 do
        local ordered_type = redis.call('TYPE', KEYS[index]).ok
        if ordered_type ~= 'none' and ordered_type ~= 'zset' then
            return redis.error_reply('IRONFLOW_INVALID_ORDERED_INDEX_TYPE')
        end
    end
end

local function remove_catalog_entry()
    if not catalog_enabled then
        return
    end
    local old_member = redis.call('HGET', KEYS[3], ARGV[1])
    if old_member ~= false then
        for index = 4, 10 do
            redis.call('ZREM', KEYS[index], old_member)
        end
    end
    redis.call('HDEL', KEYS[3], ARGV[1])
end

local run_type = redis.call('TYPE', KEYS[1]).ok
if run_type == 'none' then
    redis.call('SREM', KEYS[2], ARGV[1])
    if lease_index_enabled then redis.call('ZREM', KEYS[11], ARGV[1]) end
    remove_catalog_entry()
    return {0, ''}
end
if run_type ~= 'hash' then
    return redis.error_reply('IRONFLOW_INVALID_RUN_TYPE')
end
local raw_info = redis.call('HGET', KEYS[1], 'info')
local info_ok, info = pcall(cjson.decode, raw_info)
if not info_ok or type(info) ~= 'table' or info['id'] ~= ARGV[1] then
    return redis.error_reply('IRONFLOW_CURRENT_RUN_OWNER_MISMATCH')
end
-- Pruning supplies the exact persisted start that passed Rust's whole-
-- microsecond cutoff. Match it without converting timestamps to Lua numbers.
if pruning then
    local terminal = { success = true, failed = true, stalled = true, cancelled = true }
    if not terminal[info['status']] or type(info['started']) ~= 'string' then
        return {0, ''}
    end
    if info['started'] ~= ARGV[3] then
        return {3, info['started']}
    end
end
local lease_owner = redis.call('HGET', KEYS[1], 'lease_owner')
local lease_expiry = redis.call('HGET', KEYS[1], 'lease_expires_micros')
if (lease_owner == false) ~= (lease_expiry == false) then
    return redis.error_reply('IRONFLOW_INVALID_RUN_LEASE')
end
if lease_expiry ~= false then
    if string.match(lease_expiry, '^%-?%d+$') == nil or tonumber(lease_expiry) == nil or
       math.abs(tonumber(lease_expiry)) > 9007199254740991 then
        return redis.error_reply('IRONFLOW_INVALID_RUN_LEASE_EXPIRY')
    end
    local time = redis.call('TIME')
    local now = (tonumber(time[1]) * 1000000) + tonumber(time[2])
    if (info['status'] == 'pending' or info['status'] == 'running') and
       tonumber(lease_expiry) > now then
        return {2, ''}
    end
end
-- Reported with the delete so the caller removes that incarnation's events
-- and no newer one's (IF-214).
local event_incarnation = redis.call('HGET', KEYS[1], 'event_incarnation')
redis.call('DEL', KEYS[1])
redis.call('SREM', KEYS[2], ARGV[1])
if lease_index_enabled then redis.call('ZREM', KEYS[11], ARGV[1]) end
remove_catalog_entry()
return {1, event_incarnation or ''}
