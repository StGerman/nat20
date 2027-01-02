-- Perdita Ravenwing's True Name (A5E System Reference Document, CC-BY-4.0, see NOTICE.md):
-- "as the bestow curse spell", whose second curse is "The target has Disadvantage on
-- attack rolls against you."
local WARD = "nat20_core::effect.item.perdita_ward"
local CURSE = "nat20_core::effect.item.perdita_curse_attacks"

---@type AttackedHookFn
local function attacked_hook(engine_state, effect, victim, attacker, check)
    if check.kind:attack_roll() and engine_state:has_effect_from(attacker, CURSE, victim) then
        check:add_advantage("disadvantage", WARD)
    end
end

return {
    attacked_hook = attacked_hook,
}
