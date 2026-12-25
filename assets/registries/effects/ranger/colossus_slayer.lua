local COLOSSUS_SLAYER = "nat20_core::effect.ranger.hunter.colossus_slayer"

---@type DamageRollHookFn
local function damage_roll_hook(engine_state, entity, damage_roll, action, resolution)
    if not action.action_context:is_weapon_attack() or not resolution:is_success() then
        return
    end
    local target = action.targets[1]
    if not target or engine_state:hp_current(target) >= engine_state:hp_max(target) then
        return
    end
    local component = damage_roll.components[1]
    if not component then
        return
    end
    -- Once per turn, on the first hit that can take it
    if not engine_state:use_once_per_turn(entity, COLOSSUS_SLAYER) then
        return
    end
    damage_roll:add_damage("1d8", component.damage_type, COLOSSUS_SLAYER)
end

return {
    damage_roll_hook = damage_roll_hook,
}
