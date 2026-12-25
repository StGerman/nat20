-- Pearl of Power (SRD 5.2.1, Magic Items): a Magic action regains one expended
-- spell slot of level 3 or lower. The highest such slot comes back.

local SLOT = "nat20_core::resource.spell_slot"

local function highest_expended(engine_state, entity)
    for level = 3, 1, -1 do
        if engine_state:expended_resource(entity, SLOT, level) > 0 then
            return level
        end
    end
    return nil
end

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if highest_expended(engine_state, entity) == nil then
        return "No spell slot of level 3 or lower is expended"
    end
end

---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    local level = highest_expended(engine_state, action.actor)
    if level ~= nil then
        engine_state:restore_resource(action.actor, SLOT, level .. ":1")
    end
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
