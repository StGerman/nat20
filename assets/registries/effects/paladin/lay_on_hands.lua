local lay_on_hands = require("effects.paladin.lay_on_hands_common")

---@type HealingHookFn
local function healing_hook(engine_state, healer, target, action, healing)
    if action.action_id ~= lay_on_hands.ACTION_ID then
        return
    end

    healing:add_modifier(
        "nat20_core::effect.paladin.lay_on_hands",
        tostring(lay_on_hands.amount(engine_state, action, target))
    )
end

return {
    healing_hook = healing_hook,
}
