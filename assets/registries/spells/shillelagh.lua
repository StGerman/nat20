-- Shillelagh (SRD 5.2.1): "A Club or Quarterstaff you are holding"
---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if not engine_state:holds_club_or_staff(entity) then
        return "You hold no Club or Quarterstaff"
    end
end

return {
    action_usability = action_usability,
}
