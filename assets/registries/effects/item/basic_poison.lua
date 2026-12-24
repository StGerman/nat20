-- Basic Poison (SRD 5.2.1, Adventuring Gear): a coated weapon's next hit that
-- deals Piercing or Slashing damage deals an extra 1d4 Poison damage, and the
-- poison is spent. The coat is on the wielder (no item instances before v2).

local BASIC_POISON = "nat20_core::effect.item.basic_poison"

local function cuts_or_pierces(components)
    for _, component in ipairs(components) do
        if component.damage_type == "piercing" or component.damage_type == "slashing" then
            return true
        end
    end
    return false
end

---@type DamageRollResultHookFn
local function damage_roll_result_hook(engine_state, entity, damage_roll_result, action, resolution)
    if resolution and resolution:is_attack_roll() and resolution:is_success()
        and action.action_context.is_weapon_attack
        and cuts_or_pierces(damage_roll_result.components) then
        damage_roll_result:add_damage("1d4", "poison", BASIC_POISON)
    end
end

--- The poison is spent with the first weapon hit by its wielder that cuts or pierces
---@type EventFilterFn
local function event_filter(event, applier, target)
    local result, actor = event:as_action_result()
    if not result or actor ~= target then
        return false
    end
    local resolution = result:resolution()
    if not resolution:is_attack_roll() or not resolution:is_success() then
        return false
    end
    for _, damage in ipairs(result:damage()) do
        local roll = damage:damage_roll()
        if roll and cuts_or_pierces(roll.components) then
            return true
        end
    end
    return false
end

return {
    damage_roll_result_hook = damage_roll_result_hook,
    event_filter = event_filter,
}
