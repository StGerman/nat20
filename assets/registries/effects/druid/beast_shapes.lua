-- Wild Shape (SRD 5.2.1, Druid): "You stay in that form for a number of hours equal to half
-- your Druid level."

local FORM = "nat20_core::effect.druid.wild_shape"

---@type EffectLifetimeHookFn
local function effect_lifetime_hook(engine_state, applier, target, effect_id, lifetime)
    if string.sub(effect_id, 1, #FORM) == FORM and not lifetime.permanent then
        local hours = math.max(1, engine_state:class_level(applier, "nat20_core::class.druid") // 2)
        lifetime:set_duration(tostring(hours) .. " hours")
    end
end

return {
    effect_lifetime_hook = effect_lifetime_hook,
}
