-- Unliving Rune (A5E System Reference Document, CC-BY-4.0, see NOTICE.md): "When placing the rune,
-- you can feed it a portion of your life force by spending hit points."
local SPENT = 10

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if engine_state:hp_current(entity) <= SPENT then
        return "You don't have that many Hit Points to spare"
    end
end

---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    engine_state:lose_hit_points(action.actor, SPENT)
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
