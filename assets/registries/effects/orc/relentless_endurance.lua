local USES = "nat20_core::resource.orc.relentless_endurance"
local EFFECT = "nat20_core::effect.orc.relentless_endurance"

--- Reduced to 0 Hit Points, the orc drops to 1 instead, once per Long Rest
---@type PreDeathHookFn
local function pre_death_hook(engine_state, victim, killer, applier)
    if engine_state:spend_resource(victim, USES, 1) then
        engine_state:heal(victim, { [EFFECT] = "1" })
    end
end

return {
    pre_death_hook = pre_death_hook,
}
