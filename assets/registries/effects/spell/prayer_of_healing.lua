local PRAYER = "nat20_core::effect.spell.prayer_of_healing"

--- "can't be affected by this spell again until that creature finishes a Long Rest"
---@type RestHookFn
local function rest_hook(engine_state, entity, kind)
    if kind == "long" then
        engine_state:remove_effect(entity, PRAYER)
    end
end

return {
    rest_hook = rest_hook,
}
