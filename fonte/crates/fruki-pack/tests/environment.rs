use fruki_pack::{Card, set_card};
use fruki_shader::emit::rr_enabled;

#[test]
fn a_pack_is_the_same_whatever_the_environment_says_of_ray_reconstruction() {
    // SAFETY: this program has one test, and nothing else has begun.
    unsafe { std::env::set_var("FRUKI_MOTOR_RR", "1") };
    assert!(rr_enabled(), "the converter asks the environment");
    set_card(Card { nvidia: true, amd: false, rdna2: false, going_on: false, intel: false, lanes: 32, rays: true, tries: 0 });
    assert!(!rr_enabled(), "a pack's programs come out as they do for Ray Reconstruction in Classic");
}
