-- Arcane Recovery (SRD 5.2.1, Wizard level 1): "When you finish a Short Rest, you can choose
-- expended spell slots to recover. The spell slots can have a combined level equal to no
-- more than half your Wizard level (round up), and none of the slots can be level 6 or
-- higher." Once until a Long Rest. The choice is made for her: the highest spent slots that
-- fit, at the first Short Rest that finds one spent.

local SLOT = "nat20_core::resource.spell_slot"
local USE = "nat20_core::resource.wizard.arcane_recovery"
local WIZARD = "nat20_core::class.wizard"

---@type RestHookFn
local function rest_hook(engine_state, entity, kind)
    if kind ~= "short" then
        return
    end
    if not engine_state:can_afford_resource(entity, USE, 1) then
        return
    end
    local budget = math.ceil(engine_state:class_level(entity, WIZARD) / 2)
    local regained = 0
    for level = math.min(5, budget), 1, -1 do
        while budget >= level and engine_state:expended_resource(entity, SLOT, level) > 0 do
            engine_state:restore_resource(entity, SLOT, level .. ":1")
            budget = budget - level
            regained = regained + 1
        end
    end
    if regained > 0 then
        engine_state:spend_resource(entity, USE, 1)
    end
end

return {
    rest_hook = rest_hook,
}
