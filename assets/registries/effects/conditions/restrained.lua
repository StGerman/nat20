-- Kept apart from the condition's own id so a Restrained attacker's own Disadvantage isn't overwritten
local RESTRAINED_TARGET = "nat20_core::effect.condition.restrained.target"

--- Attack rolls against a Restrained creature have Advantage
---@type AttackedHookFn
local function attacked_hook(engine_state, effect, victim, attacker, check)
    if not check.kind:attack_roll() then
        return
    end

    check:add_advantage("advantage", RESTRAINED_TARGET)
end

return {
    attacked_hook = attacked_hook,
}
