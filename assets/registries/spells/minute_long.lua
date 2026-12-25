-- "Casting Time: 1 minute". Core has no casting times: such a spell takes an action, and a
-- fight has no minute to spare
---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if engine_state:in_combat(entity) then
        return "Casting it takes a minute: not in a fight"
    end
end

return {
    action_usability = action_usability,
}
