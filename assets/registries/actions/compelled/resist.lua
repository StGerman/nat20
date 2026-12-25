---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    engine_state:resist_compulsion(action.actor)
end

return {
    action_payload = action_payload,
}
