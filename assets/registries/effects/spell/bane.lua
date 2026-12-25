local BANE = "nat20_core::effect.spell.bane"

--- "the target must subtract 1d4 from the attack roll or save"
---@type D20CheckResultHookFn
local function d20_result_hook(engine_state, entity, result)
    result:subtract_dice("1d4", BANE)
end

return {
    d20_result_hook = d20_result_hook,
}
