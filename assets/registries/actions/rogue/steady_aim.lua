-- Steady Aim (SRD 5.2.1, Rogue level 3): "You can use this feature only if you haven't moved
-- during this turn"
---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if engine_state:has_moved(entity) then
        return "You have moved this turn"
    end
end

return {
    action_usability = action_usability,
}
