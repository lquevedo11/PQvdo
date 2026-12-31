use super::go::MIDDLE;
use super::joaat;
use crate::render::bundle::Eye;

const WEATHERS: [&str; 11] =
    ["sunny", "am_sunny", "am_clouds", "am_overcast_light", "overcast", "am_misty", "fog", "am_haze", "am_drizzle", "am_hurricane", "sandstorm"];

const UNTIL_THE_SAVE_HAS_PLACED_THE_PLAYER: &str = "wait 20";

pub(super) fn weather_number(name: &str) -> u32 {
    name.strip_prefix("0x").and_then(|number| u32::from_str_radix(number, 16).ok()).unwrap_or_else(|| joaat(name))
}

pub(crate) fn weather_name(number: u32) -> String {
    WEATHERS.iter().find(|name| joaat(name) == number).map_or_else(|| format!("0x{number:08x}"), |name| (*name).to_owned())
}

pub(crate) fn steps(eye: Option<Eye>, player: Option<[f32; 3]>, clock: Option<(u32, u32)>, weather: Option<u32>) -> String {
    let go = player.map(|[x, y, z]| {
        let heading = eye.map_or("-".to_owned(), |eye| format!("{:.2}", eye.heading));
        format!("go bundle {x:.3} {y:.3} {:.3} {heading}", z - MIDDLE)
    });
    let camera = eye.map(|Eye { at: [x, y, z], pitch, heading, fov }| format!("camera {x:.3} {y:.3} {z:.3} {pitch:.2} {heading:.2} {fov:.2}"));
    let clock = clock.map(|(hours, minutes)| format!("clock {hours}:{minutes:02}"));
    let weather = weather.filter(|&number| number != 0).map(|number| format!("weather {}", weather_name(number)));
    let first = UNTIL_THE_SAVE_HAS_PLACED_THE_PLAYER.to_owned();
    let known = [Some(first), go, clock, weather, camera].into_iter().flatten();
    let seen = ["ready 60", "shot bundle-replay", "wait 600"].map(str::to_owned);
    known.chain(seen).map(|step| step + "\n").collect()
}

#[cfg(test)]
mod tests {
    use super::super::camera::Pose;
    use super::super::go::{Height, Stop};
    use super::super::{Step, parse};
    use super::*;

    #[test]
    fn a_bundle_s_scene_puts_the_player_the_world_and_the_camera_back() {
        let eye = Eye { at: [1.5, -2.25, 30.0], pitch: -10.0, heading: 90.0, fov: 55.0 };
        let text = steps(Some(eye), Some([-652.87, -182.82, 3.42]), Some((7, 5)), Some(joaat("am_clouds")));
        let read = parse(&text).unwrap();
        let stop = Stop { name: "bundle".into(), x: -652.87, y: -182.82, z: Height::Feet(3.42 - MIDDLE), heading: Some(90.0) };
        let pose = Pose { at: eye.at, pitch: -10.0, heading: 90.0, fov: 55.0 };
        let want = [Step::Wait(20_000), Step::Go(stop), Step::Clock(7, 5), Step::Weather("am_clouds".into()), Step::Camera(Some(pose))];
        assert_eq!(read[..5], want, "{text}");
    }

    #[test]
    fn a_weather_without_a_known_name_is_replayed_by_its_number() {
        for number in crate::trainer::WEATHERS.into_iter().filter(|&number| number != 0) {
            let text = steps(None, None, None, Some(number));
            let Some(Step::Weather(name)) = parse(&text).unwrap().into_iter().find(|step| matches!(step, Step::Weather(_))) else { panic!("{text}") };
            assert_eq!(weather_number(&name), number, "{text}");
        }
    }

    #[test]
    fn what_is_not_known_is_left_out_and_the_scene_still_reads() {
        let read = parse(&steps(None, None, None, None)).unwrap();
        assert_eq!(read.len(), 4, "{read:?}");
    }
}
