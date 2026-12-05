fn ceu_escuro(sky: &mut sunrise_client::environment::Sky) {
    let a = mod_hand_of_god::ceu::cores();
    if a <= 0.0 {
        return;
    }
    for c in sky.sky_color.iter_mut() {
        *c *= 1.0 - a;
    }
    sky.sky_light_factor += a * (0.2 - sky.sky_light_factor);
    sky.star_brightness += a * (0.5 - sky.star_brightness);
    let alvo = [0.1_f32, 0.1, 0.15];
    for k in 0..3 {
        sky.cloud_color[k] += a * (alvo[k] - sky.cloud_color[k]);
    }
}
