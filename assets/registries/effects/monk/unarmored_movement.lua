-- The Unarmored Movement column of the Monk Features table (SRD 5.2.1)
local function bonus_ft(level)
    if level >= 18 then
        return 30
    elseif level >= 14 then
        return 25
    elseif level >= 10 then
        return 20
    elseif level >= 6 then
        return 15
    end
    return 10
end

---@type SpeedHookFn
local function speed_hook(engine_state, entity, speed)
    local armor_type = engine_state:armor_type(entity)
    if (armor_type == "None" or armor_type == "Clothing") and not engine_state:has_shield(entity) then
        local feet = bonus_ft(engine_state:class_level(entity, "nat20_core::class.monk"))
        speed:add_modifier("nat20_core::effect.monk.unarmored_movement", feet .. " feet")
    end
end

return {
    speed_hook = speed_hook,
}
