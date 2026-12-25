-- Sneak Attack (SRD 5.2.1, Rogue level 1): "Once per turn, you can deal an extra 1d6 damage to
-- one creature you hit with an attack roll if you have Advantage on the roll and the attack
-- uses a Finesse or a Ranged weapon ... You don't need Advantage on the attack roll if at
-- least one of your allies is within 5 feet of the target, the ally doesn't have the
-- Incapacitated condition, and you don't have Disadvantage on the attack roll."

local SNEAK_ATTACK = "nat20_core::effect.rogue.sneak_attack"
local INCAPACITATED = "nat20_core::effect.condition.incapacitated"
local ALLY_FT = 5

---@param engine_state EngineState
---@param rogue ScriptEntity
---@param target ScriptEntity
---@return boolean
local function ally_beside(engine_state, rogue, target)
    for _, other in ipairs(engine_state:creatures_within(target, ALLY_FT)) do
        if
            other ~= rogue
            and engine_state:hp_current(other) > 0
            and engine_state:attitude(rogue, other) == "friendly"
            and not engine_state:has_effect(other, INCAPACITATED)
        then
            return true
        end
    end
    return false
end

---@type DamageRollHookFn
local function damage_roll_hook(engine_state, entity, damage_roll, action, resolution)
    local roll = resolution:as_attack_roll()
    local target = action.targets[1]
    if roll == nil or not resolution:is_success() or target == nil then
        return
    end
    if not engine_state:attacks_with_finesse_or_ranged_weapon(entity, action.action_context) then
        return
    end
    local mode = roll:roll_mode()
    if mode == "disadvantage" then
        return
    end
    if mode ~= "advantage" and not ally_beside(engine_state, entity, target) then
        return
    end
    local component = damage_roll.components[1]
    if component == nil or not engine_state:use_once_per_turn(entity, SNEAK_ATTACK) then
        return
    end
    -- 1d6, and one more at every odd Rogue level
    local dice = (engine_state:class_level(entity, "nat20_core::class.rogue") + 1) // 2
    damage_roll:add_damage(math.max(1, dice) .. "d6", component.damage_type, SNEAK_ATTACK)
end

return {
    damage_roll_hook = damage_roll_hook,
}
