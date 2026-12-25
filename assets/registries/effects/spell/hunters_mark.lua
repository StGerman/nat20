local HUNTERS_MARK = "nat20_core::effect.spell.hunters_mark"
local MOVE = "nat20_core::effect.spell.hunters_mark_move"

---@type PreDamageMitigationHookFn
local function pre_damage_mitigation_hook(engine_state, victim, effect, damage_roll_result, action, resolution)
    local applier = effect:applier(engine_state)
    if resolution and resolution:is_attack_roll() and action and applier and action.actor == applier then
        damage_roll_result:add_damage("1d6", "force", HUNTERS_MARK)
    end
end

--- The quarry dropped: the one who marked it may move the mark
---@type DeathHookFn
local function death_hook(engine_state, victim, killer, applier)
    if applier and not engine_state:has_effect(applier, MOVE) then
        engine_state:apply_effect_for_turns(
            applier,
            applier,
            MOVE,
            600, -- the spell's own hour
            HUNTERS_MARK,
            nil,
            nil
        )
    end
end

return {
    pre_damage_mitigation_hook = pre_damage_mitigation_hook,
    death_hook = death_hook,
}
