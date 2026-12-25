-- Flurry of Blows (SRD 5.2.1, Monk level 2): "You can expend 1 Focus Point to make two
-- Unarmed Strikes as a Bonus Action." The first strike pays for both and leaves a charge;
-- the second costs the charge alone. A charge not used by the start of her next turn lapses.
-- The Warrior of the Open Hand's strikes with a rider are the same Flurry, so the two
-- actions share the charge.

local BONUS_ACTION = "nat20_core::resource.bonus_action"
local FOCUS = "nat20_core::resource.monk.focus_point"
local STRIKE = "nat20_core::resource.monk.flurry_strike"
local SOURCE = "nat20_core::effect.monk.monks_focus"
local FLURRY = {
    ["nat20_core::action.monk.flurry_of_blows"] = true,
    ["nat20_core::action.monk.open_hand_technique"] = true,
}

---@type ActionHookFn
local function action_hook(engine_state, action)
    if FLURRY[action.action_id] and action:costs_resource(BONUS_ACTION) then
        engine_state:add_resource(action.actor, STRIKE, "1", SOURCE)
    end
end

---@type ResourceCostHookFn
local function resource_cost_hook(engine_state, entity, action, cost)
    if FLURRY[action.action_id] and engine_state:can_afford_resource(entity, STRIKE, "1") then
        cost:replace_resource(BONUS_ACTION, STRIKE, "1")
        cost:remove_resource(FOCUS)
    end
end

---@type TurnStartHookFn
local function turn_start_hook(engine_state, entity)
    engine_state:remove_resource(entity, STRIKE)
end

return {
    action_hook = action_hook,
    resource_cost_hook = resource_cost_hook,
    turn_start_hook = turn_start_hook,
}
