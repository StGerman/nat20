-- Perdita Ravenwing's True Name (A5E System Reference Document, CC-BY-4.0, see NOTICE.md):
-- "as the bestow curse spell", whose third curse is "In combat, the target must succeed
-- on a Wisdom saving throw at the start of each of its turns or be forced to take the
-- Dodge action on that turn."
local CURSE = "nat20_core::effect.item.perdita_curse_dodge"
local COWED = "nat20_core::effect.item.perdita_curse_cowed"

---@type TurnStartHookFn
local function turn_start_hook(engine_state, entity)
    if not engine_state:in_combat(entity) then
        return
    end
    engine_state:saving_throw(entity, "wisdom", { [CURSE] = 13 }, function(engine_state, success, result)
        if not success then
            engine_state:apply_effect_for_turns(entity, entity, COWED, 1, CURSE, nil, nil)
        end
    end)
end

return {
    turn_start_hook = turn_start_hook,
}
