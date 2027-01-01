--- The flight of a creature that failed its save: core's systems/dissonant_whispers.rs
---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    engine_state:dissonant_whispers(action, target)
end

return {
    action_payload = action_payload,
}
