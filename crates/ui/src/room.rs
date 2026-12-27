// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Follows the light in the room, so the contrast can too.
//!
//! The level goes from -1 (dark) to 1 (bright). 0 is the look as designed. It is
//! also used without a sensor, after any error, and when the option is off.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use zbus::{block_on, Connection, Proxy};

/// How often the sensor is asked.
const INTERVAL: Duration = Duration::from_millis(500);
/// A shorter change is a shadow or a lamp that flickers.
const PATIENCE: Duration = Duration::from_secs(3);
/// Smaller differences are not worth a change.
const DEAD_BAND: f32 = 0.15;
/// Part of the way to the new level per reading. Most of it takes five seconds.
const EASE: f32 = 0.2;
const TIMEOUT: Duration = Duration::from_secs(2);

/// The level for a brightness in lux. An ordinary lit room gets the designed look.
#[must_use]
pub fn level_for(lux: f64) -> f32 {
    // The eye judges brightness by its order of magnitude.
    let decades = lux.max(0.1).log10();
    let (dark, dim, lit, bright) = (0.5, 1.5, 2.7, 3.7);
    let level = if decades < dim {
        (decades - dim) / (dim - dark)
    } else if decades > lit {
        (decades - lit) / (bright - lit)
    } else {
        0.0
    };
    level.clamp(-1.0, 0.9) as f32
}

/// Turns readings into a calm level. Time is counted in readings, so tests need no clock.
#[derive(Debug, Default)]
pub struct Adaptation {
    level: f32,
    /// How long the readings have asked for another level.
    waited: Duration,
    moving: bool,
}

impl Adaptation {
    /// Takes one reading and returns the level when it changed.
    pub fn observe(&mut self, lux: f64, since_last: Duration) -> Option<f32> {
        let target = level_for(lux);
        let distance = target - self.level;
        if !self.moving {
            // The designed look and both ends are always reached exactly.
            let worth_it = distance.abs() > DEAD_BAND || (target == 0.0 && distance != 0.0);
            self.waited = if worth_it {
                self.waited + since_last
            } else {
                Duration::ZERO
            };
            if self.waited < PATIENCE {
                return None;
            }
            self.moving = true;
        }
        if distance.abs() < 0.01 {
            self.moving = false;
            self.waited = Duration::ZERO;
            if distance == 0.0 {
                return None;
            }
            self.level = target;
        } else {
            self.level += distance * EASE;
        }
        Some(self.level)
    }
}

/// What the watcher tells the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RoomLight {
    /// Whether this computer has a usable sensor. Told once, first.
    Sensor(bool),
    Level(f32),
}

/// What the watcher should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Follow {
    /// The option is off: the designed look, and nobody uses the sensor.
    Off,
    /// The window is hidden: nobody uses the sensor, and the level stays, so the
    /// look does not jump when the window comes back.
    Paused,
    On,
}

/// Reads the sensor on its own thread, and only while it should follow the room.
pub struct RoomWatch {
    follow: Sender<Follow>,
}

impl RoomWatch {
    /// `tell` runs on the watching thread.
    pub fn new(follow: Follow, tell: impl Fn(RoomLight) + Send + 'static) -> Self {
        let (sender, switch) = channel();
        // Ends when the watch is dropped. Not joined: the service may be slow.
        std::thread::spawn(move || {
            let Ok(sensor) = Sensor::connect() else {
                tell(RoomLight::Sensor(false));
                return;
            };
            tell(RoomLight::Sensor(true));
            let mut adaptation = Adaptation::default();
            let mut follow = follow;
            loop {
                let next = match follow {
                    Follow::On => match sensor.follow(&switch, &mut adaptation, &tell) {
                        Ok(next) => next,
                        Err(_) => {
                            tell(RoomLight::Level(0.0));
                            tell(RoomLight::Sensor(false));
                            return;
                        }
                    },
                    Follow::Paused => switch.recv().ok(),
                    Follow::Off => {
                        adaptation = Adaptation::default();
                        tell(RoomLight::Level(0.0));
                        switch.recv().ok()
                    }
                };
                match next {
                    Some(next) => follow = next,
                    None => return,
                }
            }
        });
        Self { follow: sender }
    }

    pub fn follow(&self, follow: Follow) {
        // Fails only when there is no sensor, and then there is nothing to follow.
        let _ = self.follow.send(follow);
    }
}

/// `iio-sensor-proxy`, the usual service for light sensors on Linux desktops.
struct Sensor {
    proxy: Proxy<'static>,
}

impl Sensor {
    fn connect() -> zbus::Result<Self> {
        block_on(async {
            let connection = zbus::connection::Builder::system()
                .method_timeout(TIMEOUT)
                .build()
                .await?;
            Self::on(&connection).await
        })
    }

    async fn on(connection: &Connection) -> zbus::Result<Self> {
        let proxy: Proxy<'static> = zbus::proxy::Builder::new(connection)
            .destination("net.hadess.SensorProxy")
            .path("/net/hadess/SensorProxy")
            .interface("net.hadess.SensorProxy")
            // Every reading asks the service. Signals would arrive far more often.
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        let has_light: bool = proxy.get_property("HasAmbientLight").await?;
        let unit: String = proxy.get_property("LightLevelUnit").await?;
        // Other units are percentages without a fixed meaning.
        if !has_light || unit != "lux" {
            return Err(zbus::Error::Unsupported);
        }
        Ok(Self { proxy })
    }

    /// Reads until told otherwise. Returns the new wish, or `None` when the
    /// window is gone.
    fn follow(
        &self,
        switch: &Receiver<Follow>,
        adaptation: &mut Adaptation,
        tell: &impl Fn(RoomLight),
    ) -> zbus::Result<Option<Follow>> {
        // The sensor only runs while someone claims it.
        block_on(self.proxy.call_method("ClaimLight", &()))?;
        let result = loop {
            match switch.recv_timeout(INTERVAL) {
                Ok(Follow::On) => continue,
                Ok(next) => break Ok(Some(next)),
                Err(RecvTimeoutError::Disconnected) => break Ok(None),
                Err(RecvTimeoutError::Timeout) => {}
            }
            match block_on(self.proxy.get_property::<f64>("LightLevel")) {
                Ok(lux) => {
                    if let Some(level) = adaptation.observe(lux, INTERVAL) {
                        tell(RoomLight::Level(level));
                    }
                }
                Err(error) => break Err(error),
            }
        };
        // The service also notices when we are gone, so a failure does not matter.
        let _ = block_on(self.proxy.call_method("ReleaseLight", &()));
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The levels after each of `count` readings.
    fn readings(adaptation: &mut Adaptation, lux: f64, count: usize) -> Vec<f32> {
        (0..count)
            .filter_map(|_| adaptation.observe(lux, INTERVAL))
            .collect()
    }

    #[test]
    fn an_ordinary_room_gets_the_designed_look() {
        for lux in [40.0, 110.0, 300.0, 480.0] {
            assert_eq!(level_for(lux), 0.0, "{lux}");
        }
        assert_eq!(level_for(0.0), -1.0);
        assert_eq!(level_for(20_000.0), 1.0);
        assert!(level_for(10.0) < 0.0 && level_for(10.0) > -1.0);
        assert!(level_for(1_500.0) > 0.0 && level_for(1_500.0) < 1.0);
        assert_eq!(level_for(f64::NAN), -1.0);
    }

    #[test]
    fn short_shadows_and_flickering_lamps_change_nothing() {
        let mut adaptation = Adaptation::default();
        for _ in 0..20 {
            assert!(readings(&mut adaptation, 0.5, 4).is_empty());
            assert!(readings(&mut adaptation, 200.0, 1).is_empty());
        }
    }

    #[test]
    fn a_lasting_change_is_followed_in_small_steps_and_then_rests() {
        let mut adaptation = Adaptation::default();
        let levels = readings(&mut adaptation, 20_000.0, 60);
        assert_eq!(levels.last(), Some(&1.0));
        let mut before = 0.0;
        for level in levels {
            assert!(
                level >= before && level - before <= 0.21,
                "{before} {level}"
            );
            before = level;
        }
        assert!(readings(&mut adaptation, 20_000.0, 20).is_empty());
    }

    #[test]
    fn back_in_an_ordinary_room_the_look_is_exactly_the_designed_one() {
        let mut adaptation = Adaptation::default();
        readings(&mut adaptation, 0.0, 60);
        assert_eq!(
            readings(&mut adaptation, 200.0, 60).last().copied(),
            Some(0.0)
        );
    }
}
