-- Deflect Attacks (SRD 5.2.1, Monk level 3): "When an attack roll hits you and
-- its damage includes Bludgeoning, Piercing, or Slashing damage, you can take a
-- Reaction to reduce the attack's total damage against you. The reduction equals
-- 1d10 plus your Dexterity modifier and Monk level." The type of the damage is
-- kept for the redirect (effects/monk/deflect_attacks.lua).

local SOURCE = "nat20_core::action.monk.deflect_attacks"
local REDIRECTED_TYPE = "nat20_core::monk.deflected_damage_type"
local DEFLECTED = { bludgeoning = true, piercing = true, slashing = true }

---@param engine_state EngineState
---@param reactor ScriptEntity
---@param event Event
---@return boolean
local function attack_hits_reactor(engine_state, reactor, event)
    local attack = engine_state:event_action(event)
    if attack == nil or not attack.action_context:is_attack_action() then
        return false
    end
    for _, target in ipairs(attack.targets or {}) do
        if target == reactor then
            return true
        end
    end
    return false
end

---@type ReactionTriggerFn
local function reaction_trigger(engine_state, reactor, event)
    local actor, damage_roll = event:as_damage_roll_performed()
    -- An attack rolls damage only when it hits
    if actor == nil or actor == reactor or damage_roll == nil then
        return false
    end
    local deflected = false
    for _, component in ipairs(damage_roll.components) do
        if DEFLECTED[component.damage_type] then
            deflected = true
        end
    end
    return deflected and attack_hits_reactor(engine_state, reactor, event)
end

---@type ReactionBodyFn
local function reaction_body(engine_state, reaction, event)
    local bonus = engine_state:ability_modifier(reaction.actor, "dexterity").total
        + engine_state:class_level(reaction.actor, "nat20_core::class.monk")
    event:with_damage_roll(function(damage_roll)
        damage_roll:reduce("1d10", bonus, SOURCE)
        for _, component in ipairs(damage_roll.components) do
            if DEFLECTED[component.damage_type] then
                engine_state:scratchpad_set(reaction.actor, REDIRECTED_TYPE, component.damage_type)
                return
            end
        end
    end)
end

return {
    reaction_trigger = reaction_trigger,
    reaction_body = reaction_body,
}
