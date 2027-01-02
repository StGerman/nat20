-- Pipes of the Sewers (SRD 5.2.1, Magic Items): "If you play the pipes as a Magic
-- action, you can take a Bonus Action to expend 1 to 3 charges".

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if not engine_state:has_effect(entity, "nat20_core::effect.item.pipes_of_the_sewers_playing") then
        return "The pipes have to be playing"
    end
end

return {
    action_usability = action_usability,
}
