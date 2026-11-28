//! Built-in Molang `math.*` functions matching GeckoLib 26.3.
//!
//! Note on angle units: matching Bedrock Molang and GeckoLib 26.3, `math.sin`, `math.cos`,
//! `math.asin`, `math.acos`, `math.atan`, and `math.atan2` operate in **degrees** (converted to/from
//! radians internally).

use super::{MathValue, MolangContext};
use std::f64::consts::PI;
use std::sync::atomic::{AtomicU64, Ordering};

/// Degree-to-radian and radian-to-degree conversion factors.
const DEG_TO_RAD: f64 = PI / 180.0;
const RAD_TO_DEG: f64 = 180.0 / PI;

/// All built-in Molang math functions supported by GeckoLib 26.3.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuiltinFunction {
    Abs,
    ACos,
    ASin,
    ATan,
    ATan2,
    Ceil,
    Clamp,
    Cos,
    DieRoll,
    DieRollInteger,
    Exp,
    Floor,
    HermiteBlend,
    Lerp,
    LerpRotate,
    Ln,
    Max,
    Min,
    MinAngle,
    Mod,
    Pi,
    Pow,
    Random,
    RandomInteger,
    Round,
    Sin,
    Sqrt,
    ToDeg,
    ToRad,
    Trunc,
}

impl BuiltinFunction {
    /// Look up a built-in Molang function by its lowercase name (e.g. `"math.sin"`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "math.abs" => Some(Self::Abs),
            "math.acos" => Some(Self::ACos),
            "math.asin" => Some(Self::ASin),
            "math.atan" => Some(Self::ATan),
            "math.atan2" => Some(Self::ATan2),
            "math.ceil" => Some(Self::Ceil),
            "math.clamp" => Some(Self::Clamp),
            "math.cos" => Some(Self::Cos),
            "math.die_roll" => Some(Self::DieRoll),
            "math.die_roll_integer" => Some(Self::DieRollInteger),
            "math.exp" => Some(Self::Exp),
            "math.floor" => Some(Self::Floor),
            "math.hermite_blend" => Some(Self::HermiteBlend),
            "math.lerp" => Some(Self::Lerp),
            "math.lerprotate" => Some(Self::LerpRotate),
            "math.ln" => Some(Self::Ln),
            "math.max" => Some(Self::Max),
            "math.min" => Some(Self::Min),
            "math.min_angle" => Some(Self::MinAngle),
            "math.mod" => Some(Self::Mod),
            "math.pi" => Some(Self::Pi),
            "math.pow" => Some(Self::Pow),
            "math.random" => Some(Self::Random),
            "math.random_integer" => Some(Self::RandomInteger),
            "math.round" => Some(Self::Round),
            "math.sin" => Some(Self::Sin),
            "math.sqrt" => Some(Self::Sqrt),
            "math.to_deg" => Some(Self::ToDeg),
            "math.to_rad" => Some(Self::ToRad),
            "math.trunc" => Some(Self::Trunc),
            _ => None,
        }
    }

    /// Minimum argument count required by this function.
    pub const fn min_args(self) -> usize {
        match self {
            Self::Pi => 0,
            Self::Abs
            | Self::ACos
            | Self::ASin
            | Self::ATan
            | Self::Ceil
            | Self::Cos
            | Self::Exp
            | Self::Floor
            | Self::HermiteBlend
            | Self::Ln
            | Self::MinAngle
            | Self::Round
            | Self::Sin
            | Self::Sqrt
            | Self::ToDeg
            | Self::ToRad
            | Self::Trunc => 1,
            Self::ATan2
            | Self::Max
            | Self::Min
            | Self::Mod
            | Self::Pow
            | Self::Random
            | Self::RandomInteger => 2,
            Self::Clamp
            | Self::DieRoll
            | Self::DieRollInteger
            | Self::Lerp
            | Self::LerpRotate => 3,
        }
    }

    /// Whether this function is non-deterministic (cannot be constant-folded).
    pub const fn is_non_deterministic(self) -> bool {
        matches!(
            self,
            Self::DieRoll | Self::DieRollInteger | Self::Random | Self::RandomInteger
        )
    }

    /// Evaluate the function on evaluated arguments.
    pub fn eval(self, args: &[MathValue], ctx: &mut MolangContext<'_>) -> f64 {
        let mut a = |i: usize| args[i].eval(ctx);
        match self {
            Self::Abs => a(0).abs(),
            Self::ACos => a(0).acos() * RAD_TO_DEG,
            Self::ASin => a(0).asin() * RAD_TO_DEG,
            Self::ATan => a(0).atan() * RAD_TO_DEG,
            Self::ATan2 => {
                let y = a(0);
                let x = a(1);
                y.atan2(x) * RAD_TO_DEG
            }
            Self::Ceil => a(0).ceil(),
            Self::Clamp => {
                let val = a(0);
                let min = a(1);
                let max = a(2);
                val.clamp(min.min(max), min.max(max))
            }
            Self::Cos => (a(0) * DEG_TO_RAD).cos(),
            Self::DieRoll => {
                let num = (a(0).round() as i64).max(0) as u64;
                let low = a(1);
                let high = a(2);
                let mut sum = 0.0;
                for _ in 0..num {
                    sum += low + next_unit_f64() * (high - low);
                }
                sum
            }
            Self::DieRollInteger => {
                let num = (a(0).round() as i64).max(0) as u64;
                let low = a(1).floor() as i64;
                let high = a(2).floor() as i64;
                let (lo, hi) = if low <= high {
                    (low, high)
                } else {
                    (high, low)
                };
                let span = (hi - lo) as u64 + 1;
                let mut sum: i64 = 0;
                for _ in 0..num {
                    sum = sum.saturating_add(lo + (next_u64() % span) as i64);
                }
                sum as f64
            }
            Self::Exp => a(0).exp(),
            Self::Floor => a(0).floor(),
            Self::HermiteBlend => {
                let x = a(0);
                3.0 * x * x - 2.0 * x * x * x
            }
            Self::Lerp => {
                let start = a(0);
                let end = a(1);
                let delta = a(2);
                start + (end - start) * delta
            }
            Self::LerpRotate => {
                let start = a(0);
                let end = a(1);
                let delta = a(2);
                lerp_yaw(delta, start, end)
            }
            Self::Ln => a(0).ln(),
            Self::Max => {
                let x = a(0);
                let y = a(1);
                x.max(y)
            }
            Self::Min => {
                let x = a(0);
                let y = a(1);
                x.min(y)
            }
            Self::MinAngle => wrap_degrees(a(0)),
            Self::Mod => {
                let x = a(0);
                let y = a(1);
                if y == 0.0 { x } else { x % y }
            }
            Self::Pi => PI,
            Self::Pow => {
                let x = a(0);
                let y = a(1);
                x.powf(y)
            }
            Self::Random => {
                let low = a(0);
                let high = a(1);
                low + next_unit_f64() * (high - low)
            }
            Self::RandomInteger => {
                let low = a(0).floor() as i64;
                let high = a(1).floor() as i64;
                let (lo, hi) = if low <= high {
                    (low, high)
                } else {
                    (high, low)
                };
                let span = (hi - lo) as u64 + 1;
                (lo + (next_u64() % span) as i64) as f64
            }
            Self::Round => a(0).round(),
            Self::Sin => (a(0) * DEG_TO_RAD).sin(),
            Self::Sqrt => a(0).sqrt(),
            Self::ToDeg => a(0) * RAD_TO_DEG,
            Self::ToRad => a(0) * DEG_TO_RAD,
            Self::Trunc => a(0).trunc(),
        }
    }
}

/// Wrap an angle in degrees to `[-180, 180)` (vanilla `Mth.wrapDegrees`).
pub fn wrap_degrees(mut degrees: f64) -> f64 {
    degrees %= 360.0;
    if degrees >= 180.0 {
        degrees -= 360.0;
    }
    if degrees < -180.0 {
        degrees += 360.0;
    }
    degrees
}

/// Shortest-arc degree interpolation matching GeckoLib's `MiscUtil.lerpYaw`.
pub fn lerp_yaw(delta: f64, start: f64, end: f64) -> f64 {
    let start = wrap_degrees(start);
    let end = wrap_degrees(end);
    let diff = wrap_degrees(end - start);
    start + diff * delta
}

/// Fast lock-free xorshift64* PRNG for Molang `math.random` / `math.die_roll`.
fn next_u64() -> u64 {
    static STATE: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let mut x = STATE.load(Ordering::Relaxed);
    loop {
        let mut next = x;
        next ^= next >> 12;
        next ^= next << 25;
        next ^= next >> 27;
        match STATE.compare_exchange_weak(x, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next.wrapping_mul(0x2545_F491_4F6C_DD1D),
            Err(current) => x = current,
        }
    }
}

fn next_unit_f64() -> f64 {
    ((next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
}
