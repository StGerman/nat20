-- Perdita Ravenwing's True Name (A5E System Reference Document, CC-BY-4.0, see NOTICE.md):
-- the turn its third curse takes. Only on the creature's own turn: its Reactions later are
-- its own.
local DODGE = "nat20_core::action.dodge"

---@type ActionUsabilityHookFn
local function action_usability_hook(engine_state, entity, action_id, context)
    if action_id ~= DODGE and engine_state:is_turn_of(entity) then
        return "Cursed: you can only Dodge this turn"
    end
end

return {
    action_usability_hook = action_usability_hook,
}
