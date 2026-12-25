-- Box of Bees (A5E System Reference Document, CC-BY-4.0, see NOTICE.md): "A
-- creature harassed by the bee must succeed on a DC 5 Constitution saving throw at
-- the start of each of its turns for 1 minute. On a failure, the creature makes its
-- next attack roll or ability check with disadvantage."
local BEE = "nat20_core::effect.item.bee"
local STING = "nat20_core::effect.item.bee_sting"

---@type TurnStartHookFn
local function turn_start_hook(engine_state, entity)
    engine_state:saving_throw(entity, "constitution", { [BEE] = 5 }, function(engine_state, success, result)
        if not success then
            engine_state:apply_effect_for_turns(entity, entity, STING, 1, BEE, nil, nil)
        end
    end)
end

return {
    turn_start_hook = turn_start_hook,
}
