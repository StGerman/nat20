-- Circle of the Land Spells (SRD 5.2.1, Druid level 3): "Whenever you finish a Long Rest,
-- choose one type of land". `take_<land>` puts the land wanted in the place of the one the
-- Druid has. It costs the change a Long Rest gives back and is offered out of a fight only, so
-- she changes it between a Long Rest and the next fight.

local PREFIX = "nat20_core::effect.druid.circle_of_the_land."
local LANDS = { "arid", "polar", "temperate", "tropical" }

local function land(action_id)
    return PREFIX .. string.match(action_id, "take_([%a]+)$")
end

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if engine_state:in_combat(entity) then
        return "You change your land after a Long Rest, not in a fight"
    end
    if engine_state:has_effect(entity, land(action_id)) then
        return "That is your land already"
    end
end

---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    local actor = action.actor
    local wanted = land(action.action_id)
    for _, name in ipairs(LANDS) do
        engine_state:remove_effect(actor, PREFIX .. name)
    end
    engine_state:apply_effect(actor, actor, wanted, wanted, nil)
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
