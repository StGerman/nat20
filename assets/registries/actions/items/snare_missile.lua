-- Gloves of Missile Snaring (SRD 5.2.1, Magic Items): "If you're hit by an
-- attack roll made with a Ranged or Thrown weapon while wearing these gloves,
-- you can take a Reaction to reduce the damage by 1d10 plus your Dexterity
-- modifier if you have a free hand."

---@param engine_state EngineState
---@param reactor ScriptEntity
---@param event Event
---@return boolean
local function hits_reactor_with_a_missile(engine_state, reactor, event)
    local attack = engine_state:event_action(event)
    if attack == nil or not attack.action_context:is_ranged_attack() then
        return false
    end
    for _, target in ipairs(attack.targets or {}) do
        if target == reactor then
            return true
        end
    end
    return false
end

---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local actor = event:as_damage_roll_performed()
    -- A weapon attack rolls damage only when it hits
    if actor == nil or actor == reactor then
        return false
    end
    return hits_reactor_with_a_missile(engine_state, reactor, event)
end

---@type ReactionBodyFn
local function reaction_body(engine_state, reaction, event)
    local dexterity = engine_state:ability_modifier(reaction.actor, "dexterity").total
    event:with_damage_roll(function(damage_roll)
        damage_roll:reduce("1d10", dexterity, "nat20_core::effect.item.gloves_of_missile_snaring")
    end)
end

return {
    reaction_trigger = reaction_trigger,
    reaction_body = reaction_body,
}
