-- Burst of Ingenuity (SRD 5.2.1, Sphinx of Wonder): "Trigger: The sphinx or another
-- creature within 30 feet makes an ability check or a saving throw. Response: The
-- sphinx adds 2 to the roll". Offered on a failure of its own or of a friend's.

---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local actor, d20_result, d20_dc = event:as_d20_check_performed()
    if not (actor and d20_result and d20_dc) then
        return false
    end
    if not (d20_result.kind:skill() or d20_result.kind:saving_throw()) then
        return false
    end
    if d20_result:is_success(d20_dc) then
        return false
    end
    if actor == reactor then
        return true
    end
    local distance = engine_state:distance_ft(reactor, actor)
    return distance ~= nil
        and distance <= 30
        and engine_state:attitude(reactor, actor) == "friendly"
end

---@type ReactionBodyFn
local function reaction_body(engine_state, reaction, event)
    event:with_d20_check(function(result, dc)
        result:add_modifier("2", "nat20_core::action.monster.burst_of_ingenuity")
    end)
end

return {
    reaction_trigger = reaction_trigger,
    reaction_body = reaction_body,
}
