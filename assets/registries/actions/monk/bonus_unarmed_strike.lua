-- Martial Arts (SRD 5.2.1, Monk level 1): "while you are unarmed or wielding only Monk
-- weapons and you aren't wearing armor or wielding a Shield"
---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if not engine_state:martial_arts(entity) then
        return "Martial Arts needs Monk weapons or none, no armor and no Shield"
    end
end

return {
    action_usability = action_usability,
}
