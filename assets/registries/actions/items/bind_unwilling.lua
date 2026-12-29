-- A Rope or Manacles bind an unwilling creature (SRD 5.2.1, Adventuring Gear) only while it
-- has the Grappled, Incapacitated or Restrained condition
local HELD = {
    "nat20_core::effect.condition.grappled",
    "nat20_core::effect.condition.incapacitated",
    "nat20_core::effect.condition.restrained",
}

---@type TargetUsabilityFn
local function target_usability(engine_state, entity, target, action_id, context)
    for _, condition in ipairs(HELD) do
        if engine_state:has_effect(target, condition) then
            return nil
        end
    end
    return "it can still resist: only a Grappled, Incapacitated or Restrained enemy can be bound"
end

return {
    target_usability = target_usability,
}
