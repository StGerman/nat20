-- Uncanny Metabolism (SRD 5.2.1, Monk level 2): "When you roll Initiative, you can regain
-- all expended Focus Points", offered on her first turn of the fight

local FOCUS = "nat20_core::resource.monk.focus_point"

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if not engine_state:first_turn_of_fight(entity) then
        return "Only as a fight starts, on your first turn"
    end
    if
        engine_state:expended_resource(entity, FOCUS) == 0
        and engine_state:hp_current(entity) == engine_state:hp_max(entity)
    then
        return "No Focus Point is spent and no Hit Points are lost"
    end
end

---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    local spent = engine_state:expended_resource(action.actor, FOCUS)
    if spent > 0 then
        engine_state:restore_resource(action.actor, FOCUS, spent)
    end
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
