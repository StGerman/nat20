--- A 1 on the kept d20 is rolled again, and the new die stands. With Advantage or
--- Disadvantage only that one die is rolled again
---@type D20CheckResultHookFn
local function d20_result_hook(engine_state, entity, result)
    if result.selected_roll == 1 then
        result:reroll_die_showing(1)
    end
end

return {
    d20_result_hook = d20_result_hook,
}
