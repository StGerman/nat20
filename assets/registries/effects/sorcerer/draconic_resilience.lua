---@type ArmorClassHookFn
local function armor_class_hook(engine_state, entity, modifiers)
    local armor_type = engine_state:armor_type(entity)
    if armor_type == "None" or armor_type == "Clothing" then
        -- The unarmoured base already counts the Dexterity modifier.
        modifiers:add_modifier("charisma", engine_state:ability_modifier(entity, "charisma").total)
    end
end

return {
    armor_class_hook = armor_class_hook,
}
