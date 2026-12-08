//! The entry hazards, in the order they were laid, and their damage.

use crate::dex::PokemonType;
use crate::engine;
use crate::engine::battle::engine::BattleEngine;
use crate::engine::context::{BattleContext, EffectSource};
use crate::engine::trace::TraceEvent;
use crate::engine::{
    DamageAmount, DamageFlags, DamageKind, DamageRequest, StatChangeCause, StatChangeRequest,
    environment,
};
use crate::ids::{ItemId, MoveId, PokemonId, SideId};
use crate::state::{NonVolatileStatus, SideCondition, SideConditionKind, Stat};

impl BattleEngine {
    /// Entry hazards in the order they were laid (Showdown runs the side's SwitchIn handlers in
    /// effect order). Spikes / Toxic Spikes / Sticky Web need a grounded target; a grounded
    /// Poison type absorbs Toxic Spikes, Heavy-Duty Boots or not (Toxic Spikes checks the type
    /// before the boots); otherwise the boots skip every hazard. From Gen 5 a hazard that
    /// knocks the Pokémon out stops the rest; Gen 1-4 run them all — damage and status then do
    /// nothing to the fainted Pokémon, but a Poison type still absorbs Toxic Spikes
    /// (`ConditionRules::hazards_stop_at_knock_out`).
    pub(in crate::engine::battle) fn apply_entry_hazards(&mut self, pokemon_id: PokemonId) {
        let Some((side, max_hp, types, grounded, boots)) =
            self.state.pokemon(pokemon_id).map(|pokemon| {
                (
                    pokemon.side,
                    pokemon.max_hp,
                    engine::types_of(&self.state, &self.rules, pokemon),
                    environment::grounded(&self.state, &self.rules, pokemon),
                    engine::held_item_id(&self.state, &self.rules, pokemon_id)
                        == Some(ItemId::HEAVY_DUTY_BOOTS),
                )
            })
        else {
            return;
        };

        let hazards: Vec<SideCondition> = self.state.side(side).conditions.entries().to_vec();
        for hazard in hazards {
            let fainted = self
                .state
                .pokemon(pokemon_id)
                .is_none_or(|pokemon| pokemon.is_fainted());
            if fainted && self.rules.conditions.hazards_stop_at_knock_out {
                return;
            }
            match hazard {
                SideCondition::StealthRock { .. } => {
                    if boots {
                        continue;
                    }
                    let modifier = self
                        .rules
                        .type_chart
                        .combined_effectiveness(PokemonType::Rock, types.iter());
                    if modifier.is_zero() {
                        continue;
                    }
                    let divisor = u32::from(self.rules.conditions.stealth_rock_hp_divisor.max(1));
                    let denominator =
                        divisor.saturating_mul(u32::from(modifier.denominator.max(1)));
                    let raw = u32::from(max_hp).saturating_mul(u32::from(modifier.numerator))
                        / denominator.max(1);
                    let damage = raw.max(1).min(u32::from(u16::MAX)) as u16;
                    self.hazard_damage(side, pokemon_id, SideConditionKind::StealthRock, damage);
                }
                SideCondition::Spikes { layers, .. } => {
                    if !grounded || boots {
                        continue;
                    }
                    let table = self.rules.conditions.spikes_damage_24ths;
                    let index = usize::from(layers.clamp(1, table.len() as u8)) - 1;
                    let damage = (u32::from(max_hp) * u32::from(table[index]) / 24)
                        .max(1)
                        .min(u32::from(u16::MAX)) as u16;
                    self.hazard_damage(side, pokemon_id, SideConditionKind::Spikes, damage);
                }
                SideCondition::ToxicSpikes { layers, .. } => {
                    let absorbs = types.contains(PokemonType::Poison);
                    if !grounded || (boots && !absorbs) {
                        continue;
                    }
                    self.trace.push(TraceEvent::EntryHazardTriggered {
                        side,
                        target: pokemon_id,
                        kind: SideConditionKind::ToxicSpikes,
                        damage: 0,
                    });
                    let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
                    if absorbs {
                        ctx.remove_side_condition(side, SideConditionKind::ToxicSpikes);
                    } else if !types.contains(PokemonType::Steel) {
                        let status = if layers >= 2 {
                            NonVolatileStatus::Toxic
                        } else {
                            NonVolatileStatus::Poison
                        };
                        ctx.try_set_status(
                            pokemon_id,
                            status,
                            EffectSource::SideCondition(SideConditionKind::ToxicSpikes),
                        );
                    }
                }
                SideCondition::StickyWeb { source } => {
                    if !grounded || boots {
                        continue;
                    }
                    self.trace.push(TraceEvent::EntryHazardTriggered {
                        side,
                        target: pokemon_id,
                        kind: SideConditionKind::StickyWeb,
                        damage: 0,
                    });
                    // Gen 9: from the entrant's foe in the first slot — one fainted there and
                    // not yet replaced too (Showdown keeps it in `side.active`: a foe for
                    // Defiant, nobody Mirror Armor sends the drop back to, R-M11-152) — Gen
                    // 6-8 from the setter.
                    let from = if self.rules.conditions.sticky_web_drop_from_foe_lead {
                        let foes = self.state.side(side.other());
                        foes.active[0].or_else(|| foes.fallen.first().copied().flatten())
                    } else {
                        Some(source)
                    };
                    let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
                    ctx.try_change_stat_stage(StatChangeRequest {
                        target: pokemon_id,
                        stat: Stat::Speed,
                        stages: -1,
                        source: from.map_or(
                            EffectSource::SideCondition(SideConditionKind::StickyWeb),
                            |pokemon| EffectSource::Move {
                                pokemon,
                                move_id: MoveId::STICKY_WEB,
                            },
                        ),
                        cause: StatChangeCause::Move,
                    });
                }
                SideCondition::Tailwind { .. }
                | SideCondition::WideGuard { .. }
                | SideCondition::QuickGuard { .. }
                | SideCondition::CraftyShield { .. }
                | SideCondition::MatBlock { .. }
                | SideCondition::Timed { .. } => {}
            }
        }
    }

    pub(in crate::engine::battle) fn hazard_damage(
        &mut self,
        side: SideId,
        target: PokemonId,
        kind: SideConditionKind,
        damage: u16,
    ) {
        self.trace.push(TraceEvent::EntryHazardTriggered {
            side,
            target,
            kind,
            damage,
        });
        let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
        ctx.apply_damage(DamageRequest {
            target,
            amount: DamageAmount(damage),
            kind: DamageKind::EntryHazard,
            source: EffectSource::SideCondition(kind),
            flags: DamageFlags::default(),
        });
    }
}
