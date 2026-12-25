-- Deflect Attacks (SRD 5.2.1, Monk level 3): "If you reduce the damage to 0, you can expend
-- 1 Focus Point to redirect some of the attack's force ... choose a creature you can see
-- within 5 feet of yourself if the attack was a melee attack or a creature you can see within
-- 60 feet of yourself that isn't behind Total Cover if the attack was a ranged attack."
-- The creature is the attacker.

local DEFLECT = "nat20_core::action.monk.deflect_attacks"
local MELEE_FT = 5
local RANGED_FT = 60

--- Whether Deflect Attacks took this hit's damage down to 0
---@param result ActionResult
---@return boolean
local function deflected_to_zero(result)
    for _, damage in ipairs(result:damage()) do
        local roll = damage:damage_roll()
        if roll ~= nil and damage:damage_roll_total() == 0 then
            for _, component in ipairs(roll.components) do
                if component.result:get_modifier(DEFLECT) ~= nil then
                    return true
                end
            end
        end
    end
    return false
end

---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local result, attacker = event:as_action_result()
    if result == nil or attacker == nil or result.target ~= reactor or attacker == reactor then
        return false
    end
    local attack = engine_state:event_action(event)
    if attack == nil or not deflected_to_zero(result) then
        return false
    end
    local reach = attack.action_context:is_melee_attack() and MELEE_FT or RANGED_FT
    local distance = engine_state:distance_ft(reactor, attacker)
    return distance ~= nil and distance <= reach and engine_state:can_see(reactor, attacker)
end

return {
    reaction_trigger = reaction_trigger,
}
