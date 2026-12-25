-- "Casting Time: 10 minutes"
---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if engine_state:in_combat(entity) then
        return "The prayer takes ten minutes: not in a fight"
    end
end

--- "gain the benefits of a Short Rest"
---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    engine_state:short_rest_benefits(target)
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
