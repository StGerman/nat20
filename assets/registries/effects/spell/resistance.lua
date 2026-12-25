-- Resistance (SRD 5.2.1): "When the creature takes damage of the chosen type before the spell
-- ends, the creature reduces the total damage taken by 1d4. A creature can benefit from this
-- spell only once per turn." The chosen type is the last part of the effect's id.

local RESISTANCE = "nat20_core::effect.spell.resistance"

---@type PreDamageMitigationHookFn
local function pre_damage_mitigation_hook(engine_state, victim, effect, damage_roll_result, action, resolution)
    local chosen = string.match(effect.effect_id, "([a-z]+)$")
    for _, component in ipairs(damage_roll_result.components) do
        if component.damage_type == chosen then
            if engine_state:use_once_per_turn(victim, RESISTANCE) then
                damage_roll_result:reduce("1d4", 0, effect.effect_id)
            end
            return
        end
    end
end

return {
    pre_damage_mitigation_hook = pre_damage_mitigation_hook,
}
