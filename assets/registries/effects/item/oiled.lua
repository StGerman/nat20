-- Oil (SRD 5.2.1, Adventuring Gear): a creature covered in oil takes an extra
-- 5 Fire damage the first time it takes Fire damage, and the oil burns off. Then the
-- creature burns: our rule, "oil catches".

local OILED = "nat20_core::effect.item.oiled"

local function has_fire(damage_roll_result)
    for _, component in ipairs(damage_roll_result.components) do
        if component.damage_type == "fire" then
            return true
        end
    end
    return false
end

---@type PreDamageMitigationHookFn
local function pre_damage_mitigation_hook(engine_state, victim, effect, damage_roll_result, action, resolution)
    if has_fire(damage_roll_result) then
        damage_roll_result:add_damage("5", "fire", OILED)
    end
end

--- The oil burns off with the first Fire damage the creature takes, whatever dealt it,
--- and the creature starts burning: "oil catches", our rule over the SRD (oiled.json).
--- A creature immune to Fire takes none, so its oil stays.
---@type EventFilterFn
local function event_filter(event, applier, target)
    local result = event:as_action_result()
    if not result or result.target ~= target then
        return false
    end
    for _, damage in ipairs(result:damage()) do
        local taken = damage:damage_taken()
        if taken and taken:taken_of("fire") > 0 then
            return true
        end
    end
    return false
end

return {
    pre_damage_mitigation_hook = pre_damage_mitigation_hook,
    event_filter = event_filter,
}
