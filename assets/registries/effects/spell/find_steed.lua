-- Otherworldly Steed (SRD 5.2.1, CC-BY-4.0): the numbers its block reads from the spell.
local BLOCK = "nat20_core::effect.spell.find_steed"
local FRIGHTENED = "nat20_core::effect.condition.frightened"

---@return integer? level
---@return integer? bonus
local function behind(engine_state, entity)
    for _, kind in ipairs({ "celestial", "fey", "fiend" }) do
        local level, bonus = engine_state:attack_behind(entity, BLOCK .. "_" .. kind)
        if level then
            return level, bonus
        end
    end
end

--- "AC 10 + 1 per spell level", where a creature's own is 10 + its Dexterity modifier of 1.
--- In barding it has the armor's
---@type ArmorClassHookFn
local function armor_class_hook(engine_state, entity, modifiers)
    local armor = engine_state:armor_type(entity)
    if armor ~= nil and armor ~= "None" and armor ~= "Clothing" then
        return
    end
    local level = behind(engine_state, entity)
    if level then
        modifiers:add_modifier(BLOCK, level - 1)
    end
end

--- "Bonus equals your spell attack modifier"
---@type D20CheckHookFn
local function d20_check_hook(engine_state, entity, check)
    local _, bonus = behind(engine_state, entity)
    if bonus then
        check:add_modifier(tostring(bonus), BLOCK)
    end
end

--- "Hit: 1d8 plus the spell's level"
---@type DamageRollHookFn
local function damage_roll_hook(engine_state, entity, damage_roll, action, resolution)
    local level = behind(engine_state, entity)
    local component = damage_roll.components[1]
    if level and component and action.action_context:is_melee_attack() then
        damage_roll:add_damage(tostring(level), component.damage_type, BLOCK)
    end
end

--- Fell Glare: "until the end of your next turn", and "you" are the steed's caster. The end of
--- the turn they are on is not it: a steed with its rider up glares on theirs
---@type EffectLifetimeHookFn
local function effect_lifetime_hook(engine_state, applier, target, effect_id, lifetime)
    if effect_id ~= FRIGHTENED then
        return
    end
    local caster = engine_state:caller_of(applier)
    if caster then
        lifetime:set_turns_of(caster, engine_state:is_turn_of(caster) and 2 or 1)
    end
end

return {
    armor_class_hook = armor_class_hook,
    d20_check_hook = d20_check_hook,
    damage_roll_hook = damage_roll_hook,
    effect_lifetime_hook = effect_lifetime_hook,
}
