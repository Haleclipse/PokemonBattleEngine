//! What the effect handlers are handed: a damaging hit's and an after-hit's record, the
//! handler types that take them, and the narrow read-only contexts of the modifier phases
//! (stat changes, TryHit, the offensive stat, the base power).

use crate::dex::{MoveCategory, PokemonType, ResolvedMove};
use crate::engine::mutation::{
    DamageDecision, DamageRequest, StatChangeCause, StatChangeRequest, TryStatChangeResult,
};
use crate::ids::{MoveId, PokemonId};
use crate::rules::{EffectRules, ResolvedRules};
use crate::state::{BattleState, NonVolatileStatus, Stat, TerrainKind};

use super::battle_context::BattleContext;
use super::effect_source::EffectSource;

/// One hit that reached a Pokémon's HP, handed to the target's ability / item reactions
/// (ROADMAP §6.5: Rough Skin, Iron Barbs, Rocky Helmet …). Runs once per hit of a multi-hit
/// move, after the hit's secondaries, ability before item (Showdown `onDamagingHitOrder`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamagingHit {
    pub holder: PokemonId,
    pub attacker: PokemonId,
    pub move_id: MoveId,
    /// The move's type and category as it was used (after the user's ability retyped it;
    /// Shell Side Arm may have turned physical).
    pub move_type: PokemonType,
    pub category: MoveCategory,
    pub contact: bool,
    /// A contact move made no contact through the attacker's Protective Pads
    /// (`engine::move_makes_contact`): `padded_contact` announces both (R-M10-44).
    pub padded: bool,
    /// Showdown's `wind` flag (Wind Power).
    pub wind: bool,
    pub damage: u16,
    /// The HP the move's earlier hits took from the holder (a multi-hit move; Showdown
    /// `move.totalDamage` before this hit).
    pub earlier_damage: u16,
    /// The hit was super effective (Showdown `getMoveHitData(move).typeMod > 0`).
    pub super_effective: bool,
    /// The move deals a fixed damage (Showdown `move.damage` / `damageCallback`).
    pub fixed_damage: bool,
    /// The move as used has a secondary effect (Showdown `move.secondaries`; Sheer Force took
    /// them away).
    pub has_secondaries: bool,
}

/// An ability or item reacting to a hit that reached its holder's HP (Rough Skin, Rocky
/// Helmet).
/// Showdown: `onDamagingHit`.
pub type DamagingHitReactionHandler = for<'a> fn(&mut BattleContext<'a>, DamagingHit);

/// A damaging move that hit the holder's HP, seen once after the whole move (Showdown
/// `onAfterMoveSecondary`): Red Card drags the attacker out, Eject Button orders the holder
/// out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AfterHit {
    pub holder: PokemonId,
    pub attacker: PokemonId,
    pub move_id: MoveId,
    /// The move's category as it was used.
    pub category: MoveCategory,
}

/// An item reacting once to the damaging move that hit its holder (Red Card, Eject Button).
/// Showdown: `onAfterMoveSecondary`.
pub type AfterHitHandler = for<'a> fn(&mut BattleContext<'a>, AfterHit);

/// The Resolve stage of a DamageRequest: sees the request before commit and may lower or
/// refuse it. Gets the mutable context because deciding can cost something (Focus Sash is
/// consumed, Sturdy announces itself).
/// Showdown: `onDamage`.
pub type DamageResolutionHandler =
    for<'a> fn(&mut BattleContext<'a>, &DamageRequest) -> DamageDecision;

/// ChangeBoost stage: rewrite the requested stages (Contrary negates, Simple doubles).
pub type ModifyStatChangeHandler = for<'a> fn(&StatChangeContext<'a>, i8) -> i8;
/// TryBoost stage: refuse the (already rewritten and capped) request (Clear Body).
pub type TryStatChangeHandler = for<'a> fn(&StatChangeContext<'a>) -> TryStatChangeResult;

/// Read-only view of a StatChangeRequest for the resolution behavior.
pub struct StatChangeContext<'a> {
    state: &'a BattleState,
    rules: &'a ResolvedRules,
    request: StatChangeRequest,
}

impl<'a> StatChangeContext<'a> {
    pub(crate) fn new(
        state: &'a BattleState,
        rules: &'a ResolvedRules,
        request: StatChangeRequest,
    ) -> Self {
        Self {
            state,
            rules,
            request,
        }
    }

    pub fn rules(&self) -> EffectRules<'_> {
        self.rules.for_effects()
    }

    pub fn request(&self) -> StatChangeRequest {
        self.request
    }

    pub fn target(&self) -> PokemonId {
        self.request.target
    }

    pub fn stat(&self) -> Stat {
        self.request.stat
    }

    pub fn stages(&self) -> i8 {
        self.request.stages
    }

    pub fn source(&self) -> EffectSource {
        self.request.source
    }

    /// The Pokémon behind the source, when there is one (a move's user, an ability's or
    /// item's holder).
    pub fn source_pokemon(&self) -> Option<PokemonId> {
        self.request.source.pokemon()
    }

    /// The change comes from a berry (Showdown `effect.isBerry`: an item eaten for an effect,
    /// `ItemBehavior::eat_effect`).
    pub fn source_is_berry(&self) -> bool {
        matches!(self.request.source, EffectSource::Item { item, .. }
            if crate::engine::item_behavior(self.rules, item).eat_effect.is_some())
    }

    /// Showdown `!effect.secondaries`: the change is no damaging move's secondary effect, which
    /// most refusals do not announce.
    pub fn is_secondary(&self) -> bool {
        self.request.cause == StatChangeCause::Secondary
    }

    /// Octolock's drops at the turn's end (`effect.id === 'octolock'`), which Clear Body and its
    /// kind refuse unannounced.
    pub fn is_octolock(&self) -> bool {
        matches!(
            self.request.source,
            EffectSource::Move {
                move_id: MoveId::OCTOLOCK,
                ..
            }
        )
    }

    /// Showdown `target === source`: the target caused the change itself (Close Combat's
    /// drops, Swords Dance), so Clear Body-style prevention does not apply.
    pub fn is_self_inflicted(&self) -> bool {
        self.source_pokemon() == Some(self.request.target)
    }

    pub fn target_stage(&self) -> i8 {
        self.state
            .pokemon(self.request.target)
            .map_or(0, |pokemon| pokemon.stages.get(self.request.stat))
    }

    pub fn target_has_type(&self, type_: PokemonType) -> bool {
        self.state
            .pokemon(self.request.target)
            .is_some_and(|pokemon| {
                crate::engine::types_of(self.state, self.rules, pokemon).contains(type_)
            })
    }
}

pub struct TryHitContext<'a> {
    state: &'a BattleState,
    rules: &'a ResolvedRules,
    user: PokemonId,
    target: PokemonId,
    move_def: &'a ResolvedMove,
}

impl<'a> TryHitContext<'a> {
    pub(crate) fn new(
        state: &'a BattleState,
        rules: &'a ResolvedRules,
        user: PokemonId,
        target: PokemonId,
        move_def: &'a ResolvedMove,
    ) -> Self {
        Self {
            state,
            rules,
            user,
            target,
            move_def,
        }
    }

    pub fn user(&self) -> PokemonId {
        self.user
    }
    pub fn target(&self) -> PokemonId {
        self.target
    }
    pub fn move_id(&self) -> MoveId {
        self.move_def.id
    }
    pub fn move_type(&self) -> PokemonType {
        self.move_def.move_type
    }
    pub fn move_category(&self) -> MoveCategory {
        self.move_def.category
    }
    /// Showdown's `wind` flag (Wind Rider).
    pub fn move_is_wind(&self) -> bool {
        self.move_def.flags.wind
    }
    /// Whether the move's user carries `kind` (Sky Drop's `skydrop`).
    pub fn user_has_volatile(&self, kind: crate::state::VolatileConditionKind) -> bool {
        self.state
            .pokemon(self.user)
            .is_some_and(|pokemon| pokemon.volatiles.contains(kind))
    }
    /// The move's flags (`bullet`, `sound` …).
    pub fn move_flags(&self) -> &crate::dex::MoveFlags {
        &self.move_def.flags
    }
    /// Showdown `runEffectiveness(move) > 0 && runImmunity(move)` on the target: the move is
    /// super effective on the chart and nothing makes the target immune (Wonder Guard).
    pub fn super_effective_on_target(&self) -> bool {
        let effectiveness = crate::engine::move_pipeline::chart_effectiveness(
            self.state,
            self.rules,
            self.target,
            self.move_def,
        );
        effectiveness.numerator > effectiveness.denominator
            && crate::engine::type_immunity(self.state, self.rules, self.target, self.move_def)
                .1
                .is_none()
    }
    pub fn rules(&self) -> EffectRules<'_> {
        self.rules.for_effects()
    }
    pub fn target_has_type(&self, type_: PokemonType) -> bool {
        self.state.pokemon(self.target).is_some_and(|pokemon| {
            crate::engine::types_of(self.state, self.rules, pokemon).contains(type_)
        })
    }
    pub fn target_status(&self) -> Option<crate::state::NonVolatileStatus> {
        self.state
            .pokemon(self.target)
            .and_then(|pokemon| pokemon.status.map(|status| status.kind))
    }
    pub fn target_behind_substitute(&self) -> bool {
        self.state.pokemon(self.target).is_some_and(|pokemon| {
            pokemon
                .volatiles
                .contains(crate::state::VolatileConditionKind::Substitute)
        })
    }
    /// The user is on the target's side (an ally's spread move, a move aimed at a partner).
    pub fn user_is_ally(&self) -> bool {
        self.user != self.target
            && self.state.pokemon(self.user).map(|p| p.side)
                == self.state.pokemon(self.target).map(|p| p.side)
    }
}

pub struct OffensiveStatContext<'a> {
    state: &'a BattleState,
    rules: &'a ResolvedRules,
    user: PokemonId,
    target: PokemonId,
    move_def: &'a ResolvedMove,
}

impl<'a> OffensiveStatContext<'a> {
    pub(crate) fn new(
        state: &'a BattleState,
        rules: &'a ResolvedRules,
        user: PokemonId,
        target: PokemonId,
        move_def: &'a ResolvedMove,
    ) -> Self {
        Self {
            state,
            rules,
            user,
            target,
            move_def,
        }
    }

    pub fn user(&self) -> PokemonId {
        self.user
    }
    pub fn target(&self) -> PokemonId {
        self.target
    }
    pub fn move_id(&self) -> MoveId {
        self.move_def.id
    }
    pub fn move_category(&self) -> MoveCategory {
        self.move_def.category
    }
    pub fn rules(&self) -> EffectRules<'_> {
        self.rules.for_effects()
    }
    pub fn user_is_burned(&self) -> bool {
        self.state
            .pokemon(self.user)
            .is_some_and(|pokemon| pokemon.has_status(NonVolatileStatus::Burn))
    }
}

pub struct BasePowerContext<'a> {
    state: &'a BattleState,
    rules: &'a ResolvedRules,
    user: PokemonId,
    target: Option<PokemonId>,
    move_def: &'a ResolvedMove,
}

impl<'a> BasePowerContext<'a> {
    pub(crate) fn new(
        state: &'a BattleState,
        rules: &'a ResolvedRules,
        user: PokemonId,
        target: Option<PokemonId>,
        move_def: &'a ResolvedMove,
    ) -> Self {
        Self {
            state,
            rules,
            user,
            target,
            move_def,
        }
    }

    pub fn user(&self) -> PokemonId {
        self.user
    }
    pub fn target(&self) -> Option<PokemonId> {
        self.target
    }
    pub fn move_id(&self) -> MoveId {
        self.move_def.id
    }
    pub fn move_type(&self) -> PokemonType {
        self.move_def.move_type
    }
    pub fn move_category(&self) -> MoveCategory {
        self.move_def.category
    }
    pub fn rules(&self) -> EffectRules<'_> {
        self.rules.for_effects()
    }

    pub fn user_is_grounded(&self) -> bool {
        self.state.pokemon(self.user).is_some_and(|pokemon| {
            crate::engine::environment::grounded(self.state, self.rules, pokemon)
        })
    }

    pub fn active_terrain(&self) -> Option<TerrainKind> {
        self.state.field.terrain.map(|terrain| terrain.kind)
    }
}
