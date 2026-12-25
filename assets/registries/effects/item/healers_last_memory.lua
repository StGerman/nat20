-- Figurine of Shared Affliction (A5E System Reference Document, CC-BY-4.0, see
-- NOTICE.md): "for the next minute you have advantage on death saves". The memory
-- is laid as its creature falls, so it can't be timed: a rest ends it.
local MEMORY = "nat20_core::effect.item.healers_last_memory"

---@type RestHookFn
local function rest_hook(engine_state, entity, kind)
    engine_state:remove_effect(entity, MEMORY)
end

return {
    rest_hook = rest_hook,
}
