-- Deflect Attacks (SRD 5.2.1, Monk level 3): the redirected damage "is the same type dealt
-- by the attack", which the Reaction left on the Monk's scratchpad

local TYPE = "nat20_core::monk.deflected_damage_type"

---@type DamageRollHookFn
local function damage_roll_hook(engine_state, entity, damage_roll, action, resolution)
    if action.action_id ~= "nat20_core::action.monk.deflect_attacks_redirect" then
        return
    end
    local damage_type = engine_state:scratchpad_get(entity, TYPE)
    if damage_type ~= nil then
        damage_roll:set_damage_type(damage_type)
    end
end

return {
    damage_roll_hook = damage_roll_hook,
}
