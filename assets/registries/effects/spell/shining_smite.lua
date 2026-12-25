-- Kept apart from the effect's own id, as Restrained's target Advantage is
local TARGET = "nat20_core::effect.spell.shining_smite.target"

--- "attack rolls against it have Advantage"
---@type AttackedHookFn
local function attacked_hook(engine_state, effect, victim, attacker, check)
    if check.kind:attack_roll() then
        check:add_advantage("advantage", TARGET)
    end
end

return {
    attacked_hook = attacked_hook,
}
