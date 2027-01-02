--- The steps corrosion wore the creature's thing down: core's systems/wear.rs
---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    engine_state:mend(target)
end

return {
    action_payload = action_payload,
}
