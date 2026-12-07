//! What each hit sets off: the Max Move's and Z-Move's field effects, an item taken, a
//! trap, the struck target's volatile and item reactions, Shell Bell, the user's own
//! effects, a forced switch, and the `DamagingHit` reactions.

use crate::dex::{PrimaryEffect, ResolvedMove};
use crate::engine::context::{BattleContext, EffectSource};
use crate::engine::move_pipeline::MovePipeline;
use crate::engine::move_pipeline::rage::RageHit;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::rules::Fraction;
use crate::state::RandomRequestKind;

impl MovePipeline<'_> {
    /// The move's `onAfterHit` (`MoveBehavior::after_hit`, `takes_item`) after a hit on
    /// `target`'s HP (`on_body`) and the `DamagingHit` reactions — Gen 1-4 before them
    /// (`HitRules::after_hit_before_reactions`) —, or its `onAfterSubDamage` as `target`'s
    /// Substitute took the hit (`after_hit` alone): only while the user stands and unless Sheer
    /// Force dropped the move's secondaries. A hazard is laid with the target as its source
    /// (Showdown's `event.target`).
    pub(super) fn after_hit(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        on_body: bool,
    ) {
        if move_def.flags.sheer_force || self.state.pokemon(actor).is_none_or(|p| p.is_fainted()) {
            return;
        }
        if on_body && let Some(take) = move_def.behavior.takes_item {
            let used_gem = self.gem.is_some();
            let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
            match take {
                crate::effects::moves::ItemTake::KnockOff => ctx.knock_off(actor, target),
                crate::effects::moves::ItemTake::Steal => {
                    ctx.steal_item(actor, target, move_def.id, used_gem);
                }
            }
        }
        let Some(effect) = move_def.behavior.after_hit else {
            return;
        };
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        match effect {
            crate::effects::moves::AfterHitEffect::ClearHazards => ctx.spin_away(actor),
            crate::effects::moves::AfterHitEffect::LayHazard(kind) => {
                if let Some(side) = ctx.side_of(actor) {
                    ctx.lay_hazard(side.other(), kind, target);
                }
            }
            crate::effects::moves::AfterHitEffect::ClearTerrain => {
                ctx.clear_terrain();
            }
        }
    }

    /// A Max Move's own `self.onHit` (DESIGN.md §44.5), which runs only while its user is
    /// Dynamaxed: the side's boost, the foes' drop, a weather or a terrain — on a body it struck
    /// or a Substitute it hit (R-M9-20), among the move's `self` effects (`selfDrops`), before
    /// the secondaries and the hit's `DamagingHit` (R-M8-96).
    pub(super) fn max_move_effect(&mut self, actor: PokemonId, move_def: &ResolvedMove) {
        use crate::effects::moves::MaxMoveEffect;
        let Some(effect) = move_def.behavior.max_move_effect else {
            return;
        };
        let dynamaxed = self.state.pokemon(actor).is_some_and(|pokemon| {
            pokemon
                .volatiles
                .contains(crate::state::VolatileConditionKind::Dynamax)
        });
        if !dynamaxed {
            return;
        }
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        match effect {
            MaxMoveEffect::TeamBoost(stages) => {
                for pokemon in ctx.allies_and_self(actor) {
                    for (stat, delta) in stages {
                        ctx.try_change_stat_stage(crate::engine::StatChangeRequest {
                            target: pokemon,
                            stat: *stat,
                            stages: *delta,
                            source: crate::engine::EffectSource::Move {
                                pokemon: actor,
                                move_id: move_def.id,
                            },
                            cause: crate::engine::StatChangeCause::Move,
                        });
                    }
                }
            }
            MaxMoveEffect::FoeDrop(stages) => {
                for pokemon in ctx.active_foes(actor) {
                    for (stat, delta) in stages {
                        ctx.try_change_stat_stage(crate::engine::StatChangeRequest {
                            target: pokemon,
                            stat: *stat,
                            stages: *delta,
                            source: crate::engine::EffectSource::Move {
                                pokemon: actor,
                                move_id: move_def.id,
                            },
                            cause: crate::engine::StatChangeCause::Move,
                        });
                    }
                }
            }
            MaxMoveEffect::Weather(kind) => {
                ctx.set_weather_by_move(kind, actor);
            }
            MaxMoveEffect::Terrain(kind) => {
                ctx.set_terrain(kind, actor);
            }
        }
    }

    /// A Z-Move's own terrain (Genesis Supernova's `secondary.self.onHit` at 100 %): the move
    /// lays it on the field among its secondaries, before the hit's `DamagingHit` — an Innards
    /// Out that knocks the user out comes too late to stop it (DESIGN.md §44.4, R-M8-96). A
    /// Substitute's hit too: Showdown's `secondaries` walks the `null` it leaves (only `false`
    /// is skipped), and a `self` secondary needs no target (R-M8-137). Sheer Force drops it with
    /// the secondaries.
    pub(super) fn z_move_terrain(&mut self, actor: PokemonId, move_def: &ResolvedMove) {
        let Some(terrain) = move_def.behavior.z_terrain else {
            return;
        };
        if move_def.flags.sheer_force {
            return;
        }
        let kind = match terrain {
            crate::effects::moves::ZTerrain::Psychic => crate::state::TerrainKind::Psychic,
        };
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        ctx.set_terrain(kind, actor);
    }

    /// Incinerate's, Bug Bite / Pluck's and Fling's `onHit` on a body it struck
    /// (`MoveBehavior::burns_item`, `steals_berry`, `fling`).
    pub(super) fn hit_takes_item(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) {
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        if move_def.behavior.burns_item {
            ctx.burn_item(actor, target);
        }
        if move_def.behavior.steals_berry {
            ctx.steal_and_eat_berry(actor, target, move_def.id);
        }
        if move_def.behavior.fling {
            ctx.fling_hits(actor, target);
        }
    }

    /// Gen 2-4 Rapid Spin's `self.onHit`, as the move's self effects land on a hit (Showdown
    /// `selfDrops`, before the secondaries and the target's reactions; a Substitute's hit too).
    /// Thousand Waves / Jaw Lock's `onHit` on the target's body (`MoveBehavior::hit_traps`):
    /// Thousand Waves traps the target, Jaw Lock the user by the target and then the target by
    /// the user — each only if both are still standing (`addVolatile` with a linked status).
    pub(super) fn hit_traps(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) {
        let Some(trap) = move_def.behavior.hit_traps else {
            return;
        };
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        if trap == crate::effects::moves::HitTrap::Mutual {
            let _ = ctx.trap(actor, target);
        }
        let _ = ctx.trap(target, actor);
    }

    /// The struck body's turn-start volatiles (their `onHit`, the `Hit` event of
    /// `runMoveEffects`; DESIGN.md §15.8): a damaging hit costs Focus Punch its focus, a contact
    /// hit burns the attacker of a Beak Blast user, a foe's physical hit arms Shell Trap and
    /// sends its user's action to the front, another Pokémon's hit builds Rage (§15.19).
    pub(super) fn struck_volatile_reactions(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) {
        use crate::dex::MoveCategory;
        use crate::state::VolatileConditionKind;
        let Some(holder) = self.state.pokemon(target) else {
            return;
        };
        let focusing = holder.volatiles.contains(VolatileConditionKind::FocusPunch);
        let beak = holder.volatiles.contains(VolatileConditionKind::BeakBlast);
        let trap = holder.volatiles.contains(VolatileConditionKind::ShellTrap);
        // Only a damaging move's hit on the body gets here (`move.category !== 'Status'`).
        if focusing && let Some(holder) = self.state.pokemon_mut(target) {
            holder.volatiles.lose_focus();
        }
        if beak && crate::engine::move_makes_contact(self.state, self.rules, actor, move_def) {
            let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
            ctx.try_set_status(
                actor,
                crate::state::NonVolatileStatus::Burn,
                crate::engine::EffectSource::Move {
                    pokemon: target,
                    move_id: crate::ids::MoveId::BEAK_BLAST,
                },
            );
        }
        let foe =
            self.state.pokemon(actor).map(|p| p.side) != self.state.pokemon(target).map(|p| p.side);
        if trap
            && foe
            && move_def.category == MoveCategory::Physical
            && self
                .state
                .pokemon_mut(target)
                .is_some_and(|holder| holder.volatiles.arm_shell_trap())
            && self.state.will_move_with(target).is_some()
        {
            self.effects.arm(target);
        }
        self.rage_struck(actor, target, move_def, RageHit::Body);
    }

    /// The target's ability on a hit (`runEvent('Hit')`, `AbilityBehavior::on_hit`) or on its
    /// Substitute's (`runEvent('AfterSubDamage')`, `AbilityBehavior::after_sub_damage`).
    pub(super) fn target_hit_event(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        critical: bool,
        substitute: bool,
    ) {
        let Some(ability) = self.state.pokemon(target).and_then(|p| {
            crate::engine::ability_running_with(self.state, self.rules, p, |b| {
                b.after_sub_damage.is_some() || b.on_hit.is_some()
            })
        }) else {
            return;
        };
        let behavior = crate::engine::ability_behavior(self.rules, ability);
        let handler = if substitute {
            behavior.after_sub_damage
        } else {
            behavior.on_hit
        };
        if let Some(handler) = handler {
            handler(
                &mut BattleContext::new(self.state, self.rules, self.trace),
                target,
                actor,
                critical,
            );
        }
    }

    /// `MoveBehavior::hit_or_sub`: the move's `onHit` on the target's body, or its
    /// `onAfterSubDamage` when a Substitute took the hit.
    pub(super) fn hit_or_sub(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) {
        let Some(effect) = move_def.behavior.hit_or_sub else {
            return;
        };
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        match effect {
            crate::effects::moves::HitOrSubEffect::ClearTerrain => {
                ctx.clear_terrain();
            }
            crate::effects::moves::HitOrSubEffect::SuppressAbilityOfMoved => {
                ctx.core_enforcer(target)
            }
            crate::effects::moves::HitOrSubEffect::SplashAdjacentAllies => {
                ctx.flame_burst(actor, target)
            }
        }
    }

    /// The holder's Air Balloon on a move's hit its Substitute took (`onAfterSubDamage`): it
    /// pops — on one target or on each of a spread move's (R-M10-50).
    pub(super) fn substitute_pops_balloon(&mut self, target: PokemonId) {
        if crate::engine::item_handler(self.state, self.rules, target, |b| b.pops_on_substitute_hit)
        {
            BattleContext::new(self.state, self.rules, self.trace).pop_air_balloon(target);
        }
    }

    /// The holder's item in the same `runEvent('Hit')`, after its ability's (Showdown orders an
    /// ability's handler before an item's): Enigma Berry's `onHit`, Sticky Barb's (Gen 5+:
    /// `ItemTransferRules::sticky_barb_after_contact_abilities`).
    pub(super) fn item_hit_event(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        damage: u16,
        type_effectiveness: Fraction,
    ) {
        if !self.holder_item_answers(move_def) {
            return;
        }
        let Some((_, behavior)) =
            crate::engine::held_item_with(self.state, self.rules, target, |b| {
                b.sticks_to_contact || b.on_hit.is_some()
            })
        else {
            return;
        };
        let sticky = behavior.sticks_to_contact
            && !self
                .rules
                .conditions
                .items
                .sticky_barb_after_contact_abilities;
        let handler = behavior.on_hit;
        if handler.is_none() && !sticky {
            return;
        }
        let hit = crate::engine::DamagingHit {
            holder: target,
            attacker: actor,
            move_id: move_def.id,
            move_type: move_def.move_type,
            category: move_def.category,
            contact: crate::engine::move_makes_contact(self.state, self.rules, actor, move_def),
            padded: move_def.flags.contact
                && !crate::engine::move_makes_contact(self.state, self.rules, actor, move_def),
            wind: move_def.flags.wind,
            damage,
            earlier_damage: 0,
            super_effective: {
                let effectiveness = self.hit_effectiveness(target, type_effectiveness);
                effectiveness.numerator > effectiveness.denominator
            },
            fixed_damage: move_def.fixed_damage.is_some(),
            has_secondaries: move_def.has_secondaries,
        };
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        if let Some(handler) = handler {
            handler(&mut ctx, hit);
        }
        if sticky {
            ctx.sticky_barb_transfer(hit);
        }
    }

    /// Shell Bell's heal off the damage `dealt` (one entry per heal: Gen 3's hits are healed one
    /// by one), each an eighth, at least 1 (Showdown `heal`, pokeplatinum `BattleSystem_Divide`),
    /// while the holder stands below its max HP.
    pub(in crate::engine::move_pipeline) fn shell_bell(&mut self, actor: PokemonId, dealt: &[u16]) {
        let Some((item, share)) =
            crate::engine::held_item_with(self.state, self.rules, actor, |b| {
                b.heals_off_damage_dealt.is_some()
            })
            .and_then(|(item, behavior)| behavior.heals_off_damage_dealt.map(|s| (item, s)))
        else {
            return;
        };
        for &damage in dealt {
            if damage == 0 || self.state.pokemon(actor).is_none_or(|p| p.is_fainted()) {
                continue;
            }
            let amount = share.apply_u16(damage).max(1);
            BattleContext::new(self.state, self.rules, self.trace).apply_heal(
                crate::engine::HealRequest {
                    target: actor,
                    amount,
                    source: crate::engine::EffectSource::Item {
                        pokemon: actor,
                        item,
                    },
                    direct: false,
                },
            );
        }
    }

    pub(super) fn self_clears_hazards(&mut self, actor: PokemonId, move_def: &ResolvedMove) {
        if move_def.behavior.self_clears_hazards {
            BattleContext::new(self.state, self.rules, self.trace).spin_away(actor);
        }
    }

    /// Burn Up, Double Shock's `self.onHit`: the user's types without the added one
    /// (`getTypes(true)`, Roost's view included) with this type turned into `???` (`setType`,
    /// which Arceus refuses).
    pub(super) fn self_loses_type(&mut self, actor: PokemonId, move_def: &ResolvedMove) {
        let Some(lost) = move_def.behavior.burns_up else {
            return;
        };
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        let Some(types) = ctx.types(actor) else {
            return;
        };
        let mut left = types.without_added().map(|t| {
            if t == lost {
                crate::dex::PokemonType::Typeless
            } else {
                t
            }
        });
        let types = match (left.next(), left.next()) {
            (Some(primary), Some(secondary)) => {
                crate::state::PokemonTypes::dual(primary, secondary)
            }
            (Some(primary), None) => crate::state::PokemonTypes::mono(primary),
            (None, _) => return,
        };
        ctx.set_type(
            actor,
            types,
            crate::engine::EffectSource::Move {
                pokemon: actor,
                move_id: move_def.id,
            },
        );
    }

    /// The target's ability and item react to a hit that reached its HP (Rough Skin, Rocky
    /// Helmet …), ability first (Showdown `onDamagingHitOrder`). Runs even on the hit that
    /// fainted the holder; each reaction checks the attacker is still standing.
    /// Showdown `forceSwitch` (Dragon Tail, Circle Throw): after the secondaries and before
    /// `DamagingHit`, a target that took the hit is ordered out if it and the user still stand
    /// — so a user its target's Rough Skin then knocks out still drags it.
    pub(super) fn force_switch_step(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) {
        if !move_def.force_switch
            || move_def.primary_effect != PrimaryEffect::Damage
            || self.state.pokemon(actor).is_none_or(|p| p.is_fainted())
        {
            return;
        }
        let source = EffectSource::Move {
            pokemon: actor,
            move_id: move_def.id,
        };
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        ctx.request_drag_out(target, source);
    }

    /// Whether the hit target's item answers the hit (its `Hit` / `DamagingHit` handlers):
    /// not for a Gen 4 foreseen strike (`ItemTransferRules::foreseen_strike_skips_hit_items`).
    fn holder_item_answers(&self, move_def: &ResolvedMove) -> bool {
        !(move_def.flags.future_move && self.rules.conditions.items.foreseen_strike_skips_hit_items)
    }

    /// `damage`: this hit's and the move's earlier hits' on the holder.
    pub(super) fn run_damaging_hit_reactions(
        &mut self,
        attacker: PokemonId,
        holder: PokemonId,
        move_def: &ResolvedMove,
        (damage, earlier_damage): (u16, u16),
        type_effectiveness: Fraction,
    ) {
        let (ability, handlers, held_item) = match self.state.pokemon(holder) {
            Some(pokemon) => (
                crate::engine::raw_ability(pokemon),
                crate::engine::ability_handlers(self.state, self.rules, pokemon),
                crate::engine::held_item_id(self.state, self.rules, holder),
            ),
            None => return,
        };
        let hit = crate::engine::DamagingHit {
            holder,
            attacker,
            move_id: move_def.id,
            move_type: move_def.move_type,
            category: move_def.category,
            contact: crate::engine::move_makes_contact(self.state, self.rules, attacker, move_def),
            padded: move_def.flags.contact
                && !crate::engine::move_makes_contact(self.state, self.rules, attacker, move_def),
            wind: move_def.flags.wind,
            damage,
            earlier_damage,
            super_effective: {
                let effectiveness = self.hit_effectiveness(holder, type_effectiveness);
                effectiveness.numerator > effectiveness.denominator
            },
            fixed_damage: move_def.fixed_damage.is_some(),
            has_secondaries: move_def.has_secondaries,
        };
        let reactors = crate::engine::chance_reactors(self.state, self.rules, attacker, holder);
        // Static / Flame Body / Poison Point (ability order 1, so before any item): the chance
        // is rolled whenever the hit qualifies, whether or not the status can then take
        // (Showdown `randomChance` before `trySetStatus`).
        if let Some(status) = handlers.contact_status {
            let needs_damage = self.rules.hits.contact_reaction_needs_damage;
            let attacker_down = self.rules.hits.contact_status_needs_living_attacker
                && self.state.pokemon(attacker).is_none_or(|p| p.is_fainted());
            if hit.contact && !(needs_damage && damage == 0) && !attacker_down {
                let chance = self.rules.status.lifecycle.contact_status_chance;
                let triggered = self.state.rng.roll_ratio_for(
                    RandomRequestKind::ContactReaction,
                    chance.numerator,
                    chance.denominator,
                );
                self.trace.push(TraceEvent::ContactReactionChecked {
                    holder,
                    attacker,
                    ability,
                    triggered,
                });
                if triggered {
                    BattleContext::new(self.state, self.rules, self.trace)
                        .inflict_status_by_ability(holder, attacker, status, ability);
                }
            }
        }
        // `(order, from the item, handler)`.
        let mut reactions: Vec<(i16, bool, crate::engine::DamagingHitReactionHandler)> = Vec::new();
        if let Some(ordered) = handlers.damaging_hit_reaction {
            reactions.push((ordered.priority, false, ordered.handler));
        }
        if let Some(item) = held_item
            && self.holder_item_answers(move_def)
            && let Some(ordered) =
                crate::engine::item_behavior(self.rules, item).damaging_hit_reaction
        {
            reactions.push((ordered.priority, true, ordered.handler));
        }
        reactions.sort_by_key(|(priority, _, _)| *priority);
        // The unordered ones as Showdown collects them: the holder's ability's chance reactions
        // before its item's (Cursed Body disables before a Jaboca Berry knocks the attacker
        // out, R-M11-89), the attacker's own last.
        let mut holder_chances = Some(reactors);
        for (priority, from_item, handler) in reactions {
            if from_item
                && priority == crate::effects::abilities::UNORDERED_REACTION
                && let Some(reactors) = holder_chances.take()
            {
                self.run_holder_chance_reactions(attacker, holder, move_def, damage, reactors);
            }
            let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
            handler(&mut ctx, hit);
        }
        if let Some(reactors) = holder_chances {
            self.run_holder_chance_reactions(attacker, holder, move_def, damage, reactors);
        }
        self.run_attacker_chance_reaction(attacker, holder, move_def, reactors);
        // Gen 4 Sticky Barb, after the contact abilities (issues.md I100).
        if self
            .rules
            .conditions
            .items
            .sticky_barb_after_contact_abilities
            && self.holder_item_answers(move_def)
            && crate::engine::item_handler(self.state, self.rules, holder, |b| b.sticks_to_contact)
        {
            BattleContext::new(self.state, self.rules, self.trace).sticky_barb_transfer(hit);
        }
    }
}
