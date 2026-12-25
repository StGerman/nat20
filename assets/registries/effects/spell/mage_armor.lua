local MAGE_ARMOR = "nat20_core::effect.spell.mage_armor"

-- The other ways to work out a base AC without armor, each adding an ability modifier to the
-- 10 plus Dexterity that core starts from. A creature uses one way at a time
local OTHER_WAYS = {
    ["nat20_core::effect.barbarian.unarmored_defense"] = "constitution",
    ["nat20_core::effect.monk.unarmored_defense"] = "wisdom",
    ["nat20_core::effect.sorcerer.draconic.draconic_resilience"] = "charisma",
}

---@param armor_type string?
---@return boolean
local function is_armor(armor_type)
    return armor_type ~= nil and armor_type ~= "None" and armor_type ~= "Clothing"
end

--- "the target's base AC becomes 13 plus its Dexterity modifier"
---@type ArmorClassHookFn
local function armor_class_hook(engine_state, entity, modifiers)
    if is_armor(engine_state:armor_type(entity)) then
        return
    end
    local lacks = 3
    for effect, ability in pairs(OTHER_WAYS) do
        -- A Monk's way asks for no Shield as well
        local barred = ability == "wisdom" and engine_state:has_shield(entity)
        if engine_state:has_effect(entity, effect) and not barred then
            lacks = math.min(lacks, 3 - engine_state:ability_modifier(entity, ability).total)
        end
    end
    if lacks > 0 then
        modifiers:add_modifier(MAGE_ARMOR, lacks)
    end
end

--- "The spell ends early if the target dons armor"
---@type EventFilterFn
local function event_filter(event, applier, target)
    local entity, _, armor_type, equipped = event:as_equipment_changed()
    return entity ~= nil and entity == target and equipped and is_armor(armor_type)
end

return {
    armor_class_hook = armor_class_hook,
    event_filter = event_filter,
}
