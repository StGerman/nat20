-- Pact of the Blade (SRD 5.2.1, Eldritch Invocation): a Bonus Action that conjures a Simple
-- or Martial Melee weapon into the Warlock's hand, one variant for each, or bonds the magic
-- weapon she holds (the variant "held"). The bond itself, its proficiency, Charisma and
-- damage type are in Rust (systems/invocations.rs)

local HELD = "nat20_core::variant.pact_of_the_blade.held"
local PREFIX = "nat20_core::variant.pact_of_the_blade."

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    if not engine_state:pact_weapon_bondable(entity) then
        return "No magic Simple or Martial melee weapon in hand"
    end
end

---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    local variant = action.variant
    if variant == nil then
        return
    end
    if variant == HELD then
        engine_state:bond_pact_weapon(action.actor, nil)
        return
    end
    local weapon = string.sub(variant, #PREFIX + 1)
    engine_state:bond_pact_weapon(action.actor, "nat20_core::item." .. weapon)
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
