local LAY_ON_HANDS = "nat20_core::resource.paladin.lay_on_hands"

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if not engine_state:can_afford_resource(entity, LAY_ON_HANDS, "5") then
        return "Ending the Poisoned condition takes 5 Hit Points from the pool"
    end
end

---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    engine_state:spend_resource(action.actor, LAY_ON_HANDS, "5")
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
