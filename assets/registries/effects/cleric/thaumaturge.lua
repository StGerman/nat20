-- Thaumaturge (SRD 5.2.1, Cleric's Divine Order): "a bonus to your Intelligence (Arcana or
-- Religion) checks. The bonus equals your Wisdom modifier (minimum of +1)."

local SOURCE = "nat20_core::effect.cleric.thaumaturge"

---@type D20CheckHookFn
local function d20_check_hook(engine_state, entity, check)
    local skill = check.kind:skill()
    if skill ~= "arcana" and skill ~= "religion" then
        return
    end
    -- Arcana and Religion are Intelligence checks, unless something makes them another's
    if check.ability ~= nil and check.ability ~= "intelligence" then
        return
    end
    local wisdom = engine_state:ability_modifier(entity, "wisdom").total
    check:add_modifier(tostring(math.max(1, wisdom)), SOURCE)
end

return {
    d20_check_hook = d20_check_hook,
}
