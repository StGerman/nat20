local REDUCE = "nat20_core::effect.spell.enlarge_reduce.reduce"

--- "The target's attacks with its reduced weapons or Unarmed Strikes deal 1d4 less damage on a
--- hit (this can't reduce the damage below 1)"
---@type DamageRollResultHookFn
local function damage_roll_result_hook(engine_state, entity, damage_roll_result, action, resolution)
    if not resolution or not resolution:is_attack_roll() then
        return
    end
    local context = action.action_context
    if context:is_weapon_attack() or context:is_unarmed_attack() then
        damage_roll_result:reduce("1d4", 0, REDUCE, 1)
    end
end

return {
    damage_roll_result_hook = damage_roll_result_hook,
}
