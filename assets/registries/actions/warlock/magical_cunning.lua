-- Magical Cunning (SRD 5.2.1, Warlock level 2): "you regain expended Pact Magic spell
-- slots but no more than a number equal to half your maximum (round up)". The rite lasts
-- 1 minute, so it is refused in a fight; outside one it is made at once. Pact Magic's
-- slots are all of one level, which the Warlock level gives

local PACT = "nat20_core::resource.warlock.pact_magic_spell_slot"
local WARLOCK = "nat20_core::class.warlock"

-- The Pact Magic table: the slots' level and how many, by Warlock level
local function pact(level)
    local slot_level = math.min(5, math.floor((level + 1) / 2))
    local slots = 1
    if level >= 17 then
        slots = 4
    elseif level >= 11 then
        slots = 3
    elseif level >= 2 then
        slots = 2
    end
    return slot_level, slots
end

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if engine_state:in_combat(entity) then
        return "The rite takes a minute: not in a fight"
    end
    local slot_level = pact(engine_state:class_level(entity, WARLOCK))
    if engine_state:expended_resource(entity, PACT, slot_level) == 0 then
        return "No Pact Magic slot is spent"
    end
end

---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    local actor = action.actor
    local slot_level, slots = pact(engine_state:class_level(actor, WARLOCK))
    local spent = engine_state:expended_resource(actor, PACT, slot_level)
    local regained = math.min(spent, math.ceil(slots / 2))
    if regained > 0 then
        engine_state:restore_resource(actor, PACT, slot_level .. ":" .. regained)
    end
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
