---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local actor = event:as_damage_roll_performed()
    -- It takes a Bonus Action, which only your own turn has
    if actor ~= reactor or not engine_state:is_turn_of(reactor) then
        return false
    end

    -- A weapon attack or an Unarmed Strike rolls damage only when it hits
    local attack = engine_state:event_action(event)
    return attack ~= nil and attack.action_context:is_melee_weapon_or_unarmed_attack()
end

---@param engine_state EngineState
---@param event Event
---@return boolean
local function hits_fiend_or_undead(engine_state, event)
    local attack = engine_state:event_action(event)
    for _, target in ipairs(attack and attack.targets or {}) do
        local creature_type = engine_state:creature_type(target)
        if creature_type == "fiend" or creature_type == "undead" then
            return true
        end
    end
    return false
end

---@type ReactionBodyFn
local function reaction_body(engine_state, reaction, event)
    local dice = 1 + reaction.action_context:spell_level()
    if hits_fiend_or_undead(engine_state, event) then
        dice = dice + 1
    end
    event:with_damage_roll(function(damage_roll)
        damage_roll:add_damage(dice .. "d8", "radiant", "nat20_core::action.divine_smite")
    end)
end

return {
    reaction_trigger = reaction_trigger,
    reaction_body = reaction_body,
}
