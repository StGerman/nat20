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

---@type ReactionBodyFn
local function reaction_body(engine_state, reaction, event)
    event:with_damage_roll(function(damage_roll)
        local dice = reaction.action_context:spell_level() .. "d6"
        damage_roll:add_damage(dice, "radiant", "nat20_core::action.shining_smite")
    end)
    for _, target in ipairs(engine_state:event_action(event).targets) do
        engine_state:shining_smite(reaction, target)
    end
end

return {
    reaction_trigger = reaction_trigger,
    reaction_body = reaction_body,
}
