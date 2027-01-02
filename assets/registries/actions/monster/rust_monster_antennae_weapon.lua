local REACH = "weapon"

--- What the touch does to the metal: core's systems/wear.rs
---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    engine_state:rust(action, target, REACH)
end

-- "Trigger: An attack roll hits the rust monster"
---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local result, attacker = event:as_action_result()
    if not result or result.target ~= reactor or not attacker or attacker == reactor then
        return false
    end
    -- A hit's damage comes in one result; an effect it lays besides is no second hit
    if #result:damage() == 0 then
        return false
    end
    local resolution = result:resolution()
    return resolution:is_attack_roll()
        and resolution:is_success()
        and engine_state:bears_rustable(attacker, REACH)
end

return {
    action_payload = action_payload,
    reaction_trigger = reaction_trigger,
}
