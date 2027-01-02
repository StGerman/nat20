local BLOOD_FRENZY = "nat20_core::effect.monster.blood_frenzy"

--- Advantage against a creature that is missing any of its Hit Points
---@type D20CheckHookFn
local function d20_check_hook(engine_state, entity, check)
    local target = check.target
    if target == nil or not check.kind:attack_roll() then
        return
    end
    if engine_state:hp_current(target) < engine_state:hp_max(target) then
        check:add_advantage("advantage", BLOOD_FRENZY)
    end
end

return {
    d20_check_hook = d20_check_hook,
}
