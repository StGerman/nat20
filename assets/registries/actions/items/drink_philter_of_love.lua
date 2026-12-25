-- Philter of Love (SRD 5.2.1, Magic Items): "The next time you see a creature
-- within 10 minutes after drinking this philter, you are charmed by that creature
-- and have the Charmed condition for 1 hour." The drinker names that creature as
-- the action's target; the drinker is charmed by it, for 600 rounds.

local CHARMED = "nat20_core::effect.condition.charmed"
local PHILTER = "nat20_core::effect.item.philter_of_love"
local HOUR_IN_ROUNDS = 600

---@type ActionPayloadFn
local function action_payload(engine_state, action, target)
    engine_state:apply_effect_for_turns(
        target,
        action.actor,
        CHARMED,
        HOUR_IN_ROUNDS,
        PHILTER,
        action.action_context
    )
end

return {
    action_payload = action_payload,
}
