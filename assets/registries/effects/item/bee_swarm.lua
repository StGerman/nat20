-- Box of Bees (A5E System Reference Document, CC-BY-4.0, see NOTICE.md): "A
-- creature attacked by the bees must succeed on a DC 10 Constitution saving throw
-- at the start of each of its turns for 1 minute. On a failure, the creature takes
-- 1 point of damage and has disadvantage on attack rolls and ability checks for 1
-- round."
local SWARM = "nat20_core::effect.item.bee_swarm"
local STINGS = "nat20_core::effect.item.bee_stings"

---@type TurnStartHookFn
local function turn_start_hook(engine_state, entity)
    engine_state:saving_throw(entity, "constitution", { [SWARM] = 10 }, function(engine_state, success, result)
        if not success then
            engine_state:take_damage(entity, "1", "piercing", SWARM)
            engine_state:apply_effect_for_turns(entity, entity, STINGS, 1, SWARM, nil, nil)
        end
    end)
end

return {
    turn_start_hook = turn_start_hook,
}
