local VEX = "nat20_core::effect.mastery.vex"

--- The Advantage is the vexing attacker's alone
---@type AttackedHookFn
local function attacked_hook(engine_state, effect, victim, attacker, check)
    if not check.kind:attack_roll() then
        return
    end

    if attacker == effect:applier(engine_state) then
        check:add_advantage("advantage", VEX)
    end
end

--- Spent by the attacker's next attack roll against the vexed creature
---@type EventFilterFn
local function event_filter(event, applier, target)
    local actor, result, dc = event:as_d20_check_performed()
    if actor and result and dc and result.kind:attack_roll() then
        return actor == applier and dc.target == target
    end

    return false
end

return {
    attacked_hook = attacked_hook,
    event_filter = event_filter,
}
