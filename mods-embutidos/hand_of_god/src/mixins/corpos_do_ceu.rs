fn corpos_do_ceu(
    v: (Vec<Vertex>, Vec<CelestialBody>),
) -> (Vec<Vertex>, Vec<CelestialBody>) {
    let (mut out, bodies) = v;
    for (n, b) in bodies.iter().enumerate() {
        let corpo: u8 = match b {
            CelestialBody::Sun => 0,
            CelestialBody::Moon => 1,
            _ => continue,
        };
        let i = n * 4;
        if out.len() < i + 4 {
            break;
        }
        let mut cantos = [out[i].pos, out[i + 1].pos, out[i + 2].pos, out[i + 3].pos];
        let mut cores = [out[i].color, out[i + 1].color, out[i + 2].color, out[i + 3].color];
        mod_hand_of_god::ceu::ajustar_corpo(corpo, &mut cantos, &mut cores);
        for k in 0..4 {
            out[i + k].pos = cantos[k];
            out[i + k].color = cores[k];
        }
    }
    (out, bodies)
}
