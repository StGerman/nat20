-- Fast Hands (SRD 5.2.1, Thief level 3): "Use an Object. Take the Utilize action, or take the
-- Magic action to use a magic item that requires that action", as a Bonus Action. Every
-- `action.item.*` that costs the Action is one of the two, but for the ones below, and so is a
-- spell cast from a magic item.

local ACTION = "nat20_core::resource.action"
local BONUS_ACTION = "nat20_core::resource.bonus_action"
local ITEM = "nat20_core::action.item."

-- What replaces an attack of the Attack action, and a check to break free
local NOT_AN_OBJECT_USED = {
    ["nat20_core::action.item.free_from_net"] = true,
    ["nat20_core::action.item.javelin_of_lightning_bolt"] = true,
    ["nat20_core::action.item.strike_with_torch"] = true,
    ["nat20_core::action.item.throw_acid"] = true,
    ["nat20_core::action.item.throw_alchemists_fire"] = true,
    ["nat20_core::action.item.throw_flash_bomb"] = true,
    ["nat20_core::action.item.throw_holy_water"] = true,
    ["nat20_core::action.item.throw_net"] = true,
    ["nat20_core::action.item.throw_oil"] = true,
    ["nat20_core::action.item.throw_tanglefoot_bag"] = true,
}

---@type ResourceCostHookFn
local function resource_cost_hook(engine_state, entity, action, cost)
    local uses_object = string.sub(action.action_id, 1, #ITEM) == ITEM
        and not NOT_AN_OBJECT_USED[action.action_id]
    if not uses_object and not action.action_context:casts_from_item() then
        return
    end
    if cost:costs_resource(ACTION) and engine_state:can_afford_resource(entity, BONUS_ACTION, "1") then
        cost:replace_resource(ACTION, BONUS_ACTION, "1")
    end
end

return {
    resource_cost_hook = resource_cost_hook,
}
