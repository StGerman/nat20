-- Perdita Ravenwing's True Name (A5E System Reference Document, CC-BY-4.0, see NOTICE.md):
-- the turn its third curse takes. It is the creature's Action that goes to the Dodge: a Bonus
-- Action and a Reaction stay its own.
local DODGE = "nat20_core::action.dodge"

---@type ActionUsabilityHookFn
local function action_usability_hook(engine_state, entity, action_id, context)
    if action_id ~= DODGE
        and engine_state:is_turn_of(entity)
        and engine_state:spends_the_action(entity, action_id, context)
    then
        return "Cursed: your action this turn is the Dodge"
    end
end

return {
    action_usability_hook = action_usability_hook,
}
