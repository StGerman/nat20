local PROTECTION = "nat20_core::effect.spell.protection_from_evil_and_good"

local WARDED = {
    aberration = true,
    celestial = true,
    elemental = true,
    fey = true,
    fiend = true,
    undead = true,
}

--- "Creatures of those types have Disadvantage on attack rolls against the target"
---@type AttackedHookFn
local function attacked_hook(engine_state, effect, victim, attacker, check)
    local creature_type = engine_state:creature_type(attacker)
    if check.kind:attack_roll() and creature_type and WARDED[creature_type] then
        check:add_advantage("disadvantage", PROTECTION)
    end
end

return {
    attacked_hook = attacked_hook,
}
