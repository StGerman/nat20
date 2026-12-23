local lay_on_hands = require("effects.paladin.lay_on_hands_common")

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if not engine_state:can_afford_resource(entity, lay_on_hands.RESOURCE_ID, "1") then
        return "The pool of Lay On Hands is empty"
    end
end

-- Draws from the pool what the healing after it in the same payload restores
---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    local amount = lay_on_hands.amount(engine_state, action, target)
    if amount > 0 then
        engine_state:spend_resource(action.actor, lay_on_hands.RESOURCE_ID, tostring(amount))
    end
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
