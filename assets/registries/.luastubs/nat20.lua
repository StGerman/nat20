---@meta
-- Type stubs for the nat20-rs Lua scripting API.
-- This file is consumed by lua-language-server (sumneko Lua extension) to
-- provide autocomplete, hover, and diagnostics for scripts under
-- assets/registries/. It is never executed at runtime — keep declarations in
-- sync with the UserData impls in core/src/scripts/lua/lua_types.rs.

---@class ScriptEntity
---@field id integer

------------------------------------------------------------
-- Damage
------------------------------------------------------------

---@class DamageComponent
---@field damage_type string
---@field damage ModifierMap
local DamageComponent = {}

---@class DamageRoll
---@field components DamageComponent[]
local DamageRoll = {}

---@param dice string         -- e.g. "1d6"
---@param damage_type string  -- e.g. "necrotic", "fire"
---@param source string       -- e.g. "nat20_core::action.spell.hex"
function DamageRoll:add_damage(dice, damage_type, source) end

--- Makes all of the roll's damage one type (Deflect Attacks: "The damage is the same type dealt
--- by the attack").
---@param damage_type string  -- e.g. "piercing"
function DamageRoll:set_damage_type(damage_type) end

---@class DamageComponentResult
---@field damage_type string
---@field result ModifierResult
local DamageComponentResult = {}

---@class DamageRollResult
---@field components DamageComponentResult[]
local DamageRollResult = {}
---@param min integer
function DamageRollResult:clamp_damage_dice_min(min) end

---@param dice string         -- e.g. "1d6"
---@param damage_type string  -- e.g. "necrotic", "fire"
---@param source string       -- e.g. "nat20_core::action.spell.hex"
function DamageRollResult:add_damage(dice, damage_type, source) end

--- Roll `dice`, add `bonus`, and take that much off the damage, from the first component on,
--- none below 0; each part taken is recorded on its component from `source`, and the dice in
--- the roll's `reductions`
---@param dice string    -- e.g. "1d10"
---@param bonus integer  -- e.g. the reactor's Dexterity modifier
---@param source string  -- e.g. "nat20_core::effect.item.gloves_of_missile_snaring"
---@param floor? integer -- what the whole damage is left at the least, 0 when not given
---@return integer -- how much was taken off
function DamageRollResult:reduce(dice, bonus, source, floor) end

--- Roll the first component's base dice (a weapon's damage dice) again and keep the higher roll
---@return boolean -- true if the new roll was kept
function DamageRollResult:reroll_base_dice_keep_higher() end

---@class DamageMitigationResult
---@field total integer
local DamageMitigationResult = {}
---@param source string
function DamageMitigationResult:add_immunity(source) end

---@param damage_type string
---@return integer
function DamageMitigationResult:taken_of(damage_type) end

---@class DamageResult
local DamageResult = {}
---@return DamageRollResult?
function DamageResult:damage_roll() end

---@return DamageMitigationResult?
function DamageResult:damage_taken() end

---@return integer
function DamageResult:damage_roll_total() end

---@return integer
function DamageResult:damage_taken_total() end

------------------------------------------------------------
-- Effects
------------------------------------------------------------

---@class EffectInstance
---@field effect_id string
---@field source string
local EffectInstance = {}

---Who applied the effect, or nil if they've left the world
---@param engine_state EngineState
---@return ScriptEntity?
function EffectInstance:applier(engine_state) end

------------------------------------------------------------
-- Action context / views
------------------------------------------------------------

---@class ActionContext
local ActionContext = {}
---@return boolean
function ActionContext:is_spell() end

---@return boolean
function ActionContext:is_attack_action() end

---@return boolean
function ActionContext:is_weapon_attack() end

---@return boolean
function ActionContext:is_unarmed_attack() end

---@return boolean
function ActionContext:is_melee_attack() end

--- An attack made with a Melee weapon, thrown or not, or an Unarmed Strike
---@return boolean
function ActionContext:is_melee_weapon_or_unarmed_attack() end

---@return boolean
function ActionContext:is_ranged_attack() end

--- Whether the action casts a spell from an item: a wand's, a scroll's
---@return boolean
function ActionContext:casts_from_item() end

--- The level the spell was cast at: 0 for a cantrip, nil when the action is no spell
---@return integer?
function ActionContext:spell_level() end

---@class ActionData
---@field action_id string
---@field actor ScriptEntity
---@field action_context ActionContext
---@field targets ScriptEntity[] entity targets (points are left out)
---@field conditions ActionCondition[]
local ActionData = {}
---@param resource_id string
---@return boolean
function ActionData:costs_resource(resource_id) end

--- How many creatures the action targets
---@return integer
function ActionData:creature_target_count() end

---@class ResourceAmountMap
local ResourceAmountMap = {}
---@param resource_id string
---@return boolean
function ResourceAmountMap:costs_resource(resource_id) end

---@param from string
---@param to string
---@param new_amount string|integer
function ResourceAmountMap:replace_resource(from, to, new_amount) end

--- Takes a resource off the cost.
---@param resource_id string
function ResourceAmountMap:remove_resource(resource_id) end

---@class ActionCondition
local ActionCondition = {}
---@return boolean
function ActionCondition:is_unconditional() end

---@return boolean
function ActionCondition:is_attack_roll() end

---@return boolean
function ActionCondition:is_saving_throw() end

---@class ActionConditionResolution
local ActionConditionResolution = {}
---@return boolean
function ActionConditionResolution:is_unconditional() end

---@return boolean
function ActionConditionResolution:is_attack_roll() end

---@return boolean
function ActionConditionResolution:is_saving_throw() end

---@return boolean
function ActionConditionResolution:is_success() end

---@return boolean
function ActionConditionResolution:is_crit() end

--- The roll's net state: true only if it was made with Advantage (false when
--- Advantage and Disadvantage cancelled, and for an unconditional resolution)
---@return boolean
function ActionConditionResolution:had_advantage() end

---@return D20CheckResult|nil
function ActionConditionResolution:as_attack_roll() end

---@class ActionResult
---@field target ScriptEntity
local ActionResult = {}
---@return DamageResult[]
function ActionResult:damage() end

---@return ActionConditionResolution
function ActionResult:resolution() end

---@param effect_id string
---@return boolean
function ActionResult:has_applied_effect(effect_id) end

---@class TargetInstance
local TargetInstance = {}
---@return ScriptEntity?
function TargetInstance:entity() end

------------------------------------------------------------
-- D20
------------------------------------------------------------

---@class D20CheckKind
local D20CheckKind = {}
---@return string?
function D20CheckKind:saving_throw() end

---@return string?
function D20CheckKind:skill() end

---@return string?
function D20CheckKind:attack_roll() end

---@class D20Check
---@field kind D20CheckKind
---@field ability string?
---@field modifiers ModifierMap
---@field action_id string?
---@field target ScriptEntity? -- the creature an attack roll is made against
local D20Check = {}
---@param advantage string -- advantage/disadvantage
---@param source string
function D20Check:add_advantage(advantage, source) end

---@param source string
function D20Check:remove_advantage(source) end

---@param source string
---@return string? -- advantage/disadvantage
function D20Check:get_advantage(source) end

---@return string -- normal/advantage/disadvantage
function D20Check:roll_mode() end

--- Give up any Advantage on this roll. The entries stay in the breakdown, but stop
--- counting towards the roll mode
---@param source string
function D20Check:forgo_advantage(source) end

---@param modifier string
---@param source string
function D20Check:add_modifier(modifier, source) end

---@param source string
function D20Check:remove_modifier(source) end

---@param new_modifier string
---@param source string
function D20Check:replace_modifier(new_modifier, source) end

---@class D20CheckResult
---@field kind D20CheckKind
---@field total integer
---@field modifiers ModifierResult
---@field action_id string?
---@field selected_roll integer -- the d20 the result kept, before modifiers
local D20CheckResult = {}

---@param dc D20CheckDC
---@return boolean
function D20CheckResult:is_success(dc) end

---@param modifier string
---@param source string
function D20CheckResult:add_modifier(modifier, source) end

---@param advantage string -- advantage/disadvantage
---@param source string
function D20CheckResult:add_advantage(advantage, source) end

---@param source string
---@return string? -- advantage/disadvantage
function D20CheckResult:get_advantage(source) end

---@param bonus string
---@param source string
---@param force_use_new boolean
function D20CheckResult:reroll_bonus(bonus, source, force_use_new) end

--- Roll `dice` and take the number rolled off the total, as its own entry from `source`
--- (Cutting Words); the outcome is decided again against the new total
---@param dice string    -- e.g. "1d6"
---@param source string  -- e.g. "nat20_core::action.bard.cutting_words"
function D20CheckResult:subtract_dice(dice, source) end

--- Rolls again the one d20 that shows `face` and keeps the new die in its place; the
--- kept roll follows the roll mode, the modifiers stay. False when no die shows `face`.
---@param face integer
---@return boolean
function D20CheckResult:reroll_die_showing(face) end

---@return string -- normal/advantage/disadvantage
function D20CheckResult:roll_mode() end

---@class D20CheckDC
---@field kind D20CheckKind
---@field target ScriptEntity?
local D20CheckDC = {}

--- Errors if the check is not an attack roll.
---@param engine_state EngineState
---@param target ScriptEntity
function D20CheckDC:set_attack_target(engine_state, target) end

--- What a reaction adds to the target's Armor Class against this attack alone (Parry). Errors
--- if the check is not an attack roll.
---@param bonus integer
---@param source string  -- the reaction, e.g. "nat20_core::action.monster.parry"
function D20CheckDC:add_armor_class(bonus, source) end

------------------------------------------------------------
-- Events
------------------------------------------------------------

---@class Event
local Event = {}
---@return ScriptEntity?, D20CheckResult?, D20CheckDC?
function Event:as_d20_check_performed() end

---@param callback fun(result: D20CheckResult, dc: D20CheckDC)
function Event:with_d20_check(callback) end

--- Returns the entity that rolled the damage, and the roll
---@return ScriptEntity?, DamageRollResult?
function Event:as_damage_roll_performed() end

---@param callback fun(result: DamageRollResult)
function Event:with_damage_roll(callback) end

---@return ActionData?
function Event:as_action_requested() end

---@return ActionResult?, ScriptEntity?, string?
function Event:as_action_result() end

---Returns the entity that is moving out of reach, and the entity whose reach this
---relates to
---@return ScriptEntity?, ScriptEntity?
function Event:as_moving_out_of_reach() end

---Returns entity, item id, armor type (e.g. "Heavy", nil for non-armor) and
---whether the item was equipped or unequipped
---@return ScriptEntity?, string?, string?, boolean?
function Event:as_equipment_changed() end

---Returns the entity that picked the item up, and the item id
---@return ScriptEntity?, string?
function Event:as_item_picked_up() end

------------------------------------------------------------
-- Modifiers
------------------------------------------------------------

---@class ModifierMap
local ModifierMap = {}
---@param source string
---@param value string
function ModifierMap:add_modifier(source, value) end

---@param source string
---@return string?
function ModifierMap:get_modifier(source) end

---@class FlatModifierMap
---@field total integer
local FlatModifierMap = {}
---@param source string
---@param value integer
function FlatModifierMap:add_modifier(source, value) end

---@class Speed
local Speed = {}
---@param source string
---@param value string either a length expression ("10 feet") or a multiplier ("x2"), the same grammar as the `speed` effect modifier in JSON.
function Speed:add_modifier(source, value) end
---Adds extra movement equal to the Speed, once more for `source`: each call stacks (the Dash action).
---@param source string
function Speed:add_extra_speed(source) end

---@class ModifierResult
---@field total integer
local ModifierResult = {}
---@param source string
---@return string?
function ModifierResult:get_modifier(source) end

------------------------------------------------------------
-- EngineState
-- Functions for interacting with the world and entities
------------------------------------------------------------

---@class EngineState
local EngineState = {}

---@param entity ScriptEntity
---@param class_id string
---@return integer
function EngineState:class_level(entity, class_id) end

---@param entity ScriptEntity
---@param resource_id string
---@param amount string|integer
---@return boolean
function EngineState:can_afford_resource(entity, resource_id, amount) end

---@param entity ScriptEntity
---@param resource_id string
---@param amount string|integer
---@param source string
function EngineState:add_resource(entity, resource_id, amount, source) end

--- Spends `amount` of the resource; false, and nothing spent, if the entity can't afford it.
---@param entity ScriptEntity
---@param resource_id string
---@param amount string|integer
---@return boolean
function EngineState:spend_resource(entity, resource_id, amount) end

--- How many uses of the resource are spent: of one tier (a spell slot level) when `tier` is given, else of the whole; 0 when the entity has none.
---@param entity ScriptEntity
---@param resource_id string
---@param tier integer?
---@return integer
function EngineState:expended_resource(entity, resource_id, tier) end

--- Gives back `amount` of the resource (`"3:1"` is one 3rd-level slot), never above its maximum; false when the entity has no such resource or tier.
---@param entity ScriptEntity
---@param resource_id string
---@param amount string|integer
---@return boolean
function EngineState:restore_resource(entity, resource_id, amount) end

--- Removes the resource and every use of it the entity has left.
---@param entity ScriptEntity
---@param resource_id string
function EngineState:remove_resource(entity, resource_id) end

--- Note that the callback runs immediately and inline, before this function returns.
---@param entity ScriptEntity
---@param saving_throw string  -- "constitution" | "dexterity" | "death" | ...
---@param dc table
---@param callback fun(engine_state: EngineState, success: boolean, result: D20CheckResult)
function EngineState:saving_throw(entity, saving_throw, dc, callback) end

--- Whether `viewer` can see `target`: not Blinded, and the target not in Darkness as the
--- viewer sees it (Darkvision included)
---@param viewer ScriptEntity
---@param target ScriptEntity
---@return boolean
function EngineState:can_see(viewer, target) end

--- Whether it is `entity`'s turn; always true outside combat
---@param entity ScriptEntity
---@return boolean
function EngineState:is_turn_of(entity) end

--- Whether taking the action this way spends the creature's Action
---@param entity ScriptEntity
---@param action_id string
---@param context ActionContext
---@return boolean
function EngineState:spends_the_action(entity, action_id, context) end

--- Mark a once-per-turn feature as used on the current turn; always true outside combat
---@param entity ScriptEntity
---@param key string  -- e.g. "nat20_core::feat.savage_attacker"
---@return boolean    -- false if it was already used this turn
function EngineState:use_once_per_turn(entity, key) end

---@param entity ScriptEntity
---@param key string
---@return boolean|integer|number|string|nil
function EngineState:scratchpad_get(entity, key) end

---@param entity ScriptEntity
---@param key string
---@param value boolean|integer|number|string
function EngineState:scratchpad_set(entity, key, value) end

---@param entity ScriptEntity
---@param key string
function EngineState:scratchpad_clear(entity, key) end

---@param entity ScriptEntity
---@return integer
function EngineState:hp_current(entity) end

---@param entity ScriptEntity
---@return integer
function EngineState:hp_max(entity) end

--- Whether the creature is Bloodied: half its Hit Points or fewer remaining
---@param entity ScriptEntity
---@return boolean
function EngineState:bloodied(entity) end

--- Distance in feet between the two creatures' shapes (0 when touching)
---@param entity ScriptEntity
---@param other ScriptEntity
---@return number?
function EngineState:distance_ft(entity, other) end

--- Every other creature within `feet` of `entity`, in a fixed order
---@param entity ScriptEntity
---@param feet number
---@return ScriptEntity[]
function EngineState:creatures_within(entity, feet) end

---@param entity ScriptEntity
---@return string  -- "tiny" | "small" | "medium" | "large" | "huge" | "gargantuan"
function EngineState:size(entity) end

---@param entity ScriptEntity
---@return string?  -- e.g. "fiend", "undead"
function EngineState:creature_type(entity) end

--- The action an event came from, e.g. the attack behind a damage roll
---@param event Event
---@return ActionData?
function EngineState:event_action(event) end

--- Speed in feet with every effect applied
---@param entity ScriptEntity
---@return number
function EngineState:speed_ft(entity) end

--- Use up `feet` of this turn's movement
---@param entity ScriptEntity
---@param feet number
function EngineState:spend_movement(entity, feet) end

--- How `entity` regards `other`
---@param entity ScriptEntity
---@param other ScriptEntity
---@return string  -- "friendly" | "neutral" | "hostile"
function EngineState:attitude(entity, other) end

---@param entity ScriptEntity
---@param ability_name string  -- "strength" | "dexterity" | ...
---@return FlatModifierMap
function EngineState:ability_modifier(entity, ability_name) end

---@param entity ScriptEntity
---@return string  -- "None" | "Clothing" | "Light" | "Medium" | "Heavy"
function EngineState:armor_type(entity) end

---@param entity ScriptEntity
---@param weapon_kind string  -- "Melee" | "Ranged"
---@return boolean
function EngineState:wielding_with_both_hands(entity, weapon_kind) end

--- Apply Attack Roll hooks, but without making the actual roll
---@param entity ScriptEntity
---@param target ScriptEntity
---@param context ActionContext
---@param action_id string?
---@return D20Check
function EngineState:preview_attack_roll(entity, target, context, action_id) end

---@param applier ScriptEntity
---@param target ScriptEntity
---@param effect_id string
---@param source_effect string
---@param context ActionContext?
function EngineState:apply_effect(applier, target, effect_id, source_effect, context) end

---@param applier ScriptEntity
---@param target ScriptEntity
---@param effect_id string
---@param turns integer
---@param source_effect string
---@param context ActionContext?
---@param resolution ActionConditionResolution?
function EngineState:apply_effect_for_turns(
    applier, target, effect_id, turns, source_effect, context, resolution
)
end

--- Whether the creature is a combatant of an encounter
--- @param entity ScriptEntity
--- @return boolean
function EngineState:in_combat(entity) end

--- @param target ScriptEntity
--- @param effect_id string
--- @return boolean
function EngineState:has_effect(target, effect_id) end

--- The level of the spell that laid the effect on the target, and its caster's bonus to hit with
--- that spell; nothing once the caster is gone
--- @param target ScriptEntity
--- @param effect_id string
--- @return integer? level
--- @return integer? bonus
function EngineState:attack_behind(target, effect_id) end

--- Whoever called the creature, while it answers to them and they are in the world
---@param entity ScriptEntity
---@return ScriptEntity?
function EngineState:caller_of(entity) end

--- Whether the target has the effect from `applier`, and not only from somebody else
--- @param target ScriptEntity
--- @param effect_id string
--- @param applier ScriptEntity
--- @return boolean
function EngineState:has_effect_from(target, effect_id, applier) end

---@param target ScriptEntity
---@param effect_id string
function EngineState:remove_effect(target, effect_id) end

--- Teleports the two creatures to each other's positions.
--- Not movement, so it provokes no Opportunity Attacks.
---@param a ScriptEntity
---@param b ScriptEntity
function EngineState:swap_positions(a, b) end

--- Moves a world item into the entity's inventory.
---@param entity ScriptEntity
---@param world_item ScriptEntity
---@return string? item_id nil if `world_item` isn't (or is no longer) an item in the world
function EngineState:pick_up(entity, world_item) end

--- Lets go of every weapon in the entity's hands, which fall at its feet. A Shield and a part
--- of its body stay.
---@param entity ScriptEntity
function EngineState:drop_held(entity) end

--- The entity makes again the save against what compels it, as its turn opens. A success ends
--- the effect and the turn is its own; a failure leaves the turn to the side that compels it.
---@param entity ScriptEntity
function EngineState:resist_compulsion(entity) end

--- Whether the entity is on a turn it is compelled, by an effect that doesn't let it move.
---@param entity ScriptEntity
---@return boolean
function EngineState:held_in_place(entity) end

--- Pact of the Blade: ends the entity's bond, then bonds a weapon conjured into its main hand
--- (what it held there goes to its pack), or, with no item, the magic weapon it holds there.
---@param entity ScriptEntity
---@param item_id string?
function EngineState:bond_pact_weapon(entity, item_id) end

--- Whether the entity holds a magic Simple or Martial melee weapon in its main hand, one
--- Pact of the Blade can bond.
---@param entity ScriptEntity
---@return boolean
function EngineState:pact_weapon_bondable(entity) end

--- Whether the entity gains the benefits of the Monk's Martial Arts as it is equipped now:
--- unarmed or wielding only Monk weapons, and no armor or Shield.
---@param entity ScriptEntity
---@return boolean
function EngineState:martial_arts(entity) end

---@param entity ScriptEntity
---@return boolean
function EngineState:has_shield(entity) end

--- Why the entity can't imbue a weapon with Sacred Weapon now; nil when it can.
---@param entity ScriptEntity
---@return string|nil
function EngineState:sacred_weapon_refusal(entity) end

--- Whether the entity holds a weapon that is no part of its body.
---@param entity ScriptEntity
---@return boolean
function EngineState:holds_weapon(entity) end

--- Whether the entity holds a Club or a Quarterstaff, magic ones included (Shillelagh).
---@param entity ScriptEntity
---@return boolean
function EngineState:holds_club_or_staff(entity) end

--- Whether the entity has spent any movement this turn.
---@param entity ScriptEntity
---@return boolean
function EngineState:has_moved(entity) end

--- Whether the attack of `context` is made with a weapon in the entity's hand that is a Ranged
--- weapon or has the Finesse property (Sneak Attack).
---@param entity ScriptEntity
---@param context ActionContext
---@return boolean
function EngineState:attacks_with_finesse_or_ranged_weapon(entity, context) end

--- Whether the entity is taking its first turn since it rolled Initiative for this fight.
---@param entity ScriptEntity
---@return boolean
function EngineState:first_turn_of_fight(entity) end

---@param entity ScriptEntity
---@param effect_id string
---@return TimeDuration?
function EngineState:effect_remaining_duration(entity, effect_id) end

---@param entity ScriptEntity
---@param effect_id string
---@param turns integer
function EngineState:extend_effect_duration(entity, effect_id, turns) end

---@param target ScriptEntity
---@param amount table
function EngineState:heal(target, amount) end

--- Damage no attack or saving throw brings, rolled by the engine
---@param target ScriptEntity
---@param amount string "1", "1d6" or "1d4 + 1"
---@param damage_type string
---@param source string
function EngineState:take_damage(target, amount, damage_type, source) end

--- Takes Hit Points off `target` that it spends: no damage, so nothing resists it
---@param target ScriptEntity
---@param amount integer
function EngineState:lose_hit_points(target, amount) end

--- Searing Smite's fire on a creature the reaction's caster has just hit
---@param reaction ActionData
---@param target ScriptEntity
function EngineState:searing_smite(reaction, target) end

--- Ensnaring Strike: the save of a creature the reaction's caster has just hit, and
--- the vines on a failure
---@param reaction ActionData
---@param target ScriptEntity
function EngineState:ensnaring_strike(reaction, target) end

--- Shining Smite's light on a creature the reaction's caster has just hit
---@param reaction ActionData
---@param target ScriptEntity
function EngineState:shining_smite(reaction, target) end

--- What Heat Metal does to a creature its heat has just burned: the save, and a weapon
--- dropped or Disadvantage
---@param cast ActionData
---@param target ScriptEntity
function EngineState:heat_metal(cast, target) end

--- The touch of a Rust Monster's antennae on a creature that failed its save: a step taken from
--- its nonmagical metal at `reach`, or from the first it has when there is none there
---@param touch ActionData
---@param target ScriptEntity
---@param reach "armor"|"weapon"|"pack"
function EngineState:rust(touch, target, reach) end

--- Whether the entity has nonmagical metal at `reach`: the armor it wears, a weapon in its hand,
--- or either in its pack
---@param entity ScriptEntity
---@param reach "armor"|"weapon"|"pack"
---@return boolean
function EngineState:bears_rustable(entity, reach) end

--- Mending: the entity's most worn weapon or armor is whole again. False when it has none worn
---@param entity ScriptEntity
---@return boolean
function EngineState:mend(entity) end

--- Dissonant Whispers: a creature that failed its save spends its Reaction to walk as far
--- from the caster as it can
---@param cast ActionData
---@param target ScriptEntity
function EngineState:dissonant_whispers(cast, target) end

--- What finishing a Short Rest gives back, without the rest (Prayer of Healing)
---@param entity ScriptEntity
function EngineState:short_rest_benefits(entity) end

------------------------------------------------------------
-- Misc
------------------------------------------------------------

---@class TimeDuration
---@field seconds number
---@field turns integer
local TimeDuration = {}

---@class EffectLifetime
---@field duration TimeDuration
---@field permanent boolean
local EffectLifetime = {}
---@param duration string e.g. "5 turns" or "10 minutes"
function EffectLifetime:set_duration(duration) end
--- It counts the turns of `entity` from now on, this many of them
---@param entity ScriptEntity
---@param turns integer
function EffectLifetime:set_turns_of(entity, turns) end

------------------------------------------------------------
-- Hook function signatures. Annotate script-side functions with
-- ---@type <HookName>Fn
-- to get parameter type inference and nil checks.
------------------------------------------------------------

---@alias ActionHookFn fun(engine_state: EngineState, action: ActionData)
---@alias ActionPayloadFn fun(engine_state: EngineState, action: ActionData, target: ScriptEntity, resolution: ActionConditionResolution)
---@alias ActionResultHookFn fun(engine_state: EngineState, action: ActionData, result: ActionResult)
---@alias ActionUsabilityFn fun(engine_state: EngineState, entity: ScriptEntity, action_id: string, context: ActionContext): string?
---@alias ActionUsabilityHookFn fun(engine_state: EngineState, entity: ScriptEntity, action_id: string, context: ActionContext): string?
---@alias ArmorClassHookFn fun(engine_state: EngineState, entity: ScriptEntity, armor_class: FlatModifierMap)
---@alias AttackedHookFn fun(engine_state: EngineState, effect: EffectInstance, victim: ScriptEntity, attacker: ScriptEntity, check: D20Check)
---@alias D20AbilityHookFn fun(engine_state: EngineState, entity: ScriptEntity, d20_check: D20Check): string|nil
---@alias D20CheckHookFn fun(engine_state: EngineState, entity: ScriptEntity, d20_check: D20Check)
---@alias D20CheckResultHookFn fun(engine_state: EngineState, entity: ScriptEntity, result: D20CheckResult)
---@alias DamageOnFailureHookFn fun(engine_state: EngineState, actor: ScriptEntity, action: ActionData): boolean
---@alias DamageRollHookFn fun(engine_state: EngineState, entity: ScriptEntity, damage_roll: DamageRoll, action: ActionData, resolution: ActionConditionResolution)
---@alias DamageRollResultHookFn fun(engine_state: EngineState, entity: ScriptEntity, damage_roll: DamageRollResult, action: ActionData, resolution: ActionConditionResolution)
---@alias DeathHookFn fun(engine_state: EngineState, victim: ScriptEntity, killer: ScriptEntity?, applier: ScriptEntity?)
---@alias EffectLifetimeHookFn fun(engine_state: EngineState, applier: ScriptEntity, target: ScriptEntity, effect_id: string, lifetime: EffectLifetime)
---@alias EventFilterFn fun(event: Event, applier: ScriptEntity, target: ScriptEntity): boolean
---@alias HealingHookFn fun(engine_state: EngineState, healer: ScriptEntity, target: ScriptEntity, action: ActionData, healing: ModifierMap)
---@alias PostDamageMitigationHookFn fun(engine_state: EngineState, entity: ScriptEntity, damage_taken: DamageMitigationResult, action: ActionData?, resolution: ActionConditionResolution?)
---@alias PreDamageMitigationHookFn fun(engine_state: EngineState, victim: ScriptEntity, effect: EffectInstance, damage_roll: DamageRollResult, action: ActionData?, resolution: ActionConditionResolution?)
---@alias PreDeathHookFn fun(engine_state: EngineState, victim: ScriptEntity, killer: ScriptEntity?, applier: ScriptEntity?)
---@alias ReactionBodyFn fun(engine_state: EngineState, reaction: ActionData, event: Event)
---@alias ReactionTriggerFn fun(engine_state: EngineState, reactor: ScriptEntity, event: Event): boolean
---@alias ResourceCostHookFn fun(engine_state: EngineState, entity: ScriptEntity, action: ActionData, cost: ResourceAmountMap)
---@alias RestHookFn fun(engine_state: EngineState, entity: ScriptEntity, kind: "short"|"long")
---@alias SpeedHookFn fun(engine_state: EngineState, entity: ScriptEntity, speed: Speed)
---@alias TargetUsabilityFn fun(engine_state: EngineState, entity: ScriptEntity, target: ScriptEntity, action_id: string, context: ActionContext): string?
---@alias TurnStartHookFn fun(engine_state: EngineState, entity: ScriptEntity)
