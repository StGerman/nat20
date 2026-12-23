-- How many Hit Points a use of Lay On Hands restores, shared by the healing hook
-- that restores them and the payload that draws them from the pool. Consumed via
-- `require("effects.paladin.lay_on_hands_common")`.

local M = {}

M.ACTION_ID = "nat20_core::action.paladin.lay_on_hands"
M.RESOURCE_ID = "nat20_core::resource.paladin.lay_on_hands"

local CHOSEN = {
    ["nat20_core::variant.lay_on_hands.full"] = math.huge,
    ["nat20_core::variant.lay_on_hands.five"] = 5,
    ["nat20_core::variant.lay_on_hands.one"] = 1,
}

---@param engine_state EngineState
---@param action ActionData
---@param target ScriptEntity
---@return integer
function M.amount(engine_state, action, target)
    local missing = engine_state:hp_max(target) - engine_state:hp_current(target)
    local most = math.min(CHOSEN[action.variant] or 0, missing)
    local amount = 0
    while amount < most
        and engine_state:can_afford_resource(action.actor, M.RESOURCE_ID, tostring(amount + 1))
    do
        amount = amount + 1
    end
    return amount
end

return M
