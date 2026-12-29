-- Torch (SRD 5.2.1, Adventuring Gear): it strikes with its fire, so only a lit one does
local LIT = "nat20_core::effect.light.torch"

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if not engine_state:has_effect(entity, LIT) then
        return "the Torch is not lit"
    end
end

return {
    action_usability = action_usability,
}
