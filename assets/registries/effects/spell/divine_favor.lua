local DIVINE_FAVOR = "nat20_core::effect.spell.divine_favor"

--- "your attacks with weapons deal an extra 1d4 Radiant damage on a hit"
---@type DamageRollHookFn
local function damage_roll_hook(engine_state, entity, damage_roll, action, resolution)
    if resolution:is_attack_roll() and action.action_context:is_weapon_attack() then
        damage_roll:add_damage("1d4", "radiant", DIVINE_FAVOR)
    end
end

return {
    damage_roll_hook = damage_roll_hook,
}
