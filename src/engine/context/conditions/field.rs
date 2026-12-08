//! The field conditions: the pseudo-weathers (Trick Room), weather by move and by ability,
//! terrain.

use crate::effects::items;
use crate::effects::items::{FieldItemWhen, UsedOnField};
use crate::engine;
use crate::engine::context::battle_context::BattleContext;
use crate::engine::stats;
use crate::engine::trace::TraceEvent;
use crate::ids::{AbilityId, ItemId, PokemonId, SideId};
use crate::state::{FieldConditionKind, TerrainKind, WeatherKind};

impl BattleContext<'_> {
    /// Showdown `runEvent('PseudoWeatherChange')` as a pseudo-weather starts: Room Service
    /// (`onAnyPseudoWeatherChange`) on every active Pokémon, fastest first. Only Trick Room's
    /// start can find a holder still holding it (one that came in under Trick Room used it as
    /// it entered).
    fn pseudo_weather_changed(&mut self) {
        let mut active: Vec<(PokemonId, u32)> = [SideId::P1, SideId::P2]
            .into_iter()
            .flat_map(|side| self.state.side(side).active.iter().flatten().copied())
            .map(|pokemon| {
                let speed = stats::action_speed(self.state, self.rules, pokemon, None);
                (pokemon, speed)
            })
            .collect();
        active.sort_by_key(|(_, speed)| std::cmp::Reverse(*speed));
        for (pokemon, _) in active {
            if self.held_item(pokemon).is_some_and(|(_, behavior)| {
                matches!(
                    behavior.used_on_field,
                    Some(UsedOnField {
                        when: FieldItemWhen::TrickRoom,
                        ..
                    })
                )
            }) {
                items::use_if_the_field_has_it(self, pokemon);
            }
        }
    }

    /// Returns whether Trick Room is active after the toggle.
    pub fn toggle_trick_room(&mut self, source: PokemonId) -> bool {
        let active = self
            .state
            .field
            .toggle_trick_room(source, self.rules.conditions.trick_room_turns);
        if active {
            self.trace.push(TraceEvent::FieldConditionStarted {
                kind: FieldConditionKind::TrickRoom,
            });
            self.pseudo_weather_changed();
        } else {
            self.trace.push(TraceEvent::FieldConditionEnded {
                kind: FieldConditionKind::TrickRoom,
            });
        }
        active
    }

    /// A weather move (Sunny Day, Rain Dance, Sandstorm, Hail / Snowscape): five turns; fails
    /// under the same weather from Gen 3 (Showdown `setWeather` → false → `-fail`).
    pub fn set_weather_by_move(&mut self, kind: WeatherKind, source: PokemonId) -> bool {
        // A strong weather keeps it off (`onAnySetWeather`, §23.5).
        if self.strong_weather_up() {
            return false;
        }
        let same = self.state.field.weather.is_some_and(|w| w.kind == kind);
        if same && self.rules.weather.same_weather_move.fails(kind) {
            return false;
        }
        let turns = self.weather_turns(kind, source);
        self.start_weather(kind, source, turns);
        true
    }

    /// Showdown `durationCallback`: five turns, eight when the setter holds the weather's rock.
    fn weather_turns(&self, kind: WeatherKind, source: PokemonId) -> u8 {
        let rock = match kind {
            WeatherKind::Sun => Some(ItemId::HEAT_ROCK),
            WeatherKind::Rain => Some(ItemId::DAMP_ROCK),
            WeatherKind::Sandstorm => Some(ItemId::SMOOTH_ROCK),
            WeatherKind::Snow => Some(ItemId::ICY_ROCK),
            WeatherKind::StrongWinds => None,
        };
        if rock.is_some() && engine::held_item_id(self.state, self.rules, source) == rock {
            self.rules.weather.rock_turns
        } else {
            self.rules.conditions.weather_turns
        }
    }

    /// A weather ability on entry (Drought, Drizzle, Sand Stream, Snow Warning): permanent
    /// before Gen 6, five turns from Gen 6 (Showdown `duration 0`). From Gen 6 it never starts
    /// under the same weather; before, only a permanent one stops it, so the ability makes a
    /// move's timed weather permanent (Showdown `setWeather`).
    pub fn set_weather_by_ability(
        &mut self,
        kind: WeatherKind,
        source: PokemonId,
        ability: AbilityId,
    ) -> bool {
        // A strong weather keeps it off (`onAnySetWeather` → `-ability|holder|Drought|[from]
        // Desolate Land|[fail]`, §23.5): the line names the ability (R-M10-39).
        if self.strong_weather_up() {
            self.ability_activated(source, ability);
            return false;
        }
        if let Some(current) = self.state.field.weather.filter(|w| w.kind == kind)
            && (!self.rules.weather.ability_weather_permanent || current.turns_remaining == 0)
        {
            return false;
        }
        self.ability_activated(source, ability);
        let turns = if self.rules.weather.ability_weather_permanent {
            0
        } else {
            self.weather_turns(kind, source)
        };
        self.start_weather(kind, source, turns);
        true
    }

    fn start_weather(&mut self, kind: WeatherKind, source: PokemonId, turns: u8) {
        let previous = self
            .state
            .field
            .set_weather(kind, source, turns)
            .map(|weather| weather.kind);
        self.trace.push(TraceEvent::WeatherChanged {
            from: previous,
            to: Some(kind),
        });
        // Showdown `setWeather` → `eachEvent('WeatherChange')` (Protosynthesis).
        self.weather_changed();
    }

    /// Starts a terrain for `TerrainRules::turns` — `extender_turns` when the setter holds
    /// Terrain Extender (`durationCallback`) — and lets the active Pokémon react
    /// (`TerrainChange`); the same terrain already up makes it fail (Showdown `setTerrain`).
    pub fn set_terrain(&mut self, kind: TerrainKind, source: PokemonId) -> bool {
        if self.state.field.terrain.is_some_and(|t| t.kind == kind) {
            return false;
        }
        let rules = self.rules.conditions.terrain;
        let turns = if engine::held_item_id(self.state, self.rules, source)
            == Some(ItemId::TERRAIN_EXTENDER)
        {
            rules.extender_turns
        } else {
            rules.turns
        };
        let previous = self
            .state
            .field
            .set_terrain(kind, source, turns)
            .map(|terrain| terrain.kind);
        self.trace.push(TraceEvent::TerrainChanged {
            from: previous,
            to: Some(kind),
        });
        self.terrain_changed();
        true
    }
}
