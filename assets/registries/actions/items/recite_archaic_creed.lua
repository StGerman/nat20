-- Archaic Creed (A5E System Reference Document, CC-BY-4.0, see NOTICE.md): "By repeatedly
-- reciting the creed aloud as an action each round for 1 minute, you can cast find familiar."

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if engine_state:in_combat(entity) then
        return "Reciting the creed takes a minute: not in a fight"
    end
end

return {
    action_usability = action_usability,
}
