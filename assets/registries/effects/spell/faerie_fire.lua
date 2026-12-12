-- Kept apart from the effect's own id, as Restrained's target Advantage is
local FAERIE_FIRE_TARGET = "nat20_core::effect.spell.faerie_fire.target"

--- Attack rolls against a creature outlined by Faerie Fire have Advantage if the
--- attacker can see it
---@type AttackedHookFn
local function attacked_hook(engine_state, effect, victim, attacker, check)
    if not check.kind:attack_roll() or not engine_state:can_see(attacker, victim) then
        return
    end

    check:add_advantage("advantage", FAERIE_FIRE_TARGET)
end

return {
    attacked_hook = attacked_hook,
}
