---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local actor = event:as_damage_roll_performed()
    -- It takes a Bonus Action, which only your own turn has
    if actor ~= reactor or not engine_state:is_turn_of(reactor) then
        return false
    end

    -- A weapon attack rolls damage only when it hits
    local attack = engine_state:event_action(event)
    return attack ~= nil and attack.action_context:is_weapon_attack()
end

---@type ReactionBodyFn
local function reaction_body(engine_state, reaction, event)
    for _, target in ipairs(engine_state:event_action(event).targets) do
        engine_state:ensnaring_strike(reaction, target)
    end
end

return {
    reaction_trigger = reaction_trigger,
    reaction_body = reaction_body,
}
