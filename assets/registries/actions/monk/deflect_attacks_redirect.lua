-- Deflect Attacks (SRD 5.2.1, Monk level 3): "If you reduce the damage to 0, you can expend
-- 1 Focus Point to redirect some of the attack's force ... choose a creature you can see
-- within 5 feet of yourself if the attack was a melee attack or a creature you can see within
-- 60 feet of yourself that isn't behind Total Cover if the attack was a ranged attack."
-- How far it may stand is the JSON's `choose_by_attack`.

local DEFLECT = "nat20_core::action.monk.deflect_attacks"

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
    return deflected_to_zero(result)
end

return {
    reaction_trigger = reaction_trigger,
}
