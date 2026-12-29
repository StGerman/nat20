-- Sacred Weapon (SRD 5.2.1): "When you take the Attack action ... one Melee weapon that you are
-- holding"
---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    return engine_state:sacred_weapon_refusal(entity)
end

return {
    action_usability = action_usability,
}
