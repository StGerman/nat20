-- Figurine of Shared Affliction (A5E System Reference Document, CC-BY-4.0, see
-- NOTICE.md): "When you would be reduced to 0 hit points, you can use your reaction
-- to relive the last memory of the healer who created the totem [...] for the next
-- minute you have advantage on death saves. The figurine [...] forever losing its
-- magic."
local FIGURINE = "nat20_core::effect.item.figurine_of_shared_affliction"
local USES = "nat20_core::resource.item.figurine_of_shared_affliction"
local REACTION = "nat20_core::resource.reaction"
local MEMORY = "nat20_core::effect.item.healers_last_memory"

---@type PreDeathHookFn
local function pre_death_hook(engine_state, victim, killer, applier)
    -- Another feature (Relentless Endurance) may already have saved them
    if engine_state:hp_current(victim) > 0 then
        return
    end
    if not engine_state:can_afford_resource(victim, REACTION, 1)
        or not engine_state:spend_resource(victim, USES, 1) then
        return
    end
    engine_state:spend_resource(victim, REACTION, 1)
    -- Laid permanent: a creature that falls loses its timed effects as it falls
    engine_state:apply_effect(victim, victim, MEMORY, FIGURINE, nil)
end

return {
    pre_death_hook = pre_death_hook,
}
