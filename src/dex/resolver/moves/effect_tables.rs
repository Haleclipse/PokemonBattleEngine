//! The declarative status-move keys and Showdown's effect tables, expressed as typed effects
//! where the engine can (the rest recorded as unsupported).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::data::EffectSnapshot;
use crate::dex::model::{
    EffectChance, FollowUp, SecondaryEffect, SecondaryEffectSpec, SecondaryTarget,
    SecondaryTrigger, StatusMoveEffect,
};
use crate::rules::Fraction;
use crate::state::{NonVolatileStatus, Stat, VolatileConditionKind, WeatherKind};

/// Reads the declarative status-move keys out of `other`. Exactly one recognised effect makes
/// the move expressible; zero or several leave it unsupported with the reason recorded.
pub(super) fn resolve_status_effect(
    other: &mut BTreeMap<String, Value>,
    unsupported: &mut Vec<String>,
) -> Option<StatusMoveEffect> {
    let mut effects = Vec::new();
    if let Some(value) = other.remove("status") {
        match value.as_str().and_then(parse_status) {
            Some(status) => effects.push(StatusMoveEffect::SetStatus(status)),
            None => unsupported.push(format!("status-move:status:{value}")),
        }
    }
    if let Some(value) = other.remove("boosts") {
        let mut stages = Vec::new();
        let mut ok = true;
        if let Some(map) = value.as_object() {
            for (stat, delta) in map {
                match (parse_stat(stat), delta.as_i64()) {
                    (Some(stat), Some(delta)) => stages.push((stat, delta as i8)),
                    _ => ok = false,
                }
            }
        } else {
            ok = false;
        }
        if ok && !stages.is_empty() {
            effects.push(StatusMoveEffect::StatStages(stages));
        } else {
            unsupported.push(format!("status-move:boosts:{value}"));
        }
    }
    if let Some(value) = other.remove("volatileStatus") {
        match value.as_str() {
            Some("confusion") => {
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Confusion))
            }
            // Taunt / Encore carry their condition inline (`condition: [onStart, onBeforeMove
            // …]`); the engine implements those handlers as the volatile's lifecycle, so the
            // key is consumed here rather than reported as an unmodelled mechanic.
            Some("taunt") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Taunt));
            }
            Some("encore") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Encore));
            }
            // Yawn's condition (`onStart`, `onEnd`: the sleep when it runs out) and
            // Nightmare's (`onStart`, the residual chip; Gen 2 `onAfterMoveSelf`) are the
            // volatiles' lifecycle (`set_yawn`, `set_nightmare`, the residual schedule).
            Some("yawn") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Yawn));
            }
            Some("nightmare") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Nightmare));
            }
            // Heal Block's condition (`durationCallback`, `onStart`, `onDisableMove`,
            // `onBeforeMove`, `onModifyMove` for a move another one calls — none does in the
            // engine —, the residual tick, `onEnd`, `onTryHeal`, `onRestart`) is the volatile's
            // lifecycle (`set_heal_block`, the request, BeforeMove, `apply_heal`).
            Some("healblock") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::HealBlock));
            }
            // Embargo's condition (`duration`, `onStart`, the residual tick, `onEnd`) is the
            // volatile's lifecycle (`set_embargo`, the residual schedule); the suppression
            // itself is `engine::held_item`'s.
            Some("embargo") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Embargo));
            }
            // Gastro Acid's condition (`onStart`: `-endability` and the ability's `End`; `onCopy`)
            // is the volatile's lifecycle (`set_gastro_acid`, `BattleEngine::hand_over`); the
            // suppression itself is `engine::ignoring_ability`'s.
            Some("gastroacid") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(
                    VolatileConditionKind::GastroAcid,
                ));
            }
            // Tar Shot's condition (`onStart`, `onEffectiveness`) is the volatile's lifecycle and
            // the type-effectiveness step (`hit_gate::effectiveness::tar_shot_factor`).
            Some("tarshot") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::TarShot));
            }
            // Attract's condition (`onStart`, `onBeforeMove`, `onUpdate`, `onEnd`) is the
            // infatuation volatile's lifecycle (`BattleContext::set_attract`, BeforeMove, the
            // source leaving the field).
            Some("attract") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Attract));
            }
            // Defense Curl's condition (`noCopy`, `onRestart` → null: a second one adds
            // nothing) is the mark itself; Aqua Ring's (`onStart`, the residual heal) its
            // lifecycle (`set_marker_volatile`, `ResidualKind::AquaRing`).
            Some("defensecurl") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(
                    VolatileConditionKind::DefenseCurl,
                ));
            }
            // Minimize's condition (`noCopy`, `onRestart` → null, `onSourceModifyDamage`,
            // `onAccuracy`) is the mark, the ModifyDamage chain and `engine::accuracy_roll`.
            Some("minimize") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Minimize));
            }
            Some("aquaring") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::AquaRing));
            }
            // Torment's condition (`noCopy`, `onStart`, `onEnd`, `onDisableMove`) and
            // Imprison's (`noCopy`, `onStart`, `onFoeDisableMove`, `onFoeBeforeMove`) are the
            // volatiles' lifecycle, the request (`choice::disabled_by`) and BeforeMove.
            Some("torment") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Torment));
            }
            Some("imprison") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Imprison));
            }
            // The critical-hit volatiles' conditions (`onStart`, `onModifyCritRatio`, Laser
            // Focus's `onRestart` / `onEnd`) are their lifecycle and `engine::critical_roll`.
            Some("focusenergy") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(
                    VolatileConditionKind::FocusEnergy,
                ));
            }
            Some("dragoncheer") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(
                    VolatileConditionKind::DragonCheer,
                ));
            }
            // Charge's condition (`onStart`, `onRestart`, `onBasePower`, `onAfterMove`,
            // `onMoveAborted`, `onEnd`) is the volatile's lifecycle, the BasePower chain and
            // `MovePipeline::execute`.
            Some("charge") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Charge));
            }
            Some("laserfocus") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(
                    VolatileConditionKind::LaserFocus,
                ));
            }
            // Powder's condition (`onStart`, `onTryMove`) is the volatile and the Shell's TryMove
            // check (DESIGN.md R275).
            Some("powder") => {
                other.remove("condition");
                effects.push(StatusMoveEffect::Volatile(VolatileConditionKind::Powder));
            }
            _ => unsupported.push(format!("status-move:volatile:{value}")),
        }
    }
    if other.remove("forceSwitch") == Some(Value::Bool(true)) {
        effects.push(StatusMoveEffect::ForceSwitch);
    }
    if let Some(value) = other.remove("weather") {
        // Showdown ids; hail (Gen 3-8) and snow (Gen 9) are the one `WeatherKind::Snow`.
        let kind = match value.as_str().map(str::to_ascii_lowercase).as_deref() {
            Some("sunnyday") => Some(WeatherKind::Sun),
            Some("raindance") => Some(WeatherKind::Rain),
            Some("sandstorm") => Some(WeatherKind::Sandstorm),
            Some("hail" | "snowscape") => Some(WeatherKind::Snow),
            _ => None,
        };
        match kind {
            Some(kind) => effects.push(StatusMoveEffect::Weather(kind)),
            None => unsupported.push(format!("status-move:weather:{value}")),
        }
    }
    if let Some(value) = other.remove("heal") {
        let parts = value
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_u64).collect::<Vec<_>>());
        match parts.as_deref() {
            Some([numerator, denominator]) if *denominator > 0 => effects.push(
                StatusMoveEffect::Heal(Fraction::new(*numerator as u16, *denominator as u16)),
            ),
            _ => unsupported.push(format!("status-move:heal:{value}")),
        }
    }
    match effects.as_slice() {
        [_] => effects.pop(),
        [] => {
            unsupported.insert(0, "status-move:no-declarative-effect".into());
            None
        }
        // Stat stages with a status (Toxic Thread) or confusion (Swagger, Flatter).
        [
            StatusMoveEffect::SetStatus(status),
            StatusMoveEffect::StatStages(stages),
        ] => Some(StatusMoveEffect::StagesThen(
            stages.clone(),
            FollowUp::Status(*status),
        )),
        // Stat stages with confusion (Swagger, Flatter), tar (Tar Shot), Defense Curl's or
        // Minimize's mark.
        [
            StatusMoveEffect::StatStages(stages),
            StatusMoveEffect::Volatile(
                kind @ (VolatileConditionKind::Confusion
                | VolatileConditionKind::TarShot
                | VolatileConditionKind::DefenseCurl
                | VolatileConditionKind::Minimize
                | VolatileConditionKind::Charge),
            ),
        ] => Some(StatusMoveEffect::StagesThen(
            stages.clone(),
            FollowUp::Volatile(*kind),
        )),
        _ => {
            unsupported.push("status-move:multiple-effects".into());
            None
        }
    }
}

fn parse_status(status: &str) -> Option<NonVolatileStatus> {
    Some(match status {
        "brn" => NonVolatileStatus::Burn,
        "par" => NonVolatileStatus::Paralysis,
        "psn" => NonVolatileStatus::Poison,
        "tox" => NonVolatileStatus::Toxic,
        "slp" => NonVolatileStatus::Sleep,
        "frz" => NonVolatileStatus::Freeze,
        _ => return None,
    })
}

pub(super) fn parse_stat(stat: &str) -> Option<Stat> {
    Some(match stat {
        "atk" => Stat::Attack,
        "def" => Stat::Defense,
        "spa" => Stat::SpecialAttack,
        "spd" => Stat::SpecialDefense,
        "spe" => Stat::Speed,
        "accuracy" => Stat::Accuracy,
        "evasion" => Stat::Evasion,
        _ => return None,
    })
}

/// Expresses one Showdown effect table as typed `SecondaryEffectSpec`s where the engine can,
/// and records what it cannot. `in_secondaries`: the table is one of the move's `secondaries`;
/// `self_trigger`: when the table's user-directed part lands.
pub(super) fn resolve_effect_table(
    table: &EffectSnapshot,
    label: &str,
    in_secondaries: bool,
    self_trigger: SecondaryTrigger,
    out: &mut Vec<SecondaryEffectSpec>,
    unsupported: &mut Vec<String>,
) {
    let chance = table
        .chance
        .map_or(EffectChance::CERTAIN, EffectChance::percent);
    // Everything one table declares is decided by a single roll.
    let first = out.len();
    let mut recognised = false;

    if let Some(status) = &table.status {
        match parse_status(status) {
            Some(status) => {
                out.push(SecondaryEffectSpec {
                    chance,
                    target: SecondaryTarget::Target,
                    trigger: SecondaryTrigger::PerTargetHit,
                    effect: SecondaryEffect::Status(status),
                    requires: None,
                    shares_roll: out.len() > first,
                    in_secondaries,
                    from_item: false,
                });
                recognised = true;
            }
            None => unsupported.push(format!("{label}:status:{status}")),
        }
    }
    if let Some(boosts) = &table.boosts {
        for (stat, delta) in boosts {
            match parse_stat(stat) {
                Some(stat) => {
                    out.push(SecondaryEffectSpec {
                        chance,
                        target: SecondaryTarget::Target,
                        trigger: SecondaryTrigger::PerTargetHit,
                        effect: SecondaryEffect::StatStage {
                            stat,
                            delta: *delta,
                        },
                        requires: None,
                        shares_roll: out.len() > first,
                        in_secondaries,
                        from_item: false,
                    });
                    recognised = true;
                }
                None => unsupported.push(format!("{label}:boost:{stat}")),
            }
        }
    }
    if let Some(inner) = &table.self_effect {
        // A `self` with its own chance inside a secondary would roll apart from the table's (the
        // move's own `self` has had it moved to the table).
        if inner.chance.is_some() {
            unsupported.push(format!("{label}:self:chance"));
        }
        if let Some(boosts) = &inner.boosts {
            for (stat, delta) in boosts {
                match parse_stat(stat) {
                    Some(stat) => {
                        out.push(SecondaryEffectSpec {
                            chance,
                            target: SecondaryTarget::User,
                            trigger: self_trigger,
                            effect: SecondaryEffect::StatStage {
                                stat,
                                delta: *delta,
                            },
                            requires: None,
                            shares_roll: out.len() > first,
                            in_secondaries,
                            from_item: false,
                        });
                        recognised = true;
                    }
                    None => unsupported.push(format!("{label}:self:boost:{stat}")),
                }
            }
        }
        if let Some(volatile) = &inner.volatile_status {
            // Hyper Beam's recharge turn; Roost's grounding for the turn (only once its heal
            // went through: a status move's `self` lands after an effect).
            let kind = match volatile.as_str() {
                "mustrecharge" => Some(VolatileConditionKind::MustRecharge),
                "roost" => Some(VolatileConditionKind::Roost),
                _ => None,
            };
            if let Some(kind) = kind {
                out.push(SecondaryEffectSpec {
                    chance: EffectChance::CERTAIN,
                    target: SecondaryTarget::User,
                    trigger: self_trigger,
                    effect: SecondaryEffect::Volatile(kind),
                    requires: None,
                    shares_roll: out.len() > first,
                    in_secondaries,
                    from_item: false,
                });
                recognised = true;
            } else {
                unsupported.push(format!("{label}:self:volatile:{volatile}"));
            }
        }
        for callback in &inner.callbacks {
            unsupported.push(format!("{label}:self:callback:{callback}"));
        }
        for key in inner.other.keys() {
            unsupported.push(format!("{label}:self:{key}"));
        }
    }
    if let Some(volatile) = &table.volatile_status {
        let kind = match volatile.as_str() {
            "flinch" => Some(VolatileConditionKind::Flinch),
            "confusion" => Some(VolatileConditionKind::Confusion),
            // Psychic Noise (Heal Block's condition is the move Heal Block's).
            "healblock" => Some(VolatileConditionKind::HealBlock),
            "saltcure" => Some(VolatileConditionKind::SaltCure),
            "syrupbomb" => Some(VolatileConditionKind::SyrupBomb),
            // Sparkling Aria's mark has no condition of its own (the move's `onAfterMove` reads
            // it).
            "sparklingaria" => Some(VolatileConditionKind::SparklingAria),
            _ => None,
        };
        match kind {
            Some(kind) => {
                out.push(SecondaryEffectSpec {
                    chance,
                    target: SecondaryTarget::Target,
                    trigger: SecondaryTrigger::PerTargetHit,
                    effect: SecondaryEffect::Volatile(kind),
                    requires: None,
                    shares_roll: out.len() > first,
                    in_secondaries,
                    from_item: false,
                });
                recognised = true;
            }
            None => unsupported.push(format!("{label}:volatile:{volatile}")),
        }
    }
    for callback in &table.callbacks {
        unsupported.push(format!("{label}:callback:{callback}"));
    }
    for key in table.other.keys() {
        unsupported.push(format!("{label}:{key}"));
    }
    if !recognised && table.self_effect.is_none() && table.volatile_status.is_none() {
        // An effect table the engine cannot see into (e.g. only an `onHit` that was dropped
        // upstream) must not pass as harmless — except `secondary: {}` itself (Gen 7+ Diamond
        // Storm, Stone Axe): nothing to roll for, only there so Sheer Force applies
        // (`ResolvedMove::has_secondaries`).
        let bare_secondary = in_secondaries && table.chance.is_none();
        if table.callbacks.is_empty() && table.other.is_empty() && !bare_secondary {
            unsupported.push(format!("{label}:empty"));
        }
    }
}
