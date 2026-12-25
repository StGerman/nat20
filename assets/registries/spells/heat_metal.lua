local JUST_CAST = "nat20_core::effect.spell.heat_metal.just_cast"

-- "you can take a Bonus Action on each of your later turns to deal this damage again"
---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if engine_state:has_effect(entity, JUST_CAST) then
        return "On a later turn"
    end
end

--- The save against the heat, and what is dropped: core's systems/enchanted_items.rs
---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    engine_state:heat_metal(action, target)
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
