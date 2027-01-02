-- Regeneration (SRD 5.2.1, Troll Limb): "The limb regains 5 Hit Points at the start of
-- each of its turns. If the limb takes Acid or Fire damage, this trait doesn't function
-- on the limb's next turn." The effect's `damage_lays` sears it.
local REGENERATION = "nat20_core::effect.monster.troll_limb_regeneration"
local SEARED = "nat20_core::effect.monster.troll_limb_seared"

---@type TurnStartHookFn
local function turn_start_hook(engine_state, entity)
    if engine_state:has_effect(entity, SEARED) then
        engine_state:remove_effect(entity, SEARED)
    else
        engine_state:heal(entity, { [REGENERATION] = "5" })
    end
end

return {
    turn_start_hook = turn_start_hook,
}
