--- Spent by the sapped creature's next attack roll
---@type EventFilterFn
local function event_filter(event, applier, target)
    local actor, result, dc = event:as_d20_check_performed()
    if actor and result and dc and result.kind:attack_roll() then
        return actor == target
    end

    return false
end

return {
    event_filter = event_filter,
}
