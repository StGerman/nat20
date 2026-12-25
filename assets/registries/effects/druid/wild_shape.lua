-- Wild Shape (SRD 5.2.1, Druid): "Spellcasting. You can't cast spells, but
-- shape-shifting doesn't break your Concentration or otherwise interfere with a
-- spell you've already cast."

---@type ActionUsabilityHookFn
local function action_usability_hook(engine_state, entity, action_id, context)
    if context:is_spell() then
        return "You can't cast spells in a Beast's form"
    end
end

return {
    action_usability_hook = action_usability_hook,
}
