-- Parry (SRD 5.2.1: Noble, Knight, Bandit Captain, Warrior Veteran): "Trigger: The noble is hit
-- by a melee attack roll while holding a weapon. Response: The noble adds 2 to its AC against
-- that attack, possibly causing it to miss."

local SOURCE = "nat20_core::action.monster.parry"
local BONUS = 2
local MELEE = { melee = true, unarmed = true }

---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local actor, d20_result, d20_dc = event:as_d20_check_performed()
    if actor == nil or d20_result == nil or d20_dc == nil or actor == reactor then
        return false
    end
    return MELEE[d20_result.kind:attack_roll()]
        and d20_dc.target == reactor
        and d20_result:is_success(d20_dc)
        and engine_state:holds_weapon(reactor)
end

---@type ReactionBodyFn
local function reaction_body(engine_state, reaction, event)
    event:with_d20_check(function(result, dc)
        dc:add_armor_class(BONUS, SOURCE)
    end)
end

return {
    reaction_trigger = reaction_trigger,
    reaction_body = reaction_body,
}
