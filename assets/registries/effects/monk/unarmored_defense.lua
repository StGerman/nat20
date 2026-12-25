---@type ArmorClassHookFn
local function armor_class_hook(engine_state, entity, modifiers)
    local armor_type = engine_state:armor_type(entity)
    if (armor_type == "None" or armor_type == "Clothing") and not engine_state:has_shield(entity) then
        -- The unarmoured base already counts the Dexterity modifier.
        modifiers:add_modifier("wisdom", engine_state:ability_modifier(entity, "wisdom").total)
    end
end

return {
    armor_class_hook = armor_class_hook,
}
