-- Mage Armor asks for a creature "who isn't wearing armor"
---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    local armor_type = engine_state:armor_type(entity)
    if armor_type ~= "None" and armor_type ~= "Clothing" then
        return "You are wearing armor"
    end
end

return {
    action_usability = action_usability,
}
