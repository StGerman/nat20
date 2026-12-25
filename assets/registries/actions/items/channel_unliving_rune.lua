-- Unliving Rune (A5E System Reference Document, CC-BY-4.0, see NOTICE.md): "When
-- you hit a target with a melee weapon attack, you can use your reaction to
-- activate the rune, dealing an additional 1d4 necrotic damage and preventing
-- the target from regaining hit points until the start of your next turn."
local RUNE = "nat20_core::effect.item.unliving_rune"
local DRAINED = "nat20_core::effect.item.unliving_rune_drained"

---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local actor = event:as_damage_roll_performed()
    if actor ~= reactor then
        return false
    end
    -- A weapon attack rolls damage only when it hits
    local attack = engine_state:event_action(event)
    return attack ~= nil
        and attack.action_context:is_melee_attack()
        and attack.action_context:is_weapon_attack()
end

---@type ReactionBodyFn
local function reaction_body(engine_state, reaction, event)
    event:with_damage_roll(function(damage_roll)
        damage_roll:add_damage("1d4", "necrotic", RUNE)
    end)
    local attack = engine_state:event_action(event)
    for _, target in ipairs(attack and attack.targets or {}) do
        engine_state:apply_effect_for_turns(reaction.actor, target, DRAINED, 1, RUNE, nil, nil)
    end
end

return {
    reaction_trigger = reaction_trigger,
    reaction_body = reaction_body,
}
