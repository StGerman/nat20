local common = require("effects.extra_attack_common")

local extra_attack_action_hook = common.action_hook(3, "nat20_core::effect.fighter.three_extra_attacks")

---@type ActionHookFn
local function action_hook(engine_state, action)
    extra_attack_action_hook(engine_state, action)
end

---@type ResourceCostHookFn
local function resource_cost_hook(engine_state, entity, action, cost)
    common.resource_cost_hook(engine_state, entity, action, cost)
end

---@type TurnStartHookFn
local function turn_start_hook(engine_state, entity)
    common.turn_start_hook(engine_state, entity)
end

return {
    action_hook = action_hook,
    resource_cost_hook = resource_cost_hook,
    turn_start_hook = turn_start_hook,
}
