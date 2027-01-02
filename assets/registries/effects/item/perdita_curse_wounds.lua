-- Perdita Ravenwing's True Name (A5E System Reference Document, CC-BY-4.0, see NOTICE.md):
-- "as the bestow curse spell", whose fourth curse is "If you deal damage to the target with
-- an attack roll or a spell, the target takes an extra 1d8 Necrotic damage."
local CURSE = "nat20_core::effect.item.perdita_curse_wounds"

---@type PreDamageMitigationHookFn
local function pre_damage_mitigation_hook(engine_state, victim, effect, damage_roll_result, action, resolution)
    local applier = effect:applier(engine_state)
    if not (action and applier and action.actor == applier) then
        return
    end
    if (resolution and resolution:is_attack_roll()) or action.action_context:is_spell() then
        damage_roll_result:add_damage("1d8", "necrotic", CURSE)
    end
end

return {
    pre_damage_mitigation_hook = pre_damage_mitigation_hook,
}
