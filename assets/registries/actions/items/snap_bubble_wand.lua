-- Bubble Wand (A5E System Reference Document, CC-BY-4.0, see NOTICE.md): "When a
-- creature targets you with an attack while you are holding the wand, you can use
-- your reaction to snap it (destroying the wand). You can do this after the roll
-- is made, but before the outcome of the attack is determined."

--- Offered as Shield is: an attack roll against the reactor that would hit
---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local actor, d20_result, d20_dc = event:as_d20_check_performed()
    if not (actor and d20_result and d20_dc) or actor == reactor then
        return false
    end
    if not d20_result.kind:attack_roll() or not d20_dc.target then
        return false
    end
    return d20_dc.target == reactor and d20_result:is_success(d20_dc)
end

return {
    reaction_trigger = reaction_trigger,
}
