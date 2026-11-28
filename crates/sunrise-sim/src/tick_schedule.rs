use crate::join_seq::{JoinSeq, residency::Kind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TurnToken {
    pub dimension: &'static str,
    pub kind: Kind,
    pub id: u32,
    pub join: JoinSeq,
}

pub struct PassSnapshot<M> {
    pub dimension: &'static str,
    pub born: JoinSeq,
    pub through: u32,
    pub announced: JoinSeq,
    pub membership: M,
}

pub struct TurnFrame<C, S = ()> {
    pub token: TurnToken,
    pub parent: Option<TurnToken>,
    pub seats: S,
    pub continuation: C,
}

pub struct StandCut {
    pub before: JoinSeq,
}
