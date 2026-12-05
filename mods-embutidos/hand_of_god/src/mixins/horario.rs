fn horario(dia: i64) -> i64 {
    dia.saturating_add(mod_hand_of_god::ceu::deslocamento_horario())
}
