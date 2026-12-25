-- Lucky Halfling Foot (A5E System Reference Document, CC-BY-4.0, see NOTICE.md):
-- "Whenever you roll a natural 1 for an attack roll, ability check, or saving
-- throw while wearing this necklace, you may choose to reroll and must use the
-- new result."

---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local actor, d20_result, d20_dc = event:as_d20_check_performed()
    if actor == nil or actor ~= reactor or d20_result == nil or d20_dc == nil then
        return false
    end
    local kind = d20_result.kind
    if not (kind:attack_roll() or kind:saving_throw() or kind:skill()) then
        return false
    end
    return d20_result.selected_roll == 1
end

---@type ReactionBodyFn
local function reaction_body(engine_state, reaction, event)
    event:with_d20_check(function(result, dc)
        result:reroll_die_showing(1)
    end)
end

return {
    reaction_trigger = reaction_trigger,
    reaction_body = reaction_body,
}
