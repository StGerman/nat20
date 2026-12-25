-- Font of Magic (SRD 5.2.1, Sorcerer level 2): a spell slot becomes Sorcery Points
-- (`convert_spell_slot_<level>`, no action), and Sorcery Points a spell slot
-- (`create_spell_slot_<level>`, a Bonus Action; the points are the action's cost).
-- A created slot is the effect `created_spell_slot_<level>`: one more slot of that
-- level, above the maximum too, until a Long Rest

local SLOT = "nat20_core::resource.spell_slot"
local POINTS = "nat20_core::resource.sorcerer.sorcery_points"
local SORCERER = "nat20_core::class.sorcerer"
local CREATED = "nat20_core::effect.sorcerer.created_spell_slot_"

-- The lowest Sorcerer level that can create a slot of each level
local CREATE_FROM = { 2, 3, 5, 7, 9 }

local function parse(action_id)
    local kind, level = string.match(action_id, "action%.sorcerer%.(%a+)_spell_slot_(%d)$")
    return kind, tonumber(level)
end

---@type ActionUsabilityFn
local function action_usability(engine_state, entity, action_id, context)
    local kind, level = parse(action_id)
    if kind == "convert" then
        if not engine_state:can_afford_resource(entity, SLOT, level .. ":1") then
            return "No unspent spell slot of level " .. level
        end
        if engine_state:expended_resource(entity, POINTS) == 0 then
            return "Your Sorcery Points are full"
        end
    elseif kind == "create" then
        if engine_state:class_level(entity, SORCERER) < CREATE_FROM[level] then
            return "Your Sorcerer level is too low to create a level " .. level .. " slot"
        end
    end
end

---@type ActionPayloadFn
local function action_payload(engine_state, action, target, resolution)
    local kind, level = parse(action.action_id)
    local actor = action.actor
    if kind == "convert" then
        if engine_state:spend_resource(actor, SLOT, level .. ":1") then
            engine_state:restore_resource(actor, POINTS, level)
        end
    elseif kind == "create" then
        engine_state:apply_effect(actor, actor, CREATED .. level, CREATED .. level, nil)
    end
end

return {
    action_usability = action_usability,
    action_payload = action_payload,
}
