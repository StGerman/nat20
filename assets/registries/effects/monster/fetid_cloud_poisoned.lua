-- Dretch, Fetid Cloud (SRD 5.2.1, CC-BY-4.0): while Poisoned, the creature can
-- take either an action or a Bonus Action on its turn, not both, and it can't
-- take Reactions. A cost the creature can never pay (two of a resource it has
-- one of) makes the action unusable.

local POISONED = "nat20_core::effect.condition.poisoned"
local ACTION = "nat20_core::resource.action"
local BONUS_ACTION = "nat20_core::resource.bonus_action"
local REACTION = "nat20_core::resource.reaction"

---@type ResourceCostHookFn
local function resource_cost_hook(engine_state, entity, action, cost)
    -- A creature immune to Poisoned was left without it, and so without this
    if not engine_state:has_effect(entity, POISONED) then
        return
    end
    if cost:costs_resource(REACTION) then
        cost:replace_resource(REACTION, REACTION, "2")
    end
    -- The action is spent: no Bonus Action this turn, and the other way round
    if cost:costs_resource(BONUS_ACTION) and not engine_state:can_afford_resource(entity, ACTION, "1") then
        cost:replace_resource(BONUS_ACTION, BONUS_ACTION, "2")
    end
    if cost:costs_resource(ACTION) and not engine_state:can_afford_resource(entity, BONUS_ACTION, "1") then
        cost:replace_resource(ACTION, ACTION, "2")
    end
end

return {
    resource_cost_hook = resource_cost_hook,
}
