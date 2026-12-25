local MOVE = "nat20_core::effect.spell.hunters_mark_move"

--- Casting Hunter's Mark again, or moving it, spends the move
---@type ActionHookFn
local function action_hook(engine_state, action)
    if string.find(action.action_id, "nat20_core::action.hunters_mark", 1, true)
        and engine_state:has_effect(action.actor, MOVE) then
        engine_state:remove_effect(action.actor, MOVE)
    end
end

return {
    action_hook = action_hook,
}
