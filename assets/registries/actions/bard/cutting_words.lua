-- Cutting Words (SRD 5.2.1, College of Lore): "When a creature that you can see
-- within 60 feet of yourself makes a damage roll or succeeds on an ability check
-- or attack roll, you can take a Reaction to expend one use of your Bardic
-- Inspiration; roll your Bardic Inspiration die, and subtract the number rolled
-- from the creature's roll". Not offered on a friend's roll: an ally's success
-- is not one a bard would turn.

local SOURCE = "nat20_core::action.bard.cutting_words"
-- The Bardic Inspiration die up to level 4
local DIE = "1d6"

---@param engine_state EngineState
---@param reactor ScriptEntity
---@param actor ScriptEntity
---@return boolean
local function a_foe_in_sight(engine_state, reactor, actor)
    if actor == reactor then
        return false
    end
    local distance = engine_state:distance_ft(reactor, actor)
    return distance ~= nil
        and distance <= 60
        and engine_state:attitude(reactor, actor) ~= "friendly"
        and engine_state:can_see(reactor, actor)
end

---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local actor, d20_result, d20_dc = event:as_d20_check_performed()
    if actor and d20_result and d20_dc then
        -- An ability check or an attack roll, not a saving throw
        if d20_result.kind:saving_throw() then
            return false
        end
        return d20_result:is_success(d20_dc) and a_foe_in_sight(engine_state, reactor, actor)
    end

    local damage_actor = event:as_damage_roll_performed()
    if damage_actor then
        return a_foe_in_sight(engine_state, reactor, damage_actor)
    end

    return false
end

---@type ReactionBodyFn
local function reaction_body(engine_state, reaction, event)
    event:with_d20_check(function(result, dc)
        result:subtract_dice(DIE, SOURCE)
    end)
    event:with_damage_roll(function(damage_roll)
        damage_roll:reduce(DIE, 0, SOURCE)
    end)
end

return {
    reaction_trigger = reaction_trigger,
    reaction_body = reaction_body,
}
