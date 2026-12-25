-- Hunter's Prey (SRD 5.2.1, Ranger, Hunter): "Whenever you finish a Short or Long Rest, you
-- can change the option you chose." `take_<option>` swaps the option the Hunter has for the
-- other. It costs the change a rest gives back and is offered out of a fight only, so a
-- Hunter changes it between a rest and the next fight.

local OPTIONS = {
    colossus_slayer = "nat20_core::effect.ranger.hunter.colossus_slayer",
    horde_breaker = "nat20_core::effect.ranger.hunter.horde_breaker",
}

local function option(action_id)
    return string.match(action_id, "action%.ranger%.hunter%.take_([%a_]+)$")
end

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    local wanted = OPTIONS[option(action_id)]
    if engine_state:in_combat(entity) then
        return "You change your Hunter's Prey after a rest, not in a fight"
    end
    if engine_state:has_effect(entity, wanted) then
        return "That is your Hunter's Prey already"
    end
end

---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    local actor = action.actor
    local wanted = OPTIONS[option(action.action_id)]
    for _, effect in pairs(OPTIONS) do
        engine_state:remove_effect(actor, effect)
    end
    engine_state:apply_effect(actor, actor, wanted, wanted, nil)
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
