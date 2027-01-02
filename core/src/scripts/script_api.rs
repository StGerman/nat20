use std::{collections::BTreeMap, str::FromStr};

use hecs::{Entity, World};
use mlua::{
    AnyUserData, FromLua, Function, IntoLua, Lua, MetaMethod, Table, UserData, UserDataFields,
    UserDataMethods,
    Value::{self},
    prelude::{LuaError, LuaResult},
};
use uom::si::{f32::Length, length::foot};

use crate::{
    components::{
        ability::AbilityScoreMap,
        actions::{
            action::{
                ActionCondition, ActionConditionResolution, ActionContext, ActionResult,
                ActionResultComponent, AttackRollProvider, DamageResult, EffectResult,
                EffectResultKind, HealingResult,
            },
            targeting::TargetInstance,
        },
        d20::{AdvantageAware, D20Check, D20CheckDC, D20CheckKind, D20CheckResult, RollMode},
        damage::{
            AttackSource, DamageComponent, DamageComponentResult, DamageMitigationEffect,
            DamageMitigationResult, DamageModifiable, DamageRoll, DamageRollResult, DamageType,
            MitigationOperation,
        },
        dice::DiceSet,
        effects::effect::{
            EffectEntiyReference, EffectInstance, EffectInstanceTemplate, EffectLifetime,
            EffectLifetimeTemplate,
        },
        health::hit_points::HitPoints,
        id::{ActionId, ClassId, EffectId, EntityIdentifier, ItemId, ResourceId},
        items::{
            equipment::{
                slots::EquipmentSlot,
                weapon::{WeaponKind, WeaponProperties},
            },
            inventory::ItemInstance,
        },
        level::CharacterLevels,
        modifier::{
            FlatModifiable, FlatModifierMap, Modifiable, ModifierKind, ModifierKindResult,
            ModifierMap, ModifierResult, ModifierSource,
        },
        resource::{
            ResourceAmount, ResourceAmountMap, ResourceBudgetKind, ResourceMap,
            ResourceMergeOperation, ResourceMergePolicy,
        },
        saving_throw::SavingThrowKind,
        scratchpad::{ScratchValue, Scratchpad},
        species::{CreatureSize, CreatureType},
        speed::Speed,
        spells::spellbook::{GrantedSpellSource, SpellSource},
        time::{TimeDuration, TurnBoundary},
    },
    engine::{
        action_prompt::ActionData,
        engine_state::EngineState,
        event::{Event, EventKind},
    },
    registry::{
        registry::{ActionsRegistry, ItemsRegistry},
        serialize::{
            modifier::SpeedModifier,
            parser::{
                Evaluable, EvaluableWithoutVariables, EvaluationError, ModifierExpression, Parser,
            },
            quantity::TimeExpressionDefinition,
            variables::{PARSER_VARIABLES, VariableMap},
        },
    },
    systems::{self, effects::EffectApplicationResult, time::RestKind},
};

/// `Entity` is owned by hecs, so to implement `UserData` for it we need to wrap
/// it in a struct that we own
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptEntity {
    pub id: u64,
}

impl From<Entity> for ScriptEntity {
    fn from(entity: Entity) -> Self {
        ScriptEntity {
            id: u64::from(entity.to_bits()),
        }
    }
}

impl From<EntityIdentifier> for ScriptEntity {
    fn from(identifier: EntityIdentifier) -> Self {
        ScriptEntity::from(identifier.id())
    }
}

impl From<ScriptEntity> for Entity {
    fn from(val: ScriptEntity) -> Self {
        Entity::from_bits(val.id).unwrap()
    }
}

impl From<u64> for ScriptEntity {
    fn from(id: u64) -> Self {
        ScriptEntity { id }
    }
}

impl FromStr for ModifierExpression {
    type Err = LuaError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Parser::new(s).parse_modifier_expression().map_err(|e| {
            LuaError::RuntimeError(format!("Failed to parse modifier expression: {e}"))
        })
    }
}

/// Accept either an integer or a string for resource amounts. Scripts that pass
/// `"1"` or `1` both work.
fn amount_to_string(value: Value) -> LuaResult<String> {
    match value {
        Value::String(s) => Ok(s.to_str()?.to_string()),
        Value::Integer(i) => Ok(i.to_string()),
        Value::Number(n) => Ok(n.to_string()),
        other => Err(LuaError::RuntimeError(format!(
            "Expected string or integer for resource amount, got {}",
            other.type_name()
        ))),
    }
}

fn parse_resource_amount(value: Value) -> LuaResult<ResourceAmount> {
    let s = amount_to_string(value)?;
    serde_plain::from_str(&s)
        .map_err(|e| LuaError::RuntimeError(format!("Failed to parse ResourceAmount: {e}")))
}

fn parse_id<T>(s: &str) -> LuaResult<T>
where
    T: FromStr,
    T::Err: std::fmt::Display,
{
    s.parse()
        .map_err(|e| LuaError::RuntimeError(format!("Failed to parse ID: {e}")))
}

/// Where a Rust Monster's antennae reach, by the word a script gives
fn parse_reach(word: &str) -> LuaResult<systems::wear::Reach> {
    systems::wear::Reach::from_word(word)
        .ok_or_else(|| LuaError::RuntimeError(format!("No such reach: {word}")))
}

/// mlua's blanket impls cover `IntoLua` for `UserData + Clone` but not
/// `FromLua` — when a script-facing function takes a `UserData` type as an
/// argument, we need an explicit `FromLua` impl. This macro generates one
/// that borrows the userdata and clones it out.
///
/// `borrow_scoped` rather than `borrow`, because most values handed *to* a script
/// are scoped refs created inside `Lua::scope` (see the `evaluate_*` functions in
/// `script_engine.rs`), and `borrow` rejects those with a type mismatch. Scripts
/// routinely pass such a value straight back into another API call — e.g. the
/// `ActionContext` a usability script receives going into `preview_attack_roll`.
macro_rules! impl_from_lua_userdata {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl FromLua for $ty {
                fn from_lua(value: Value, _: &Lua) -> LuaResult<Self> {
                    match value {
                        Value::UserData(ud) => ud.borrow_scoped::<Self, Self>(|v| v.clone()),
                        other => Err(LuaError::FromLuaConversionError {
                            from: other.type_name(),
                            to: stringify!($ty).to_string(),
                            message: Some(format!(
                                "expected userdata of type {}",
                                stringify!($ty)
                            )),
                        }),
                    }
                }
            }
        )+
    };
}

impl_from_lua_userdata!(
    ActionCondition,
    ActionConditionResolution,
    ActionContext,
    ActionData,
    ActionResult,
    D20Check,
    D20CheckDC,
    DamageComponent,
    DamageMitigationResult,
    DamageResult,
    DamageRoll,
    DamageRollResult,
    EffectInstance,
    Event,
    FlatModifierMap,
    ModifierMap,
    ModifierSource,
    ResourceAmountMap,
    ScriptEntity,
    TimeDuration,
);

impl UserData for ScriptEntity {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("id", |_, this| Ok(this.id));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Eq, |_, a, b: ScriptEntity| Ok(a.id == b.id));
    }
}

impl UserData for DamageComponent {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("damage_type", |_, this| {
            Ok(this.damage_type.to_string().to_lowercase())
        });
        fields.add_field_method_get("damage", |_, this| Ok(this.modifiers().clone()));
    }
}

impl UserData for DamageRoll {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("components", |_, this| Ok(this.components.clone()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("set_damage_type", |_, this, damage_type: String| {
            let damage_type = serde_plain::from_str(&damage_type)
                .map_err(|e| LuaError::RuntimeError(format!("Invalid damage type: {e}")))?;
            for component in &mut this.components {
                component.damage_type = damage_type;
            }
            Ok(())
        });

        methods.add_method_mut(
            "add_damage",
            |_, this, (dice, damage_type, source): (String, String, String)| {
                add_damage_component(this, dice, damage_type, source)
            },
        );
    }
}

impl UserData for DamageComponentResult {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("damage_type", |_, this| {
            Ok(this.damage_type.to_string().to_lowercase())
        });
        fields.add_field_method_get("result", |_, this| Ok(this.result.clone()));
    }
}

impl UserData for DamageRollResult {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("components", |_, this| Ok(this.components.clone()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("clamp_damage_dice_min", |_, this, min: i64| {
            for component in &mut this.components {
                for (_, modifier) in component.result.iter_mut() {
                    if let ModifierKindResult::Dice(dice_set) = modifier {
                        dice_set.raise_rolls(min as u32);
                    }
                }
            }
            this.recalculate_total();
            Ok(())
        });

        methods.add_method_mut(
            "add_damage",
            |_, this, (amount, damage_type, source): (String, String, String)| {
                add_damage_component(this, amount, damage_type, source)
            },
        );

        methods.add_method_mut(
            "reduce",
            |_, this, (dice, bonus, source, floor): (String, i64, String, Option<i32>)| {
                let dice: DiceSet = dice
                    .parse()
                    .map_err(|e| LuaError::RuntimeError(format!("Invalid dice '{dice}': {e:?}")))?;
                let source = parse_source(&source)?;
                Ok(this.reduce(dice.roll(), bonus as i32, source, floor.unwrap_or(0)))
            },
        );

        methods.add_method_mut("reroll_base_dice_keep_higher", |_, this, ()| {
            Ok(this.reroll_base_dice_keep_higher())
        });
    }
}

fn add_damage_component(
    damage_modifiable: &mut dyn DamageModifiable,
    amount: String,
    damage_type: String,
    source: String,
) -> LuaResult<()> {
    let damage_type = serde_plain::from_str(&damage_type)
        .map_err(|e| LuaError::RuntimeError(format!("Invalid damage type: {e}")))?;

    damage_modifiable.add_damage_component(DamageComponent::new(
        ModifierMap::from(parse_source(&source)?, parse_modifier(&amount)?),
        damage_type,
    ));

    Ok(())
}

impl UserData for DamageMitigationResult {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("total", |_, this| Ok(this.total));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // How much damage of this type was left after resistances and immunities
        methods.add_method("taken_of", |_, this, damage_type: String| {
            let damage_type: DamageType = serde_plain::from_str(&damage_type)
                .map_err(|e| LuaError::RuntimeError(format!("Invalid damage type: {e}")))?;
            Ok(this
                .components
                .iter()
                .filter(|component| component.damage_type == damage_type)
                .map(|component| component.after_mods)
                .sum::<i32>())
        });
        methods.add_method_mut("add_immunity", |_, this, source: String| {
            let source = parse_source(&source)?;
            for component in &mut this.components {
                component.modifiers.push(DamageMitigationEffect {
                    source: source.clone(),
                    operation: MitigationOperation::Immunity,
                });
            }
            this.recalculate_total();
            Ok(())
        });
    }
}

impl UserData for EffectInstance {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("effect_id", |_, this| Ok(this.effect_id.to_string()));
        fields.add_field_method_get("source", |_, this| Ok(this.source.to_string()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("applier", |_, this, engine_state: AnyUserData| {
            engine_state.borrow_scoped(|engine_state: &EngineState| {
                this.applier(&engine_state.world).map(ScriptEntity::from)
            })
        });
    }
}

impl UserData for D20CheckKind {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("saving_throw", |_, this, ()| {
            let D20CheckKind::SavingThrow(kind) = this else {
                return Ok(None);
            };
            Ok(Some(kind.to_string().to_lowercase()))
        });
        methods.add_method("skill", |_, this, ()| {
            let D20CheckKind::Skill(skill) = this else {
                return Ok(None);
            };
            Ok(Some(skill.to_string().to_lowercase()))
        });
        methods.add_method("attack_roll", |_, this, ()| {
            let D20CheckKind::AttackRoll(attack_source) = this else {
                return Ok(None);
            };
            Ok(match attack_source {
                AttackSource::Weapon(weapon_kind) => Some(weapon_kind.to_string().to_lowercase()),
                AttackSource::Spell => Some("spell".to_string()),
            })
        });
    }
}

fn add_advantage_methods<T, M>(methods: &mut M)
where
    T: AdvantageAware + UserData,
    M: UserDataMethods<T>,
{
    methods.add_method_mut(
        "add_advantage",
        |_, this, (advantage_type, source): (String, String)| {
            let source = parse_source(&source)?;
            let advantage_type = serde_plain::from_str(&advantage_type).map_err(|e| {
                LuaError::RuntimeError(format!("Failed to parse advantage type: {e}"))
            })?;
            this.add_advantage(advantage_type, source);
            Ok(())
        },
    );

    methods.add_method_mut("remove_advantage", |_, this, source: String| {
        this.remove_advantage(&parse_source(&source)?);
        Ok(())
    });

    methods.add_method("get_advantage", |_, this, source: String| {
        Ok(this
            .get_advantage(&parse_source(&source)?)
            .map(|advantage| advantage.to_string().to_lowercase()))
    });

    methods.add_method("roll_mode", |_, this, ()| {
        Ok(match this.roll_mode() {
            RollMode::Normal => "normal",
            RollMode::Advantage => "advantage",
            RollMode::Disadvantage => "disadvantage",
        })
    });
}

impl UserData for D20Check {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("kind", |_, this| Ok(this.kind().clone()));
        fields.add_field_method_get("ability", |_, this| {
            Ok(this
                .ability()
                .map(|ability| ability.to_string().to_lowercase()))
        });
        fields.add_field_method_get("modifiers", |_, this| Ok(this.modifiers().clone()));
        fields.add_field_method_get("action_id", |_, this| {
            Ok(this.action().map(|action| action.to_string()))
        });
        fields.add_field_method_get("target", |_, this| {
            Ok(this.target().map(ScriptEntity::from))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut(
            "add_modifier",
            |_, this, (modifier, source): (String, String)| {
                this.add_modifier(parse_source(&source)?, parse_modifier(&modifier)?);
                Ok(())
            },
        );

        methods.add_method_mut("remove_modifier", |_, this, source: String| {
            this.remove_modifier(&parse_source(&source)?);
            Ok(())
        });

        methods.add_method_mut(
            "replace_modifier",
            |_, this, (modifier, source): (String, String)| {
                this.replace_modifier(parse_source(&source)?, parse_modifier(&modifier)?);
                Ok(())
            },
        );

        methods.add_method_mut("forgo_advantage", |_, this, source: String| {
            this.forgo_advantage(parse_source(&source)?);
            Ok(())
        });

        add_advantage_methods(methods);
    }
}

impl UserData for D20CheckResult {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("kind", |_, this| Ok(this.check.kind().clone()));
        fields.add_field_method_get("total", |_, this| Ok(this.total()));
        fields.add_field_method_get("modifiers", |_, this| Ok(this.modifiers().clone()));
        fields.add_field_method_get("action_id", |_, this| {
            Ok(this.check.action().map(|action| action.to_string()))
        });
        fields.add_field_method_get("selected_roll", |_, this| Ok(this.selected_roll));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("is_success", |_, this, dc: D20CheckDC| {
            Ok(this.is_success(&dc))
        });

        methods.add_method_mut("reroll_die_showing", |_, this, face: u8| {
            Ok(this.reroll_die_showing(face))
        });

        // A die rolled and taken off the total, as its own entry (Cutting Words)
        methods.add_method_mut(
            "subtract_dice",
            |_, this, (dice, source): (String, String)| {
                let dice: DiceSet = dice
                    .parse()
                    .map_err(|e| LuaError::RuntimeError(format!("Failed to parse dice: {e}")))?;
                this.subtract_roll(parse_source(&source)?, &dice);
                Ok(())
            },
        );

        methods.add_method_mut(
            "reroll_bonus",
            |_, this, (modifier, source, force_use_new): (String, String, bool)| {
                let mut new_result = this.reroll();
                new_result.add_modifier(parse_source(&source)?, parse_modifier(&modifier)?);

                if force_use_new || new_result.total() > this.total() {
                    // The dice thrown before stay on the record
                    new_result.rerolled = this
                        .rerolled
                        .iter()
                        .chain(this.rolls.iter())
                        .copied()
                        .collect();
                    *this = new_result;
                }

                Ok(())
            },
        );

        methods.add_method_mut(
            "add_modifier",
            |_, this, (modifier, source): (String, String)| {
                this.add_modifier(parse_source(&source)?, parse_modifier(&modifier)?);
                Ok(())
            },
        );

        add_advantage_methods(methods);
    }
}

fn parse_source(source: &str) -> LuaResult<ModifierSource> {
    source
        .parse()
        .map_err(|e| LuaError::RuntimeError(format!("Failed to parse modifier source: {e}")))
}

fn parse_modifier(modifier: &str) -> Result<ModifierKind, LuaError> {
    modifier
        .parse::<ModifierExpression>()
        .map_err(|e| LuaError::RuntimeError(format!("Failed to parse modifier expression: {e}")))
        .and_then(|modifier| {
            modifier.evaluate_without_variables().map_err(|e| {
                LuaError::RuntimeError(format!("Failed to evaluate modifier expression: {e}"))
            })
        })
}

type ModifierTable = BTreeMap<ModifierSource, ModifierExpression>;

fn parse_modifier_table(table: Table) -> Result<ModifierTable, LuaError> {
    let mut map = BTreeMap::new();
    for pair in table.pairs::<String, String>() {
        let (key, value) = pair
            .map_err(|e| LuaError::RuntimeError(format!("Failed to parse modifier table: {e}")))?;
        let source = parse_source(&key)?;
        let modifier: ModifierExpression = value.parse()?;
        map.insert(source, modifier);
    }
    Ok(map)
}

impl Evaluable for ModifierTable {
    type Output = ModifierMap;

    fn evaluate(
        &self,
        world: &World,
        entity: Entity,
        action_context: &ActionContext,
        variables: &VariableMap,
    ) -> Result<ModifierMap, EvaluationError> {
        let mut map = ModifierMap::default();
        for (source, modifier) in self {
            let value = modifier.evaluate(world, entity, action_context, variables)?;
            map.add_modifier(source.clone(), value);
        }
        Ok(map)
    }
}

impl EvaluableWithoutVariables for ModifierTable {
    type Output = ModifierMap;

    fn evaluate_without_variables(&self) -> Result<ModifierMap, EvaluationError> {
        let mut map = ModifierMap::default();
        for (source, modifier) in self {
            let value = modifier.evaluate_without_variables()?;
            map.add_modifier(source.clone(), value);
        }
        Ok(map)
    }
}

fn parse_modifier_map(
    table: Table,
    entity: ScriptEntity,
    with_variables: bool,
) -> Result<ModifierMap, LuaError> {
    let modifier_table = parse_modifier_table(table)?;
    if with_variables {
        modifier_table
            .evaluate(
                &World::default(),
                entity.into(),
                &ActionContext::default(),
                &PARSER_VARIABLES,
            )
            .map_err(|e| LuaError::RuntimeError(format!("Failed to evaluate DC map: {e}")))
    } else {
        modifier_table
            .evaluate_without_variables()
            .map_err(|e| LuaError::RuntimeError(format!("Failed to evaluate DC map: {e}")))
    }
}

impl UserData for D20CheckDC {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("kind", |_, this| Ok(this.kind().clone()));
        // TODO: Kind of a funky method
        fields.add_field_method_get("target", |_, this| {
            Ok(match this {
                D20CheckDC::SavingThrow { .. } => None,
                D20CheckDC::Skill { .. } => None,
                D20CheckDC::Ability { .. } => None,
                D20CheckDC::AttackRoll { target, .. } => Some(ScriptEntity::from(target.id())),
            })
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut(
            "set_attack_target",
            |_, this, (engine_state, target): (AnyUserData, ScriptEntity)| {
                let D20CheckDC::AttackRoll {
                    target: attack_target,
                    ..
                } = this
                else {
                    return Err(LuaError::RuntimeError(
                        "set_attack_target: the check is not an attack roll".to_string(),
                    ));
                };
                *attack_target = engine_state.borrow_scoped(|engine_state: &EngineState| {
                    EntityIdentifier::from_world(&engine_state.world, target.into())
                })?;
                Ok(())
            },
        );

        // The source is an action's: what a reaction adds against this attack alone
        methods.add_method_mut(
            "add_armor_class",
            |_, this, (bonus, source): (i32, String)| {
                let D20CheckDC::AttackRoll { armor_class, .. } = this else {
                    return Err(LuaError::RuntimeError(
                        "add_armor_class: the check is not an attack roll".to_string(),
                    ));
                };
                armor_class.add_modifier(parse_source(&source)?, bonus);
                Ok(())
            },
        );
    }
}

impl UserData for ModifierSource {}

impl UserData for ModifierMap {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut(
            "add_modifier",
            |_, this, (source, value): (String, String)| {
                let source = parse_source(&source)?;
                let modifier: ModifierExpression = value.parse()?;
                this.add_modifier(
                    source,
                    modifier.evaluate_without_variables().map_err(|e| {
                        LuaError::RuntimeError(format!(
                            "Failed to evaluate modifier expression: {e}"
                        ))
                    })?,
                );
                Ok(())
            },
        );

        methods.add_method("get_modifier", |_, this, source: String| {
            // TODO: Consider if we need to expose the actual modifier, or if the
            // string version is sufficient
            let source = parse_source(&source)?;
            Ok(this.get(&source).map(|modifier| modifier.to_string()))
        });
    }
}

impl UserData for FlatModifierMap {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("total", |_, this| Ok(this.total()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("add_modifier", |_, this, (source, value): (String, i64)| {
            this.add_modifier(parse_source(&source)?, value as i32);
            Ok(())
        });
    }
}

impl UserData for Speed {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // Same grammar as the `speed` effect modifier in JSON: either a length
        // expression ("10 feet") or a multiplier ("x2")
        methods.add_method_mut(
            "add_modifier",
            |_, this, (source, value): (String, String)| {
                let source = parse_source(&source)?;
                let modifier: SpeedModifier = value.parse().map_err(LuaError::RuntimeError)?;
                match modifier {
                    SpeedModifier::Flat(length) => {
                        let length = length.evaluate_without_variables().map_err(|e| {
                            LuaError::RuntimeError(format!(
                                "Failed to evaluate length expression: {e}"
                            ))
                        })?;
                        this.add_flat_modifier(source, length.value);
                    }
                    SpeedModifier::Multiplier(multiplier) => {
                        this.add_multiplier(source, multiplier);
                    }
                }
                Ok(())
            },
        );
        // Extra movement equal to the speed, stacking once per call (the Dash action)
        methods.add_method_mut("add_extra_speed", |_, this, source: String| {
            this.add_extra_speed(parse_source(&source)?);
            Ok(())
        });
    }
}

impl UserData for ModifierResult {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("total", |_, this| Ok(this.total()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("get_modifier", |_, this, source: String| {
            let source = parse_source(&source)?;
            Ok(this.get(&source).map(|modifier| modifier.to_string()))
        });
    }
}

impl UserData for ActionContext {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("is_spell", |_, this, ()| Ok(this.is_spell()));
        methods.add_method(
            "is_attack_action",
            |_, this, ()| Ok(this.is_attack_action()),
        );
        methods.add_method(
            "is_weapon_attack",
            |_, this, ()| Ok(this.is_weapon_attack()),
        );
        methods.add_method("is_unarmed_attack", |_, this, ()| {
            Ok(this.is_unarmed_attack())
        });
        methods.add_method("is_melee_attack", |_, this, ()| Ok(this.is_melee_attack()));
        methods.add_method("is_melee_weapon_or_unarmed_attack", |_, this, ()| {
            Ok(this.is_melee_weapon_or_unarmed_attack())
        });
        methods.add_method(
            "is_ranged_attack",
            |_, this, ()| Ok(this.is_ranged_attack()),
        );
        // Whether the action casts a spell from an item: a wand's, a scroll's
        methods.add_method("casts_from_item", |_, this, ()| {
            Ok(this.spell.as_ref().is_some_and(|spell| {
                matches!(
                    &spell.source,
                    SpellSource::Granted {
                        source: GrantedSpellSource::Item(_),
                        ..
                    }
                )
            }))
        });
        // The level the spell was cast at: 0 for a cantrip, nil when the action is no spell
        methods.add_method("spell_level", |_, this, ()| {
            Ok(this.spell.as_ref().map(|spell| spell.level))
        });
    }
}

impl UserData for ActionData {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("action_id", |_, this| Ok(this.action_id.to_string()));
        fields.add_field_method_get("actor", |_, this| Ok(ScriptEntity::from(this.actor.id())));
        fields.add_field_method_get("action_context", |_, this| Ok(this.context.clone()));
        fields.add_field_method_get("targets", |_, this| {
            Ok(this
                .targets
                .iter()
                .filter_map(|target| match target {
                    TargetInstance::Entity { entity, .. } => Some(ScriptEntity::from(entity.id())),
                    TargetInstance::Point(_) => None,
                })
                .collect::<Vec<_>>())
        });
        fields.add_field_method_get("conditions", |_, this| {
            let action = ActionsRegistry::get(&this.action_id).ok_or_else(|| {
                LuaError::RuntimeError(format!(
                    "Failed to get action '{}' from registry",
                    this.action_id
                ))
            })?;

            Ok(action
                .kind()
                .phases(this.variant.as_ref())
                .iter()
                .map(|phase| phase.condition.clone())
                .collect::<Vec<_>>())
        });
        fields.add_field_method_get("variant", |_, this| {
            Ok(this.variant.as_ref().map(|variant| variant.to_string()))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("costs_resource", |_, this, resource_id: String| {
            let id = parse_id::<ResourceId>(&resource_id)?;
            Ok(this.resource_cost.contains_key(&id))
        });
        // How many creatures the action targets
        methods.add_method("creature_target_count", |_, this, ()| {
            Ok(this
                .targets
                .iter()
                .filter(|target| matches!(target, TargetInstance::Entity { .. }))
                .count())
        });
    }
}

impl UserData for ActionCondition {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("is_unconditional", |_, this, ()| {
            Ok(matches!(this, ActionCondition::None))
        });
        methods.add_method("is_attack_roll", |_, this, ()| {
            Ok(matches!(this, ActionCondition::AttackRoll { .. }))
        });
        methods.add_method("is_saving_throw", |_, this, ()| {
            Ok(matches!(this, ActionCondition::SavingThrow { .. }))
        });
    }
}

impl UserData for ActionConditionResolution {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("is_unconditional", |_, this, ()| {
            Ok(matches!(this, ActionConditionResolution::Unconditional))
        });
        methods.add_method("is_attack_roll", |_, this, ()| Ok(this.is_attack_roll()));
        methods.add_method("is_saving_throw", |_, this, ()| Ok(this.is_saving_throw()));
        methods.add_method("is_success", |_, this, ()| Ok(this.is_success()));
        methods.add_method("is_crit", |_, this, ()| Ok(this.is_crit()));
        // The roll's net state: false when Advantage and Disadvantage cancelled
        methods.add_method("had_advantage", |_, this, ()| {
            Ok(match this {
                ActionConditionResolution::Conditional { result, .. } => {
                    result.advantage_tracker().roll_mode() == RollMode::Advantage
                }
                ActionConditionResolution::Unconditional => false,
            })
        });
        methods.add_method("as_attack_roll", |_, this, ()| {
            if let ActionConditionResolution::Conditional { dc, result } = this
                && let D20CheckDC::AttackRoll { .. } = dc
            {
                Ok(Some(result.clone()))
            } else {
                Ok(None)
            }
        });
    }
}

impl UserData for DamageResult {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("damage_roll", |_, this, ()| Ok(this.damage_roll.clone()));
        methods.add_method("damage_taken", |_, this, ()| Ok(this.damage_taken.clone()));
        methods.add_method("damage_roll_total", |_, this, ()| {
            Ok(this
                .damage_roll
                .as_ref()
                .map(|damage_roll| damage_roll.total)
                .unwrap_or(0))
        });
        methods.add_method("damage_taken_total", |_, this, ()| {
            Ok(this
                .damage_taken
                .as_ref()
                .map(|mitigation| mitigation.total)
                .unwrap_or(0))
        });
    }
}

impl UserData for ActionResult {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("target", |_, this| Ok(ScriptEntity::from(this.target.id())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("damage", |_, this, ()| {
            Ok(this
                .components()
                .iter()
                .filter_map(|component| match &component {
                    ActionResultComponent::Damage(damage_result) => Some(damage_result.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>())
        });
        methods.add_method("resolution", |_, this, ()| Ok(this.resolution().clone()));
        methods.add_method("has_applied_effect", |_, this, effect_id: String| {
            let id = parse_id::<EffectId>(&effect_id)?;
            Ok(this.components().iter().any(|component| {
                matches!(component,
                    ActionResultComponent::Effect(EffectResult {
                        result: EffectResultKind::Applied,
                        effects,
                        ..
                    }) if effects.contains(&id))
            }))
        });
    }
}

impl UserData for TargetInstance {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("entity", |_, this, ()| {
            Ok(match this {
                TargetInstance::Entity { entity, .. } => Some(ScriptEntity::from(entity.id())),
                TargetInstance::Point { .. } => None,
            })
        });
    }
}

impl UserData for Event {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("as_d20_check_performed", |_, this, ()| {
            let EventKind::D20CheckPerformed { actor, result, dc } = &this.kind else {
                return Ok((None, None, None));
            };
            Ok((
                Some(ScriptEntity::from(actor.id())),
                Some(result.clone()),
                Some(dc.clone()),
            ))
        });
        methods.add_method_mut("with_d20_check", |lua, this, callback: Function| {
            let EventKind::D20CheckPerformed { result, dc, .. } = &mut this.kind else {
                return Ok(());
            };
            lua.scope(|scope| {
                callback.call::<()>((
                    scope.create_userdata_ref_mut(result)?,
                    scope.create_userdata_ref_mut(dc)?,
                ))
            })?;
            Ok(())
        });
        methods.add_method("as_damage_roll_performed", |_, this, ()| {
            let EventKind::DamageRollPerformed { actor, result } = &this.kind else {
                return Ok((None, None));
            };
            Ok((Some(ScriptEntity::from(actor.id())), Some(result.clone())))
        });
        methods.add_method_mut("with_damage_roll", |lua, this, callback: Function| {
            let EventKind::DamageRollPerformed { result, .. } = &mut this.kind else {
                return Ok(());
            };
            lua.scope(|scope| callback.call::<()>(scope.create_userdata_ref_mut(result)?))?;
            result.recalculate_total();
            Ok(())
        });
        methods.add_method("as_action_requested", |_, this, ()| {
            let EventKind::ActionRequested { action } = &this.kind else {
                return Ok(None);
            };
            Ok(Some(action.clone()))
        });
        methods.add_method("as_action_result", |_, this, ()| {
            let EventKind::ActionResult {
                result,
                actor,
                action,
            } = &this.kind
            else {
                return Ok((None, None, None));
            };
            Ok((
                Some(result.clone()),
                actor.as_ref().map(|p| ScriptEntity::from(p.id())),
                action.as_ref().map(|a| a.to_string()),
            ))
        });
        methods.add_method("as_moving_out_of_reach", |_, this, ()| {
            let EventKind::MovingOutOfReach { mover, entity } = &this.kind else {
                return Ok((None, None));
            };
            Ok((
                Some(ScriptEntity::from(mover.id())),
                Some(ScriptEntity::from(entity.id())),
            ))
        });
        methods.add_method("as_item_picked_up", |_, this, ()| {
            let EventKind::ItemPickedUp { entity, item } = &this.kind else {
                return Ok((None, None));
            };
            Ok((
                Some(ScriptEntity::from(entity.id())),
                Some(item.to_string()),
            ))
        });
        methods.add_method("as_equipment_changed", |_, this, ()| {
            let EventKind::EquipmentChanged {
                entity,
                item,
                equipped,
            } = &this.kind
            else {
                return Ok((None, None, None, None));
            };

            // TODO: Lowercase when we stringify enums?
            let armor_type = match ItemsRegistry::get(item) {
                Some(ItemInstance::Armor(armor)) => Some(armor.armor_type.to_string()),
                _ => None,
            };
            Ok((
                Some(ScriptEntity::from(entity.id())),
                Some(item.to_string()),
                armor_type,
                Some(*equipped),
            ))
        });
    }
}

impl UserData for EngineState {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        creature_methods(methods);
        resource_methods(methods);
        position_methods(methods);
        turn_methods(methods);
        gear_methods(methods);
        hand_methods(methods);
        channel_divinity_methods(methods);
        effect_methods(methods);
        effect_origin_methods(methods);
        smite_methods(methods);
        harm_methods(methods);
        wear_methods(methods);
        scratchpad_methods(methods);
    }
}

/// A creature's resources: what is left, what is spent, given and taken back
fn resource_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    methods.add_method(
        "can_afford_resource",
        |_, this, (entity, resource_id, amount): (ScriptEntity, String, Value)| {
            let id = parse_id::<ResourceId>(&resource_id)?;
            let amount = parse_resource_amount(amount)?;
            Ok(
                systems::helpers::get_component::<ResourceMap>(&this.world, entity.into())
                    .can_afford(&id, &amount),
            )
        },
    );

    methods.add_method_mut(
        "spend_resource",
        |_, this, (entity, resource_id, amount): (ScriptEntity, String, Value)| {
            let id = parse_id::<ResourceId>(&resource_id)?;
            let amount = parse_resource_amount(amount)?;
            Ok(
                systems::helpers::get_component_mut::<ResourceMap>(&mut this.world, entity.into())
                    .spend(&id, &amount)
                    .is_ok(),
            )
        },
    );

    // How many uses of the resource are spent: of one tier (a spell slot level)
    // when `tier` is given, else of the whole; 0 when the entity has none
    methods.add_method(
        "expended_resource",
        |_, this, (entity, resource_id, tier): (ScriptEntity, String, Option<u8>)| {
            let id = parse_id::<ResourceId>(&resource_id)?;
            let resources =
                systems::helpers::get_component::<ResourceMap>(&this.world, entity.into());
            let spent = |max: u8, current: u8| max.saturating_sub(current);
            Ok(match (resources.get(&id), tier) {
                (Some(ResourceBudgetKind::Flat(budget)), None) => {
                    spent(budget.max_uses_total(), budget.current_uses())
                }
                (Some(ResourceBudgetKind::Tiered(budgets)), Some(tier)) => {
                    budgets.get(&tier).map_or(0, |budget| {
                        spent(budget.max_uses_total(), budget.current_uses())
                    })
                }
                (Some(ResourceBudgetKind::Tiered(budgets)), None) => budgets
                    .values()
                    .map(|budget| spent(budget.max_uses_total(), budget.current_uses()))
                    .sum(),
                _ => 0,
            })
        },
    );

    // Gives back `amount` of the resource, never above its maximum; false when
    // the entity has no such resource or tier
    methods.add_method_mut(
        "restore_resource",
        |_, this, (entity, resource_id, amount): (ScriptEntity, String, Value)| {
            let id = parse_id::<ResourceId>(&resource_id)?;
            let amount = parse_resource_amount(amount)?;
            Ok(
                systems::helpers::get_component_mut::<ResourceMap>(&mut this.world, entity.into())
                    .restore(&id, &amount)
                    .is_ok(),
            )
        },
    );

    methods.add_method_mut(
        "remove_resource",
        |_, this, (entity, resource_id): (ScriptEntity, String)| {
            let id = parse_id::<ResourceId>(&resource_id)?;
            systems::helpers::get_component_mut::<ResourceMap>(&mut this.world, entity.into())
                .remove(&id);
            Ok(())
        },
    );

    methods.add_method_mut(
        "add_resource",
        |_, this, (entity, resource_id, amount, source): (ScriptEntity, String, Value, String)| {
            let id = parse_id::<ResourceId>(&resource_id)?;
            let amount = parse_resource_amount(amount)?;
            let source = parse_source(&source)?;
            let budget = ResourceBudgetKind::from_amount(&amount, source.clone());
            let entity = entity.into();
            systems::helpers::get_component_mut::<ResourceMap>(&mut this.world, entity)
                .add(
                    id,
                    budget,
                    &ResourceMergePolicy {
                        current_uses: ResourceMergeOperation::Add,
                        max_uses: ResourceMergeOperation::Add,
                    },
                )
                .expect(&format!(
                    "Failed to add resource {} to entity {:?} from source {}",
                    resource_id, entity, source,
                ));
            Ok(())
        },
    );
}

/// What a creature is: its class levels, abilities, Hit Points, size and type
fn creature_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    methods.add_method(
        "class_level",
        |_, this, (entity, class): (ScriptEntity, String)| {
            let class: ClassId = class
                .parse()
                .map_err(|e| LuaError::RuntimeError(format!("Failed to parse class name: {e}")))?;
            Ok(
                systems::helpers::get_component::<CharacterLevels>(&this.world, entity.into())
                    .class_level(&class)
                    .map(|level| level.level())
                    .unwrap_or(0),
            )
        },
    );

    methods.add_method(
        "ability_modifier",
        |_, this, (entity, name): (ScriptEntity, String)| {
            let ability = name
                .parse()
                .map_err(|e| LuaError::RuntimeError(format!("Invalid ability name: {e}")))?;
            let scores =
                systems::helpers::get_component::<AbilityScoreMap>(&this.world, entity.into());
            Ok(scores.ability_modifier(&ability))
        },
    );

    methods.add_method("hp_current", |_, this, entity: ScriptEntity| {
        let hp = systems::helpers::get_component::<HitPoints>(&this.world, entity.into());
        Ok(hp.current() as i64)
    });
    methods.add_method("hp_max", |_, this, entity: ScriptEntity| {
        let hp = systems::helpers::get_component::<HitPoints>(&this.world, entity.into());
        Ok(hp.max() as i64)
    });
    // Bloodied: half its Hit Points or fewer remaining
    methods.add_method("bloodied", |_, this, entity: ScriptEntity| {
        Ok(crate::components::health::bloodied::is_bloodied(
            &this.world,
            entity.into(),
        ))
    });

    methods.add_method("size", |_, this, entity: ScriptEntity| {
        let size = systems::helpers::get_component::<CreatureSize>(&this.world, entity.into());
        serde_plain::to_string(&*size)
            .map_err(|e| LuaError::RuntimeError(format!("Failed to serialize size: {e}")))
    });

    methods.add_method("creature_type", |_, this, entity: ScriptEntity| {
        let Ok(creature_type) = this.world.get::<&CreatureType>(entity.into()) else {
            return Ok(None);
        };
        serde_plain::to_string(&*creature_type)
            .map(Some)
            .map_err(|e| LuaError::RuntimeError(format!("Failed to serialize creature type: {e}")))
    });
}

/// Where creatures stand, how they move, who sees whom and what they are to each other
fn position_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    methods.add_method(
        "distance_ft",
        |_, this, (entity, other): (ScriptEntity, ScriptEntity)| {
            Ok(systems::geometry::distance_between_entities(
                &this.world,
                entity.into(),
                other.into(),
            )
            .map(|distance| distance.get::<foot>()))
        },
    );
    methods.add_method(
        "creatures_within",
        |_, this, (entity, feet): (ScriptEntity, f32)| {
            let entity: Entity = entity.into();
            let range = Length::new::<foot>(feet);
            let mut creatures = this
                .world
                .query::<(Entity, &CreatureSize)>()
                .iter()
                .map(|(other, _)| other)
                .filter(|other| *other != entity)
                .filter(|other| !systems::ethereal::apart(&this.world, entity, *other))
                .filter(|other| {
                    systems::geometry::distance_between_entities(&this.world, entity, *other)
                        .is_some_and(|distance| distance <= range)
                })
                .collect::<Vec<_>>();
            // Same order on every run, so scripts stay deterministic under a seed
            creatures.sort_by_key(|creature| creature.to_bits());
            Ok(creatures
                .into_iter()
                .map(ScriptEntity::from)
                .collect::<Vec<_>>())
        },
    );

    methods.add_method("speed_ft", |_, this, entity: ScriptEntity| {
        Ok(systems::movement::speed(this, entity.into())
            .total_speed()
            .get::<foot>())
    });
    methods.add_method_mut(
        "spend_movement",
        |_, this, (entity, feet): (ScriptEntity, f32)| {
            systems::helpers::get_component_mut::<Speed>(&mut this.world, entity.into())
                .record_movement(Length::new::<foot>(feet));
            Ok(())
        },
    );

    // -- Factions --
    methods.add_method(
        "attitude",
        |_, this, (entity, other): (ScriptEntity, ScriptEntity)| {
            let attitude =
                systems::factions::attitude_from_to(&this.world, entity.into(), other.into());
            serde_plain::to_string(&attitude)
                .map_err(|e| LuaError::RuntimeError(format!("Failed to serialize attitude: {e}")))
        },
    );

    methods.add_method("has_moved", |_, this, entity: ScriptEntity| {
        Ok(systems::movement::speed(this, entity.into())
            .moved_this_turn()
            .get::<foot>()
            > 0.0)
    });

    methods.add_method_mut(
        "swap_positions",
        |_, this, (a, b): (ScriptEntity, ScriptEntity)| {
            systems::geometry::swap_positions(&mut this.world, a.into(), b.into());
            Ok(())
        },
    );

    methods.add_method(
        "can_see",
        |_, this, (viewer, target): (ScriptEntity, ScriptEntity)| {
            Ok(systems::vision::can_see(this, viewer.into(), target.into()))
        },
    );
}

/// Fights and turns, and the event a script is asked about
fn turn_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    // The action an event came from, e.g. the attack behind a damage roll
    methods.add_method("event_action", |_, this, event: AnyUserData| {
        event.borrow_scoped(|event: &Event| this.event_log.action_behind(event).cloned())
    });

    // In a fight: the creature is a combatant of an encounter
    methods.add_method("in_combat", |_, this, entity: ScriptEntity| {
        Ok(systems::combat::is_in_combat(this, entity.into()))
    });

    methods.add_method("first_turn_of_fight", |_, this, entity: ScriptEntity| {
        let entity = entity.into();
        Ok(this
            .encounter_for_entity(entity)
            .is_some_and(|encounter| encounter.is_first_turn_of(entity)))
    });

    methods.add_method("is_turn_of", |_, this, entity: ScriptEntity| {
        Ok(this.is_turn_of(entity.into()))
    });

    methods.add_method(
        "spends_the_action",
        |_, this, (entity, action_id, context): (ScriptEntity, String, ActionContext)| {
            let id = parse_id::<ActionId>(&action_id)?;
            Ok(systems::actions::spends_the_action(
                this,
                entity.into(),
                &id,
                &context,
            ))
        },
    );

    methods.add_method(
        "use_once_per_turn",
        |_, this, (entity, key): (ScriptEntity, String)| {
            Ok(this.use_once_per_turn(entity.into(), &key))
        },
    );
}

/// What a Paladin's Channel Divinity asks
fn channel_divinity_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    methods.add_method("sacred_weapon_refusal", |_, this, entity: ScriptEntity| {
        Ok(systems::channel_divinity::refusal(this, entity.into()))
    });
}

/// What a creature holds and wears, and the attacks it makes with it
fn gear_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    methods.add_method("armor_type", |_, this, entity: ScriptEntity| {
        let loadout = systems::loadout::loadout(&this.world, entity.into());
        Ok(match loadout.armor() {
            Some(armor) => armor.armor_type.to_string(),
            None => "None".to_string(),
        })
    });
    methods.add_method(
        "preview_attack_roll",
        |_,
         this,
         (entity, target, context, action_id): (
            ScriptEntity,
            ScriptEntity,
            ActionContext,
            Option<String>,
        )| {
            let (entity, target) = (entity.into(), target.into());

            let (_, mut check) = systems::loadout::loadout(&this.world, entity).attack_roll(
                &this.world,
                entity,
                target,
                &context,
            );

            if let Some(action_id) = action_id {
                check.set_action(parse_id(&action_id)?);
            }

            systems::d20::preview_attack_roll(this, entity, target, &mut check);

            Ok(check)
        },
    );
    methods.add_method(
        "wielding_with_both_hands",
        |_, this, (entity, weapon_kind): (ScriptEntity, String)| {
            let kind = serde_plain::from_str(&weapon_kind.to_lowercase())
                .map_err(|e| LuaError::RuntimeError(format!("Failed to parse WeaponKind: {e}")))?;
            let loadout = systems::loadout::loadout(&this.world, entity.into());
            Ok(loadout.is_wielding_weapon_with_both_hands(&kind))
        },
    );

    methods.add_method_mut(
        "pick_up",
        |_, this, (entity, world_item): (ScriptEntity, ScriptEntity)| {
            Ok(
                systems::inventory::pick_up(this, entity.into(), world_item.into())
                    .ok()
                    .map(|item| item.to_string()),
            )
        },
    );

    methods.add_method_mut("drop_held", |_, this, entity: ScriptEntity| {
        systems::compelled::drop_held(this, entity.into());
        Ok(())
    });

    methods.add_method_mut("resist_compulsion", |_, this, entity: ScriptEntity| {
        systems::compelled::resist(this, entity.into());
        Ok(())
    });

    methods.add_method("held_in_place", |_, this, entity: ScriptEntity| {
        Ok(systems::compelled::held_in_place(this, entity.into()))
    });

    // Pact of the Blade: a bond with a weapon conjured into the main hand, or, with no
    // item, with the magic weapon held there
    methods.add_method_mut(
        "bond_pact_weapon",
        |_, this, (entity, item): (ScriptEntity, Option<String>)| {
            let item = item.map(|item| parse_id::<ItemId>(&item)).transpose()?;
            systems::invocations::bond(this, entity.into(), item);
            Ok(())
        },
    );

    methods.add_method("pact_weapon_bondable", |_, this, entity: ScriptEntity| {
        Ok(systems::invocations::bondable_weapon(&this.world, entity.into()).is_some())
    });

    methods.add_method("martial_arts", |_, this, entity: ScriptEntity| {
        Ok(systems::martial_arts::active(&this.world, entity.into()))
    });
}

/// What an entity holds
fn hand_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    methods.add_method("has_shield", |_, this, entity: ScriptEntity| {
        Ok(systems::loadout::loadout(&this.world, entity.into())
            .shield()
            .is_some())
    });

    methods.add_method("holds_weapon", |_, this, entity: ScriptEntity| {
        let loadout = systems::loadout::loadout(&this.world, entity.into());
        Ok(EquipmentSlot::weapon_slots()
            .iter()
            .filter_map(|slot| loadout.weapon_in_hand(slot))
            .any(|weapon| weapon.is_held()))
    });

    methods.add_method("holds_club_or_staff", |_, this, entity: ScriptEntity| {
        Ok(systems::cantrips::holds_club_or_staff(
            &this.world,
            entity.into(),
        ))
    });

    methods.add_method(
        "attacks_with_finesse_or_ranged_weapon",
        |_, this, (entity, context): (ScriptEntity, ActionContext)| {
            let loadout = systems::loadout::loadout(&this.world, entity.into());
            Ok(context
                .equipped_slot()
                .and_then(|slot| loadout.weapon_in_hand(slot))
                .is_some_and(|weapon| {
                    *weapon.kind() == WeaponKind::Ranged
                        || weapon.has_property(&WeaponProperties::Finesse)
                }))
        },
    );
}

/// Effects put on a creature, looked for, lengthened and taken off
/// Who laid an effect, and with what
fn effect_origin_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    methods.add_method(
        "has_effect_from",
        |_, this, (target, effect_id, applier): (ScriptEntity, String, ScriptEntity)| {
            let id = parse_id::<EffectId>(&effect_id)?;
            Ok(systems::effects::has_effect_from(
                this,
                target.into(),
                &id,
                applier.into(),
            ))
        },
    );

    methods.add_method("caller_of", |_, this, entity: ScriptEntity| {
        Ok(systems::called::caller(&this.world, entity.into()).map(ScriptEntity::from))
    });

    methods.add_method(
        "attack_behind",
        |_, this, (target, effect_id): (ScriptEntity, String)| {
            let id = parse_id::<EffectId>(&effect_id)?;
            let behind = systems::spells::attack_behind(&this.world, target.into(), &id);
            Ok(mlua::Variadic::from_iter(
                behind
                    .map(|(level, bonus)| [i32::from(level), bonus])
                    .into_iter()
                    .flatten(),
            ))
        },
    );
}

fn effect_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    methods.add_method_mut(
        "apply_effect",
        |_,
         this,
         (applier, target, effect_id, source_effect, context): (
            ScriptEntity,
            ScriptEntity,
            String,
            String,
            Value,
        )| {
            apply_effect_impl(
                this,
                applier,
                target,
                parse_id::<EffectId>(&effect_id)?,
                None,
                parse_id::<EffectId>(&source_effect)?,
                get_type_from_value(context)?,
                ActionConditionResolution::Unconditional,
            );
            Ok(())
        },
    );

    methods.add_method_mut(
        "apply_effect_for_turns",
        |_,
         this,
         (applier, target, effect_id, turns, source_effect, context, resolution): (
            ScriptEntity,
            ScriptEntity,
            String,
            i64,
            String,
            Value,
            Value,
        )| {
            if turns <= 0 {
                return Err(LuaError::RuntimeError(
                    "turns must be greater than 0".into(),
                ));
            }
            let resolution = get_type_from_value(resolution)?;
            apply_effect_impl(
                this,
                applier,
                target,
                parse_id::<EffectId>(&effect_id)?,
                Some(turns as u32),
                parse_id::<EffectId>(&source_effect)?,
                get_type_from_value(context)?,
                resolution.unwrap_or(ActionConditionResolution::Unconditional),
            );
            Ok(())
        },
    );

    methods.add_method(
        "has_effect",
        |_, this, (target, effect_id): (ScriptEntity, String)| {
            let id = parse_id::<EffectId>(&effect_id)?;
            Ok(systems::effects::has_effect(this, target.into(), &id))
        },
    );

    methods.add_method_mut(
        "remove_effect",
        |_, this, (target, effect_id): (ScriptEntity, String)| {
            let id = parse_id::<EffectId>(&effect_id)?;
            systems::effects::remove_effects_by_id(this, target.into(), &id);
            Ok(())
        },
    );

    methods.add_method(
        "effect_remaining_duration",
        |_, this, (target, effect_id): (ScriptEntity, String)| {
            let id = parse_id::<EffectId>(&effect_id)?;
            Ok(systems::effects::effect_remaining_duration(
                this,
                target.into(),
                &id,
            ))
        },
    );

    methods.add_method_mut(
        "extend_effect_duration",
        |_, this, (target, effect_id, turns): (ScriptEntity, String, i64)| {
            let id = parse_id::<EffectId>(&effect_id)?;
            systems::effects::extend_effect_duration(
                this,
                target.into(),
                &id,
                &TimeDuration::from_turns(turns as u32),
            );
            Ok(())
        },
    );
}

/// What corrosion takes from a weapon or armor, and what mends it ([`systems::wear`])
fn wear_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    methods.add_method_mut(
        "rust",
        |_, this, (touch, target, reach): (ActionData, ScriptEntity, String)| {
            systems::wear::rust(this, &touch, target.into(), parse_reach(&reach)?);
            Ok(())
        },
    );
    methods.add_method(
        "bears_rustable",
        |_, this, (entity, reach): (ScriptEntity, String)| {
            let reach = parse_reach(&reach)?;
            Ok(systems::wear::bears_rustable(
                &this.world,
                entity.into(),
                Some(reach),
            ))
        },
    );
    methods.add_method_mut("mend", |_, this, entity: ScriptEntity| {
        Ok(systems::wear::mend_most_worn(this, entity.into()))
    });
}

/// What the reactions of the smite spells leave on their target
fn smite_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    // What a smite spell's reaction leaves on the creature the caster has hit
    methods.add_method_mut(
        "searing_smite",
        |_, this, (reaction, target): (ActionData, ScriptEntity)| {
            systems::smites::searing_smite(this, &reaction, target.into());
            Ok(())
        },
    );
    methods.add_method_mut(
        "ensnaring_strike",
        |_, this, (reaction, target): (ActionData, ScriptEntity)| {
            systems::smites::ensnaring_strike(this, &reaction, target.into());
            Ok(())
        },
    );

    methods.add_method_mut(
        "shining_smite",
        |_, this, (reaction, target): (ActionData, ScriptEntity)| {
            systems::smites::shining_smite(this, &reaction, target.into());
            Ok(())
        },
    );
}

/// Damage, healing and saving throws
fn harm_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    methods.add_method_mut(
        "heat_metal",
        |_, this, (cast, target): (ActionData, ScriptEntity)| {
            systems::enchanted_items::heat_metal(this, &cast, target.into());
            Ok(())
        },
    );
    methods.add_method_mut(
        "dissonant_whispers",
        |_, this, (cast, target): (ActionData, ScriptEntity)| {
            systems::dissonant_whispers::flee(this, cast.actor.id(), target.into());
            Ok(())
        },
    );
    methods.add_method_mut("short_rest_benefits", |_, this, entity: ScriptEntity| {
        systems::time::on_rest_end(this, &[entity.into()], &RestKind::Short, None);
        Ok(())
    });

    // Damage no attack or saving throw brings, rolled by the engine: "1",
    // "1d6" or "1d4 + 1" of a damage type (the A5E Box of Bees' sting)
    methods.add_method_mut(
        "take_damage",
        |_, this, (target, amount, damage_type, source): (ScriptEntity, String, String, String)| {
            let damage_type = serde_plain::from_str(&damage_type)
                .map_err(|e| LuaError::RuntimeError(format!("Invalid damage type: {e}")))?;
            systems::health::take_damage_of(
                this,
                target.into(),
                parse_modifier(&amount)?,
                damage_type,
                &parse_source(&source)?,
            );
            Ok(())
        },
    );

    // Hit Points spent, not damage: nothing resists it (the A5E Unliving Rune on a corpse)
    methods.add_method_mut(
        "lose_hit_points",
        |_, this, (target, amount): (ScriptEntity, u32)| {
            systems::health::lose_hit_points(this, target.into(), amount);
            Ok(())
        },
    );

    methods.add_method_mut(
        "heal",
        |_, this, (target, amount): (ScriptEntity, Table)| {
            let target: Entity = target.into();

            let healing_map = parse_modifier_map(amount, target.into(), true)?;

            let healing = healing_map.evaluate();

            let prevented = systems::health::cant_regain_hit_points(&this.world, target);
            let new_life_state =
                systems::health::heal(&mut this.world, target, healing.total() as u32);

            let event = Event::action_result_event(
                EntityIdentifier::from_world(&this.world, target),
                ActionResultComponent::Healing(HealingResult {
                    healing,
                    new_life_state,
                    prevented,
                }),
            );

            this.process_event(event);

            Ok(())
        },
    );

    methods.add_method_mut(
        "saving_throw",
        |lua, this, (entity, kind, dc, callback): (ScriptEntity, String, Table, Function)| {
            let saving_throw = SavingThrowKind::from_str(&kind).map_err(|e| {
                LuaError::RuntimeError(format!("Invalid saving throw kind '{kind}': {e}"))
            })?;
            let dc_map = parse_modifier_map(dc, entity.into(), true)?;

            let dc = D20CheckDC::SavingThrow {
                saving_throw,
                dc: dc_map.evaluate(),
            };

            let event = systems::d20::check(this, entity.into(), &dc);
            let EventKind::D20CheckPerformed { result, .. } = &event.kind else {
                unreachable!("systems::d20::check always produces a D20CheckPerformed");
            };
            let result = result.clone();
            let success = result.is_success(&dc);

            // Logged first so the event log reads save-then-consequences
            this.process_event(event);

            lua.scope(|scope| {
                let engine_state = scope.create_userdata_ref_mut(this)?;
                callback.call::<()>((engine_state, success, result.clone()))
            })
        },
    );
}

/// What a script notes down on a creature between its calls
fn scratchpad_methods<M: UserDataMethods<EngineState>>(methods: &mut M) {
    methods.add_method(
        "scratchpad_get",
        |lua, this, (entity, key): (ScriptEntity, String)| {
            let scratchpad =
                systems::helpers::get_component::<Scratchpad>(&this.world, entity.into());
            match scratchpad.get_scratch_value(&key) {
                Some(ScratchValue::Bool(value)) => value.into_lua(lua),
                Some(ScratchValue::I32(value)) => value.into_lua(lua),
                Some(ScratchValue::F32(value)) => value.into_lua(lua),
                Some(ScratchValue::String(value)) => value.clone().into_lua(lua),
                None => Ok(Value::Nil),
            }
        },
    );

    methods.add_method_mut(
        "scratchpad_set",
        |_, this, (entity, key, value): (ScriptEntity, String, Value)| {
            let scratchpad =
                systems::helpers::get_component_mut::<Scratchpad>(&mut this.world, entity.into());

            match value {
                Value::Boolean(value) => scratchpad.insert::<bool>(key.clone(), value.into()),
                Value::Integer(value) => scratchpad.insert::<i32>(key.clone(), value as i32),
                Value::Number(value) => scratchpad.insert::<f32>(key.clone(), value as f32),
                Value::String(value) => {
                    scratchpad.insert::<String>(key.clone(), value.to_str()?.to_string())
                }
                other => {
                    return Err(LuaError::RuntimeError(format!(
                        "Unsupported scratchpad value type: {}",
                        other.type_name()
                    )));
                }
            }

            Ok(())
        },
    );

    methods.add_method_mut(
        "scratchpad_clear",
        |_, this, (entity, key): (ScriptEntity, String)| {
            systems::helpers::get_component_mut::<Scratchpad>(&mut this.world, entity.into())
                .remove(&key);
            Ok(())
        },
    );
}

fn get_type_from_value<T: UserData + Clone + 'static>(value: Value) -> LuaResult<Option<T>> {
    match value {
        Value::Nil => Ok(None),
        Value::UserData(ud) => {
            let ctx = ud.borrow::<T>()?;
            Ok(Some(ctx.clone()))
        }
        other => Err(LuaError::RuntimeError(format!(
            "Expected {} or nil, got {}",
            std::any::type_name::<T>(),
            other.type_name()
        ))),
    }
}

/// Helper: queue an apply-effect command via the existing system path.
fn apply_effect_impl(
    engine_state: &mut EngineState,
    applier: ScriptEntity,
    target: ScriptEntity,
    effect_id: EffectId,
    turns: Option<u32>,
    source: EffectId,
    context: Option<ActionContext>,
    resolution: ActionConditionResolution,
) {
    let lifetime = match turns {
        Some(t) => EffectLifetimeTemplate::TurnBoundary {
            entity: EffectEntiyReference::Applier,
            boundary: TurnBoundary::Start,
            duration: TimeDuration::from_turns(t),
        },
        None => EffectLifetimeTemplate::Permanent,
    };

    let target_entity: Entity = target.into();

    let result = systems::effects::add_effect_template(
        engine_state,
        applier.into(),
        target_entity,
        ModifierSource::Effect(source),
        &EffectInstanceTemplate {
            effect_id: effect_id.clone(),
            lifetime,
            end_condition: None,
            grapple: None,
        },
        context.as_ref(),
        resolution.clone(),
    );

    match result {
        EffectApplicationResult::Added(_uuid) => {
            engine_state.process_event(Event::action_result_event(
                EntityIdentifier::from_world(&engine_state.world, target_entity),
                ActionResultComponent::Effect(EffectResult {
                    resolution,
                    effects: systems::effects::effect_id_and_children(&effect_id),
                    result: EffectResultKind::Applied,
                }),
            ))
        }

        EffectApplicationResult::RefreshedDuration(_uuid) => {}

        EffectApplicationResult::Immune => {}
    }
}

impl UserData for ResourceAmountMap {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("costs_resource", |_, this, resource_id: String| {
            let id = parse_id::<ResourceId>(&resource_id)?;
            Ok(this
                .get(&id)
                .map(|resource| !resource.is_empty())
                .unwrap_or(false))
        });
        methods.add_method_mut("remove_resource", |_, this, resource: String| {
            this.remove(&parse_id::<ResourceId>(&resource)?);
            Ok(())
        });

        methods.add_method_mut(
            "replace_resource",
            |_, this, (from, to, new_amount): (String, String, String)| {
                let from = parse_id::<ResourceId>(&from)?;
                let to = parse_id::<ResourceId>(&to)?;
                let amount: ResourceAmount = serde_plain::from_str(&new_amount).map_err(|e| {
                    LuaError::RuntimeError(format!("Failed to parse ResourceAmount: {e}"))
                })?;
                this.replace_resource(&from, &to, &amount);
                Ok(())
            },
        );
    }
}

impl UserData for TimeDuration {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("seconds", |_, this| Ok(this.as_seconds()));
        fields.add_field_method_get("turns", |_, this| Ok(this.as_turns()));
    }
}

impl UserData for EffectLifetime {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("duration", |_, this| Ok(this.duration()));
        fields.add_field_method_get("permanent", |_, this| {
            Ok(matches!(this, EffectLifetime::Permanent))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut(
            "set_turns_of",
            |_, this, (whose, turns): (ScriptEntity, u32)| {
                if let EffectLifetime::TurnBoundary {
                    entity,
                    duration,
                    remaining,
                    ..
                } = this
                {
                    *entity = whose.into();
                    *duration = TimeDuration::from_turns(turns);
                    *remaining = *duration;
                }
                Ok(())
            },
        );
        methods.add_method_mut("set_duration", |_, this, value: String| {
            let expression: TimeExpressionDefinition =
                value.parse().map_err(LuaError::RuntimeError)?;
            let time = expression.evaluate_without_variables().map_err(|e| {
                LuaError::RuntimeError(format!("Failed to evaluate time expression: {e}"))
            })?;
            match this {
                EffectLifetime::TurnBoundary {
                    duration,
                    remaining,
                    ..
                } => {
                    *duration = TimeDuration::from_seconds(time.value);
                    *remaining = *duration;
                    Ok(())
                }
                EffectLifetime::Permanent => Err(LuaError::RuntimeError(
                    "Cannot set a duration on a permanent effect lifetime".into(),
                )),
            }
        });
    }
}
