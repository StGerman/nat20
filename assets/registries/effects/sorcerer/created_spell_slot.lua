-- Font of Magic (SRD 5.2.1, Sorcerer level 2): "Any spell slot you create with this
-- feature vanishes when you finish a Long Rest". A created slot is an effect that
-- adds one slot of its level, above the maximum too, and a Long Rest ends it.

---@type RestHookFn
local function rest_hook(engine_state, entity, kind)
    if kind ~= "long" then
        return
    end
    for level = 1, 5 do
        engine_state:remove_effect(entity, "nat20_core::effect.sorcerer.created_spell_slot_" .. level)
    end
end

return {
    rest_hook = rest_hook,
}
