-- Bubble Wand (A5E System Reference Document, CC-BY-4.0, see NOTICE.md): "The
-- bubble persists for 1 minute or until you are hit with an attack, at which
-- point it bursts with a loud 'pop'."

--- An attack roll that hits the creature in the bubble
---@type EventFilterFn
local function event_filter(event, applier, target)
    local actor, d20_result, d20_dc = event:as_d20_check_performed()
    if not (actor and d20_result and d20_dc) or not d20_result.kind:attack_roll() then
        return false
    end
    return d20_dc.target == target and d20_result:is_success(d20_dc)
end

return {
    event_filter = event_filter,
}
