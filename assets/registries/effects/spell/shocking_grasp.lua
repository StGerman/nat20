--- Only Opportunity Attacks are blocked, not reactions in general
---@type ActionUsabilityHookFn
local function action_usability_hook(engine_state, entity, action_id, context)
    if action_id == "nat20_core::action.opportunity_attack" then
        return "Shocked: cannot make Opportunity Attacks"
    end
end

return {
    action_usability_hook = action_usability_hook,
}
