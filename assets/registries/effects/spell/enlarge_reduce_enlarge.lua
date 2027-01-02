local ENLARGE = "nat20_core::effect.spell.enlarge_reduce.enlarge"

--- "The target's attacks with its enlarged weapons or Unarmed Strikes deal an extra 1d4 damage
--- on a hit": damage of the attack's own type
---@type DamageRollHookFn
local function damage_roll_hook(engine_state, entity, damage_roll, action, resolution)
    local context = action.action_context
    if not resolution:is_attack_roll()
        or not (context:is_weapon_attack() or context:is_unarmed_attack()) then
        return
    end
    local first = damage_roll.components[1]
    if first then
        damage_roll:add_damage("1d4", first.damage_type, ENLARGE)
    end
end

return {
    damage_roll_hook = damage_roll_hook,
}
