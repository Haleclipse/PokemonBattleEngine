//! The stat modifiers of a hit: every `ModifyAtk` / `ModifySpA` and `ModifyDef` / `ModifySpD`
//! participant, with the Ruin abilities, Flower Gift, Flash Fire and the paradox boosts.

use crate::dex::{MoveCategory, ResolvedMove};
use crate::effects;
use crate::engine::context::OffensiveStatContext;
use crate::engine::modifier::{ModifierDescriptor, ModifierSource, ModifierStage};
use crate::engine::move_pipeline::pipeline::MovePipeline;
use crate::ids::PokemonId;
use crate::rules::TypeItemStage;

impl<'a> MovePipeline<'a> {
    /// Every `ModifyAtk` / `ModifySpA` participant of the hit, unsorted, with its 4096-based
    /// modifier: the user's ability (`onModifyAtk`, data boosts), the target's (Thick Fat's
    /// `onSourceModifyAtk`), a Ruin ability, a Paradox volatile, the user's item, its species
    /// item and Gen 3's type-boosting item.
    pub(in crate::engine::move_pipeline) fn offense_participants(
        &self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        actor_ability: Option<crate::ids::AbilityId>,
        actor_item: Option<crate::ids::ItemId>,
    ) -> Vec<(ModifierDescriptor, u32)> {
        let mut offense_participants: Vec<(ModifierDescriptor, u32)> = Vec::new();
        {
            let mut ctx =
                OffensiveStatContext::new(self.state, self.rules, actor, target, move_def);
            if let Some(ability) = actor_ability {
                let behavior = crate::engine::ability_behavior(self.rules, ability);
                let source = ModifierSource::AbilityInstance {
                    holder: actor,
                    ability,
                };
                if let Some(ordered) = behavior.modify_offense
                    && let Some(modifier) = effects::abilities::modify_offense(behavior, &mut ctx)
                {
                    offense_participants.push((
                        ModifierDescriptor::new(
                            ModifierStage::OffensiveStat,
                            source,
                            ordered.priority,
                        ),
                        modifier,
                    ));
                }
                // Gorilla Tactics' `onModifyAtk`: no boost while the holder is Dynamaxed
                // (§44.5).
                if let Some(offense) = behavior.offense_boost
                    && !(behavior.boost_suspended_by_dynamax
                        && crate::engine::dynamaxed(self.state, actor))
                    && let Some(modifier) =
                        offense.modifier_for(self.state, self.rules, actor, target, move_def)
                {
                    offense_participants.push((
                        ModifierDescriptor::new(
                            ModifierStage::OffensiveStat,
                            source,
                            offense.priority(self.rules),
                        ),
                        modifier,
                    ));
                }
            }
            // The target's ability (`onSourceModifyAtk` / `onSourceModifySpA`: Thick Fat).
            if let Some(ability) = self.state.pokemon(target).and_then(|p| {
                crate::engine::ability_running_with(self.state, self.rules, p, |b| {
                    b.foe_offense.is_some()
                })
            }) && let Some(boost) =
                crate::engine::ability_behavior(self.rules, ability).foe_offense
                && let Some(modifier) =
                    boost.modifier_for(self.state, self.rules, target, actor, move_def)
            {
                offense_participants.push((
                    ModifierDescriptor::new(
                        ModifierStage::OffensiveStat,
                        ModifierSource::AbilityInstance {
                            holder: target,
                            ability,
                        },
                        boost.priority,
                    ),
                    modifier,
                ));
            }
            // Tablets / Vessel of Ruin: the stat the event modifies follows the move's category
            // (Body Press's Defense is modified as Attack).
            let stat = if move_def.category == MoveCategory::Physical {
                crate::state::Stat::Attack
            } else {
                crate::state::Stat::SpecialAttack
            };
            if let Some(entry) = self.ruin(actor, stat, ModifierStage::OffensiveStat) {
                offense_participants.push(entry);
            }
            // Flower Gift on the user's side (`onAllyModifyAtk`, priority 3): Attack only.
            if stat == crate::state::Stat::Attack {
                offense_participants.extend(self.flower_gift(
                    actor,
                    ModifierStage::OffensiveStat,
                    3,
                ));
            }
            // Quark Drive's / Protosynthesis's volatile on the user's raised stat (`onModifyAtk`
            // / `onModifySpA`, priority 5).
            if let Some(entry) = self.paradox_boost(actor, stat, ModifierStage::OffensiveStat, 5) {
                offense_participants.push(entry);
            }
            // Flash Fire's volatile on a Fire move (Gen 5+ `onModifyAtk` / `onModifySpA`,
            // priority 5).
            if self.rules.conditions.flash_fire.boost == crate::rules::FlashFireBoost::OffensiveStat
                && self.flash_fire_boosts(actor, move_def)
            {
                offense_participants.push((
                    ModifierDescriptor::new(
                        ModifierStage::OffensiveStat,
                        ModifierSource::Volatile(crate::state::VolatileConditionKind::FlashFire),
                        5,
                    ),
                    6144,
                ));
            }
            if let Some(item) = actor_item {
                let behavior = crate::engine::item_behavior(self.rules, item);
                // The Choice items' `onModifyAtk` / `onModifySpA`: no boost while the holder is
                // Dynamaxed (§44.5).
                if let Some(ordered) = behavior.modify_offense
                    && !(behavior.boosts_suspended_by_dynamax
                        && crate::engine::dynamaxed(self.state, actor))
                    && let Some(modifier) = effects::items::modify_offense(behavior, &mut ctx)
                {
                    offense_participants.push((
                        ModifierDescriptor::new(
                            ModifierStage::OffensiveStat,
                            ModifierSource::ItemInstance {
                                holder: actor,
                                item,
                            },
                            ordered.priority,
                        ),
                        modifier,
                    ));
                }
                // A species' own item (Light Ball, Thick Club, Deep Sea Tooth …), on the stat
                // the event modifies.
                let boost = if stat == crate::state::Stat::Attack {
                    behavior.attack_boost
                } else {
                    behavior.special_attack_boost
                };
                if let Some(boost) = boost
                    && let Some(modifier) = self
                        .state
                        .pokemon(actor)
                        .and_then(|p| boost.modifier_for(self.rules, p))
                {
                    offense_participants.push((
                        ModifierDescriptor::new(
                            ModifierStage::OffensiveStat,
                            ModifierSource::ItemInstance {
                                holder: actor,
                                item,
                            },
                            boost.priority,
                        ),
                        modifier,
                    ));
                }
                // Gen 3: a type-boosting item multiplies the attacking stat (×1.1, Sea Incense
                // ×1.05): the gen3 mod's `onModifyAtk` / `onModifySpA` (priority 1), pokeemerald's
                // `sHoldEffectToType` in `CalculateBaseDamage` — a Guts holder's Silk Scarf comes
                // before the Guts (R-M11-79, issues.md I218).
                if self.rules.damage.type_item_stage == TypeItemStage::OffensiveStat
                    && let Some(boost) = behavior.base_power_boost
                    && boost.filter == effects::items::BoostFilter::MoveType(move_def.move_type)
                {
                    offense_participants.push((
                        ModifierDescriptor::new(
                            ModifierStage::OffensiveStat,
                            ModifierSource::ItemInstance {
                                holder: actor,
                                item,
                            },
                            1,
                        ),
                        boost.stat_numerator,
                    ));
                }
            }
        }
        offense_participants
    }

    /// Every `ModifyDef` / `ModifySpD` participant on the stat the move reads, unsorted: the
    /// target's ability on its Defense (`onModifyDef`: Marvel Scale, Fur Coat), Sword / Beads of
    /// Ruin, a Paradox volatile, the target's item (Metal Powder, Deep Sea Scale, Gen 3-6 Soul
    /// Dew, Eviolite).
    pub(in crate::engine::move_pipeline) fn defense_participants(
        &self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Vec<(ModifierDescriptor, u32)> {
        let defends_with_defense = match move_def.stat_sources.defense_stat {
            Some(stat) => stat == crate::engine::Stat::Defense,
            None => move_def.category == MoveCategory::Physical,
        };
        let mut defense_participants: Vec<(ModifierDescriptor, u32)> = Vec::new();
        if defends_with_defense
            && let Some(ability) = self.state.pokemon(target).and_then(|p| {
                crate::engine::ability_running_with(self.state, self.rules, p, |b| {
                    b.defense_boost.is_some()
                })
            })
            && let Some(boost) = crate::engine::ability_behavior(self.rules, ability).defense_boost
            && let Some(modifier) =
                boost.modifier_for(self.state, self.rules, target, actor, move_def)
        {
            defense_participants.push((
                ModifierDescriptor::new(
                    ModifierStage::DefensiveStat,
                    ModifierSource::AbilityInstance {
                        holder: target,
                        ability,
                    },
                    boost.priority,
                ),
                modifier,
            ));
        }
        let stat = if defends_with_defense {
            crate::state::Stat::Defense
        } else {
            crate::state::Stat::SpecialDefense
        };
        if let Some(entry) = self.ruin(target, stat, ModifierStage::DefensiveStat) {
            defense_participants.push(entry);
        }
        if let Some(entry) = self.paradox_boost(target, stat, ModifierStage::DefensiveStat, 6) {
            defense_participants.push(entry);
        }
        // Flower Gift on the target's side (`onAllyModifySpD`, priority 4).
        if stat == crate::state::Stat::SpecialDefense {
            defense_participants.extend(self.flower_gift(target, ModifierStage::DefensiveStat, 4));
        }
        // The target's item (Metal Powder, Deep Sea Scale, Gen 3-6 Soul Dew).
        if let Some(pokemon) = self.state.pokemon(target)
            && let Some((item, behavior)) =
                crate::engine::held_item_with(self.state, self.rules, target, |b| {
                    b.defense_boost.is_some()
                        || b.special_defense_boost.is_some()
                        || b.unevolved_defenses.is_some()
                })
        {
            let boost = if defends_with_defense {
                behavior.defense_boost
            } else {
                behavior.special_defense_boost
            };
            if let Some(boost) = boost
                && let Some(modifier) = boost.modifier_for(self.rules, pokemon)
            {
                defense_participants.push((
                    ModifierDescriptor::new(
                        ModifierStage::DefensiveStat,
                        ModifierSource::ItemInstance {
                            holder: target,
                            item,
                        },
                        boost.priority,
                    ),
                    modifier,
                ));
            }
            // Eviolite: either defense of a holder that is not fully evolved.
            if let Some(boost) = behavior.unevolved_defenses
                && pokemon
                    .species
                    .and_then(|species| self.dex.species_by_id(species))
                    .is_some_and(|species| species.nfe)
            {
                defense_participants.push((
                    ModifierDescriptor::new(
                        ModifierStage::DefensiveStat,
                        ModifierSource::ItemInstance {
                            holder: target,
                            item,
                        },
                        boost.priority,
                    ),
                    boost.numerator,
                ));
            }
        }
        defense_participants
    }

    /// A Ruin ability lowering `pokemon`'s `stat` in this damage calculation (Showdown
    /// `onAnyModifyAtk` … `onAnyModifySpD`, priority 0): an active holder, unless `pokemon`
    /// has that ability itself.
    fn ruin(
        &self,
        pokemon: PokemonId,
        stat: crate::state::Stat,
        stage: ModifierStage,
    ) -> Option<(ModifierDescriptor, u32)> {
        let own = self
            .state
            .pokemon(pokemon)
            .and_then(|p| crate::engine::ability_handler(self.state, self.rules, p, |b| b.ruin));
        if own == Some(stat) {
            return None;
        }
        let (holder, ability) =
            crate::engine::active_holder(self.state, self.rules, |b| b.ruin == Some(stat))?;
        Some((
            ModifierDescriptor::new(
                stage,
                ModifierSource::AbilityInstance { holder, ability },
                0,
            ),
            effects::abilities::RUIN,
        ))
    }

    /// Flower Gift (§23.6): ×1.5 for `pokemon` in the sun it sees, from each active holder on its
    /// side (itself included; Gen 5+ a Cherrim), or once for them all
    /// (`FlowerGiftRules::once_per_side`).
    fn flower_gift(
        &self,
        pokemon: PokemonId,
        stage: ModifierStage,
        priority: i16,
    ) -> Vec<(ModifierDescriptor, u32)> {
        let rules = self.rules.weather.flower_gift;
        let Some(side) = self.state.pokemon(pokemon).map(|p| p.side) else {
            return Vec::new();
        };
        if crate::engine::weather_for(self.state, self.rules, pokemon)
            != Some(crate::state::WeatherKind::Sun)
        {
            return Vec::new();
        }
        let mut boosts: Vec<(ModifierDescriptor, u32)> = self
            .state
            .side(side)
            .active
            .iter()
            .flatten()
            .filter_map(|holder| self.state.pokemon(*holder))
            .filter(|holder| {
                !holder.is_fainted()
                    && if stage != ModifierStage::DefensiveStat && rules.attack_ignores_mold_breaker
                    {
                        crate::engine::active_ability_handler(self.state, self.rules, holder, |b| {
                            b.flower_gift
                        })
                    } else {
                        crate::engine::ability_handler(self.state, self.rules, holder, |b| {
                            b.flower_gift
                        })
                    }
                    && (!rules.holder_must_be_cherrim
                        || matches!(
                            holder.species,
                            Some(
                                crate::ids::SpeciesId::CHERRIM
                                    | crate::ids::SpeciesId::CHERRIM_SUNSHINE
                            )
                        ))
            })
            .map(|holder| {
                (
                    ModifierDescriptor::new(
                        stage,
                        ModifierSource::AbilityInstance {
                            holder: holder.id(),
                            ability: crate::engine::raw_ability(holder),
                        },
                        priority,
                    ),
                    6144,
                )
            })
            .collect();
        if rules.once_per_side {
            boosts.truncate(1);
        }
        boosts
    }

    /// Whether `actor`'s Flash Fire boost applies to `move_def` (a Fire move): its volatile — from
    /// Gen 5 while the ability still runs (the base condition's `attacker.hasAbility('flashfire')`:
    /// Neutralizing Gas leaves the volatile in place but turns the boost off, R-M11-211; the gen4
    /// mod's `onModifyDamagePhase1` asks nothing more).
    pub(in crate::engine::move_pipeline) fn flash_fire_boosts(
        &self,
        actor: PokemonId,
        move_def: &ResolvedMove,
    ) -> bool {
        let needs_ability =
            self.rules.conditions.flash_fire.boost == crate::rules::FlashFireBoost::OffensiveStat;
        move_def.move_type == crate::dex::PokemonType::Fire
            && self.state.pokemon(actor).is_some_and(|p| {
                p.volatiles
                    .contains(crate::state::VolatileConditionKind::FlashFire)
                    && (!needs_ability
                        || crate::engine::ability_active(self.state, self.rules, p)
                            == Some(crate::ids::AbilityId::FLASH_FIRE))
            })
    }

    /// Quark Drive's or Protosynthesis's volatile raising `pokemon`'s `stat` in this damage
    /// calculation (×5325 / 4096 at `priority`: 5 for Attack / Special Attack, 6 for the
    /// defenses) — not while `pokemon`'s ability is ignored (its handlers ask `ignoringAbility()`:
    /// Neutralizing Gas leaves the volatile in place).
    fn paradox_boost(
        &self,
        pokemon: PokemonId,
        stat: crate::state::Stat,
        stage: ModifierStage,
        priority: i16,
    ) -> Option<(ModifierDescriptor, u32)> {
        let holder = self.state.pokemon(pokemon)?;
        let (kind, raised) = holder.volatiles.paradox_boost()?;
        (raised == stat && !crate::engine::ignoring_ability(self.state, self.rules, holder)).then(
            || {
                (
                    ModifierDescriptor::new(stage, ModifierSource::Volatile(kind), priority),
                    5325,
                )
            },
        )
    }
}
