local HILLS_TUMBLE = "nat20_core::effect.goliath.hills_tumble"
local USES = "nat20_core::resource.goliath.giant_ancestry"
local PRONE = "nat20_core::effect.condition.prone"

-- Sizes Hill's Tumble can knock down
local LARGE_OR_SMALLER = {
    tiny = true,
    small = true,
    medium = true,
    large = true,
}

--- A damaging attack hit on a Large or smaller creature knocks it Prone, while uses last
---@type ActionResultHookFn
local function action_result_hook(engine_state, action, result)
    local resolution = result:resolution()
    if not resolution or not resolution:is_attack_roll() or not resolution:is_success() then
        return
    end
    if #result:damage() == 0 then
        return
    end

    local target = result.target
    if not LARGE_OR_SMALLER[engine_state:size(target)] or engine_state:has_effect(target, PRONE) then
        return
    end
    if not engine_state:spend_resource(action.actor, USES, 1) then
        return
    end

    engine_state:apply_effect(action.actor, target, PRONE, HILLS_TUMBLE, action.action_context)
end

return {
    action_result_hook = action_result_hook,
}
