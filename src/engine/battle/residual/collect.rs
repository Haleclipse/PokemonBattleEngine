//! Every residual instance on the field collected, and whether its condition still holds or its
//! count runs out.

use crate::engine::battle::engine::BattleEngine;
use crate::ids::PokemonId;
use crate::rules::ResidualKind;
use crate::state::{NonVolatileStatus, VolatileConditionKind};

use super::order::ResidualInstance;

impl BattleEngine {
    pub(in crate::engine::battle) fn collect_residuals(&self) -> Vec<ResidualInstance> {
        let rules = self.rules.residual;
        let mut instances = Vec::new();
        if self.state.field.weather.is_some()
            && let Some((order, sub_order)) = rules.key(ResidualKind::Weather)
        {
            instances.push(ResidualInstance {
                holder: None,
                kind: ResidualKind::Weather,
                order,
                sub_order,
                speed: 0,
                slot: 0,
                position: None,
            });
        }
        for (slot, holder) in self.active_pokemon().into_iter().enumerate() {
            let Some(pokemon) = self.state.pokemon(holder) else {
                continue;
            };
            let speed = self.residual_speed(holder);
            // Gen 3 on the cartridge (issues.md I111): a strike goes by battler (pokeemerald
            // `HandleWishPerishSongOnTurnEnd`), not by speed — distinct keys, no ties.
            let future_battler = self.future_attack_battler(holder);
            // A kind the generation's table does not list has no end-of-turn residual there.
            let mut push = |kind: ResidualKind| {
                let Some((order, sub_order)) = rules.key(kind) else {
                    return;
                };
                let speed = match (kind, future_battler) {
                    (ResidualKind::FutureAttack, Some(battler)) => u32::MAX - battler,
                    _ => speed,
                };
                let position = match kind {
                    ResidualKind::Wish | ResidualKind::FutureAttack => self
                        .state
                        .active_position(holder, &self.rules.topology)
                        .and_then(|position| self.rules.topology.spec(position))
                        .map(|spec| (spec.side, usize::from(spec.slot))),
                    _ => None,
                };
                instances.push(ResidualInstance {
                    holder: Some(holder),
                    kind,
                    order,
                    sub_order,
                    speed,
                    slot,
                    position,
                });
            };
            // The held item as it is: Showdown collects a set-aside item's handler too and
            // skips it as it runs (`singleEvent` asks `ignoringItem()` then), so an item Magic
            // Room stops acts once the room ends earlier in the same residual.
            if let Some(behavior) = pokemon
                .held_item
                .map(|item| crate::engine::item_behavior(&self.rules, item))
            {
                if let Some(participant) = behavior.residual {
                    push(participant.kind);
                } else if matches!(behavior.update, Some(crate::effects::items::ItemUpdate::Eat(trigger)) if trigger.at_turn_end(&self.rules.conditions.berries))
                {
                    // Gen 2's status berries (pokecrystal `HandleHealingItems`, issues.md I33)
                    // and Gen 2-3's PP berries (`HandleMysteryberry`, `ENDTURN_ITEMS1`, I49) at
                    // the end of the turn.
                    push(ResidualKind::Berry);
                }
            }
            // The ability as it is: Showdown collects a suppressed ability's handler too and skips
            // it as it runs (`fieldEvent` asks `suppressingAbility` then), so an ability a
            // Neutralizing Gas stops acts once its holder faints earlier in the same residual.
            if let Some(participant) =
                crate::engine::ability_behavior(&self.rules, crate::engine::raw_ability(pokemon))
                    .residual
            {
                push(participant.kind);
            }
            if pokemon.volatiles.contains(VolatileConditionKind::Ingrain) {
                push(ResidualKind::Ingrain);
            }
            // Dynamax's counter (its own `onResidualPriority: -100`): last among the handlers.
            if pokemon.volatiles.contains(VolatileConditionKind::Dynamax) {
                push(ResidualKind::DynamaxCounter);
            }
            if self.wish_slot(holder).is_some() {
                push(ResidualKind::Wish);
            }
            if self.future_attack_slot(holder).is_some() {
                push(ResidualKind::FutureAttack);
            }
            if pokemon
                .volatiles
                .contains(VolatileConditionKind::PerishSong)
            {
                push(ResidualKind::PerishSong);
            }
            if pokemon.volatiles.contains(VolatileConditionKind::AquaRing) {
                push(ResidualKind::AquaRing);
            }
            if self.state.field.terrain.map(|t| t.kind) == Some(crate::state::TerrainKind::Grassy) {
                push(ResidualKind::GrassyTerrain);
            }
            // A combined Fire Pledge on this Pokémon's side chips it (a Fire type is spared,
            // in the instance's own check): the same side condition, per active Pokémon
            // (Showdown's `onResidual`, DESIGN.md §42.9).
            if self
                .state
                .side(pokemon.side)
                .conditions
                .contains(crate::state::SideConditionKind::FirePledge)
            {
                push(ResidualKind::FirePledge);
            }
            if pokemon.volatiles.contains(VolatileConditionKind::LeechSeed) {
                push(ResidualKind::LeechSeed);
            }
            if pokemon
                .volatiles
                .contains(VolatileConditionKind::PartiallyTrapped)
            {
                push(ResidualKind::PartiallyTrapped);
            }
            if pokemon.volatiles.contains(VolatileConditionKind::Octolock) {
                push(ResidualKind::Octolock);
            }
            match pokemon.status.map(|status| status.kind) {
                Some(NonVolatileStatus::Poison) => push(ResidualKind::Poison),
                Some(NonVolatileStatus::Toxic) => push(ResidualKind::Toxic),
                Some(NonVolatileStatus::Burn) => push(ResidualKind::Burn),
                Some(NonVolatileStatus::Freeze) => push(ResidualKind::FreezeThaw),
                _ => {}
            }
            for (kind, residual) in [
                (VolatileConditionKind::Taunt, ResidualKind::Taunt),
                (VolatileConditionKind::Encore, ResidualKind::Encore),
                (VolatileConditionKind::Disable, ResidualKind::Disable),
                (VolatileConditionKind::Nightmare, ResidualKind::Nightmare),
                (VolatileConditionKind::Curse, ResidualKind::Curse),
                (VolatileConditionKind::Yawn, ResidualKind::Yawn),
                (VolatileConditionKind::HealBlock, ResidualKind::HealBlock),
                (VolatileConditionKind::Embargo, ResidualKind::Embargo),
                (VolatileConditionKind::MagnetRise, ResidualKind::MagnetRise),
                (
                    VolatileConditionKind::Telekinesis,
                    ResidualKind::Telekinesis,
                ),
                (VolatileConditionKind::SaltCure, ResidualKind::SaltCure),
                (VolatileConditionKind::SyrupBomb, ResidualKind::SyrupBomb),
                (VolatileConditionKind::ThroatChop, ResidualKind::ThroatChop),
                (VolatileConditionKind::Roost, ResidualKind::Roost),
                (VolatileConditionKind::Electrify, ResidualKind::Electrify),
                (VolatileConditionKind::Powder, ResidualKind::Powder),
                (VolatileConditionKind::LaserFocus, ResidualKind::LaserFocus),
                (VolatileConditionKind::MicleBerry, ResidualKind::MicleBoost),
                (VolatileConditionKind::Rampage, ResidualKind::Rampage),
                (VolatileConditionKind::Uproar, ResidualKind::Uproar),
            ] {
                if pokemon.volatiles.contains(kind) {
                    push(residual);
                }
            }
        }
        instances
    }

    /// Whether `kind`'s residual on `holder` is a count running out (Showdown `fieldEvent`: the
    /// handler's `duration` reaches 0, `handler.end` runs and the loop goes on with no
    /// `faintMessages()`, R-M10-66): Roost, Electrify and Powder last the turn, the others have
    /// one turn left. Gen 2 on, where the durations are handlers of the residual. Uproar's count
    /// runs out ahead of its callback where it keeps Showdown's `duration` (`run_uproar`; not the
    /// cartridge's Gen 3-4 wake). A rampage is left out: its callback may end it too.
    pub(super) fn count_runs_out(&self, holder: PokemonId, kind: ResidualKind) -> bool {
        if self.rules.residual.durations.is_none() {
            return false;
        }
        let volatile = match kind {
            ResidualKind::Roost | ResidualKind::Electrify | ResidualKind::Powder => return true,
            ResidualKind::Uproar => {
                return self.rules.conditions.uproar.wake != crate::rules::UproarWake::Cartridge
                    && self
                        .state
                        .pokemon(holder)
                        .and_then(|pokemon| pokemon.volatiles.uproar())
                        .is_some_and(|uproar| uproar.turns == 1);
            }
            ResidualKind::Taunt => VolatileConditionKind::Taunt,
            ResidualKind::Encore => VolatileConditionKind::Encore,
            ResidualKind::Disable => VolatileConditionKind::Disable,
            ResidualKind::Yawn => VolatileConditionKind::Yawn,
            ResidualKind::HealBlock => VolatileConditionKind::HealBlock,
            ResidualKind::Embargo => VolatileConditionKind::Embargo,
            ResidualKind::MagnetRise => VolatileConditionKind::MagnetRise,
            ResidualKind::Telekinesis => VolatileConditionKind::Telekinesis,
            ResidualKind::ThroatChop => VolatileConditionKind::ThroatChop,
            ResidualKind::LaserFocus => VolatileConditionKind::LaserFocus,
            ResidualKind::SyrupBomb => VolatileConditionKind::SyrupBomb,
            ResidualKind::MicleBoost => VolatileConditionKind::MicleBerry,
            ResidualKind::PartiallyTrapped => VolatileConditionKind::PartiallyTrapped,
            _ => return false,
        };
        self.state
            .pokemon(holder)
            .and_then(|pokemon| pokemon.volatiles.timed_turns_left(volatile))
            == Some(1)
    }

    /// Whether the volatile or status a residual belongs to is still on its holder.
    pub(super) fn residual_condition_held(&self, holder: PokemonId, kind: ResidualKind) -> bool {
        let Some(pokemon) = self.state.pokemon(holder) else {
            return false;
        };
        let volatile = match kind {
            ResidualKind::Ingrain => VolatileConditionKind::Ingrain,
            ResidualKind::LeechSeed => VolatileConditionKind::LeechSeed,
            ResidualKind::PartiallyTrapped => VolatileConditionKind::PartiallyTrapped,
            ResidualKind::Octolock => VolatileConditionKind::Octolock,
            ResidualKind::PerishSong => VolatileConditionKind::PerishSong,
            ResidualKind::Taunt => VolatileConditionKind::Taunt,
            ResidualKind::Encore => VolatileConditionKind::Encore,
            ResidualKind::Disable => VolatileConditionKind::Disable,
            ResidualKind::Nightmare => VolatileConditionKind::Nightmare,
            ResidualKind::Curse => VolatileConditionKind::Curse,
            ResidualKind::Yawn => VolatileConditionKind::Yawn,
            ResidualKind::HealBlock => VolatileConditionKind::HealBlock,
            ResidualKind::Embargo => VolatileConditionKind::Embargo,
            ResidualKind::MagnetRise => VolatileConditionKind::MagnetRise,
            ResidualKind::Telekinesis => VolatileConditionKind::Telekinesis,
            ResidualKind::SaltCure => VolatileConditionKind::SaltCure,
            ResidualKind::SyrupBomb => VolatileConditionKind::SyrupBomb,
            ResidualKind::ThroatChop => VolatileConditionKind::ThroatChop,
            ResidualKind::Roost => VolatileConditionKind::Roost,
            ResidualKind::Electrify => VolatileConditionKind::Electrify,
            ResidualKind::Powder => VolatileConditionKind::Powder,
            ResidualKind::MicleBoost => VolatileConditionKind::MicleBerry,
            ResidualKind::Rampage => VolatileConditionKind::Rampage,
            ResidualKind::Uproar => VolatileConditionKind::Uproar,
            ResidualKind::Poison | ResidualKind::Toxic => {
                return pokemon.has_status(NonVolatileStatus::Poison)
                    || pokemon.has_status(NonVolatileStatus::Toxic);
            }
            ResidualKind::Burn => return pokemon.has_status(NonVolatileStatus::Burn),
            ResidualKind::FreezeThaw => return pokemon.has_status(NonVolatileStatus::Freeze),
            _ => return true,
        };
        pokemon.volatiles.contains(volatile)
    }
}
