//! Molang mathematical expression parser and evaluator, ported from GeckoLib 26.3's `MathParser`
//! (originally based on McLib, MIT License, overhauled by Tslat for GeckoLib).

pub mod functions;
pub mod operator;
pub mod queries;

use functions::BuiltinFunction;
use operator::Operator;
use queries::MolangQueries;
use std::collections::{BTreeSet, HashMap};
use std::f64::consts::{E, PI};
use std::sync::Arc;

/// Error returned when parsing a Molang expression fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MolangError(pub String);

impl std::fmt::Display for MolangError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MolangError {}

/// Runtime evaluation context for Molang queries and local variables (`temp.*`, `variable.*`).
#[derive(Default)]
pub struct MolangContext<'a> {
    queries: Option<&'a HashMap<String, f64>>,
    locals: HashMap<String, f64>,
}

impl<'a> MolangContext<'a> {
    /// Create an empty context with no query bindings.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Create a context backed by a pre-populated map of normalized query values (`query.*`).
    pub fn with_queries(queries: &'a HashMap<String, f64>) -> Self {
        Self {
            queries: Some(queries),
            locals: HashMap::new(),
        }
    }

    /// Look up a normalized variable/query name.
    pub fn get(&self, name: &str) -> f64 {
        if let Some(&val) = self.locals.get(name) {
            return val;
        }
        if let Some(val) = self.queries.and_then(|q| q.get(name)).copied() {
            return val;
        }
        match name {
            "pi" => PI,
            "e" => E,
            _ => 0.0,
        }
    }

    /// Assign a local variable value during evaluation (e.g. `t.x = ...;`).
    pub fn set(&mut self, name: &str, value: f64) {
        self.locals.insert(name.to_owned(), value);
    }
}

/// A compiled Molang expression node.
#[derive(Clone, Debug)]
pub enum MathValue {
    /// Constant floating-point value.
    Constant(f64),
    /// Named variable or query (normalized lowercase, e.g. `query.anim_time`).
    Variable(Arc<str>),
    /// Unary numeric negation (`-x`).
    Negative(Box<MathValue>),
    /// Logical negation (`!x`: `1.0` if `x == 0.0`, else `0.0`).
    BooleanNegate(Box<MathValue>),
    /// Binary calculation (`a op b`).
    Calculation {
        op: Operator,
        lhs: Box<MathValue>,
        rhs: Box<MathValue>,
    },
    /// Ternary conditional (`cond ? if_true : if_false`).
    Ternary {
        condition: Box<MathValue>,
        if_true: Box<MathValue>,
        if_false: Box<MathValue>,
    },
    /// Built-in `math.*` function call.
    Function {
        func: BuiltinFunction,
        args: Vec<MathValue>,
    },
    /// Variable assignment (`v.foo = expr`), evaluates to `0.0` per GeckoLib `VariableAssignment`.
    Assignment {
        name: Arc<str>,
        value: Box<MathValue>,
    },
    /// Semicolon-separated compound expression; evaluates each sub-expression in order and
    /// returns the last one's value.
    Compound(Vec<MathValue>),
}

impl MathValue {
    /// Create a constant value.
    pub const fn constant(value: f64) -> Self {
        Self::Constant(value)
    }

    /// Whether this expression may change across evaluations (depends on variables or RNG).
    pub fn is_mutable(&self) -> bool {
        match self {
            Self::Constant(_) => false,
            Self::Variable(_) | Self::Assignment { .. } => true,
            Self::Negative(v) | Self::BooleanNegate(v) => v.is_mutable(),
            Self::Calculation { lhs, rhs, .. } => lhs.is_mutable() || rhs.is_mutable(),
            Self::Ternary {
                condition,
                if_true,
                if_false,
            } => condition.is_mutable() || if_true.is_mutable() || if_false.is_mutable(),
            Self::Function { func, args } => {
                func.is_non_deterministic() || args.iter().any(Self::is_mutable)
            }
            Self::Compound(stmts) => stmts.iter().any(Self::is_mutable),
        }
    }

    /// Evaluate this expression in the given `MolangContext`.
    pub fn eval(&self, ctx: &mut MolangContext<'_>) -> f64 {
        match self {
            Self::Constant(v) => *v,
            Self::Variable(name) => ctx.get(name),
            Self::Negative(v) => -v.eval(ctx),
            Self::BooleanNegate(v) => {
                if v.eval(ctx) == 0.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Calculation { op, lhs, rhs } => op.compute(lhs.eval(ctx), rhs.eval(ctx)),
            Self::Ternary {
                condition,
                if_true,
                if_false,
            } => {
                if condition.eval(ctx) != 0.0 {
                    if_true.eval(ctx)
                } else {
                    if_false.eval(ctx)
                }
            }
            Self::Function { func, args } => func.eval(args, ctx),
            Self::Assignment { name, value } => {
                let v = value.eval(ctx);
                ctx.set(name, v);
                0.0
            }
            Self::Compound(stmts) => {
                let mut last = 0.0;
                for stmt in stmts {
                    last = stmt.eval(ctx);
                }
                last
            }
        }
    }

    /// Collect all normalized variable/query names referenced by this expression.
    pub fn collect_variables(&self, out: &mut BTreeSet<String>) {
        match self {
            Self::Constant(_) => {}
            Self::Variable(name) => {
                out.insert(name.to_string());
            }
            Self::Negative(v) | Self::BooleanNegate(v) => v.collect_variables(out),
            Self::Calculation { lhs, rhs, .. } => {
                lhs.collect_variables(out);
                rhs.collect_variables(out);
            }
            Self::Ternary {
                condition,
                if_true,
                if_false,
            } => {
                condition.collect_variables(out);
                if_true.collect_variables(out);
                if_false.collect_variables(out);
            }
            Self::Function { args, .. } => {
                for arg in args {
                    arg.collect_variables(out);
                }
            }
            Self::Assignment { value, .. } => value.collect_variables(out),
            Self::Compound(stmts) => {
                for stmt in stmts {
                    stmt.collect_variables(out);
                }
            }
        }
    }

    /// Wrap this value in a negation, constant-folding when immutable.
    pub fn negated(self) -> Self {
        match self {
            Self::Constant(v) => Self::Constant(-v),
            other => Self::Negative(Box::new(other)),
        }
    }

    /// Wrap this value in a degree-to-radian conversion (`math.to_rad`), constant-folding when immutable.
    pub fn to_radians(self) -> Self {
        match self {
            Self::Constant(v) => Self::Constant(v.to_radians()),
            other => Self::Function {
                func: BuiltinFunction::ToRad,
                args: vec![other],
            },
        }
    }

    /// Constant-fold this expression if it has no mutable sub-expressions.
    fn fold(self) -> Self {
        if !self.is_mutable() {
            let mut ctx = MolangContext::empty();
            Self::Constant(self.eval(&mut ctx))
        } else {
            self
        }
    }
}

/// Molang expression parser with optional expression deduplication.
#[derive(Default)]
pub struct MathParser {
    cache: HashMap<String, MathValue>,
}

impl MathParser {
    /// Create a new parser with expression caching/deduplication enabled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Compile a Molang string expression into a [`MathValue`].
    pub fn compile(&mut self, expression: &str) -> Result<MathValue, MolangError> {
        if expression.trim().is_empty() {
            return Ok(MathValue::Constant(0.0));
        }

        if !expression.chars().all(is_allowed_molang_char) {
            return Err(MolangError(format!(
                "Invalid characters found in Molang expression: '{expression}'"
            )));
        }

        let cleaned: String = expression
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| c.to_ascii_lowercase())
            .collect();

        if let Some(cached) = self.cache.get(&cleaned) {
            return Ok(cached.clone());
        }

        let parsed = self.compile_cleaned(&cleaned)?.fold();
        self.cache.insert(cleaned, parsed.clone());
        Ok(parsed)
    }

    fn compile_cleaned(&self, cleaned: &str) -> Result<MathValue, MolangError> {
        if let Some(rest) = cleaned.strip_prefix("return") {
            let expr = rest.split(';').next().unwrap_or("");
            return self.compile_single_expression(expr);
        }

        if cleaned.contains(';') {
            let mut sub_values = Vec::new();
            for raw in cleaned.split(';') {
                if raw.is_empty() {
                    continue;
                }
                let (is_return, stmt) = match raw.strip_prefix("return") {
                    Some(rest) => (true, rest),
                    None => (false, raw),
                };
                sub_values.push(self.compile_single_expression(stmt)?);
                if is_return {
                    break;
                }
            }
            return Ok(match sub_values.len() {
                0 => MathValue::Constant(0.0),
                1 => sub_values.pop().unwrap(),
                _ => MathValue::Compound(sub_values),
            });
        }

        self.compile_single_expression(cleaned)
    }

    fn compile_single_expression(&self, expr: &str) -> Result<MathValue, MolangError> {
        if expr.is_empty() {
            return Ok(MathValue::Constant(0.0));
        }
        let chars: Vec<char> = expr.chars().collect();
        check_balanced(&chars, expr)?;
        let symbols = self.compile_symbols(&chars)?;
        self.parse_symbols(&symbols)
    }

    fn compile_symbols(&self, chars: &[char]) -> Result<Vec<Symbol>, MolangError> {
        let mut symbols: Vec<Symbol> = Vec::new();
        let mut buffer = String::new();
        let mut last_symbol_index: Option<usize> = None;
        let mut i = 0;

        while i < chars.len() {
            let ch = chars[i];

            if ch == '-'
                && buffer.is_empty()
                && (symbols.is_empty() || last_symbol_index == Some(symbols.len() - 1))
            {
                buffer.push(ch);
                i += 1;
                continue;
            }

            if let Some(op_str) = try_merge_operative(chars, i) {
                if !buffer.is_empty() {
                    symbols.push(Symbol::Atom(std::mem::take(&mut buffer)));
                }
                last_symbol_index = Some(symbols.len());
                symbols.push(Symbol::Atom(op_str.clone()));
                i += op_str.len();
                continue;
            }

            if ch == '(' {
                if !buffer.is_empty() {
                    symbols.push(Symbol::Atom(std::mem::take(&mut buffer)));
                }

                let mut group_args = Vec::new();
                let mut depth = 1usize;
                let mut j = i + 1;

                while j < chars.len() {
                    let gc = chars[j];
                    if gc == '(' {
                        depth += 1;
                    } else if gc == ')' {
                        depth -= 1;
                    } else if gc == ',' && depth == 1 {
                        let sub_chars: Vec<char> = buffer.chars().collect();
                        let sub_syms = self.compile_symbols(&sub_chars)?;
                        group_args.push(self.parse_symbols(&sub_syms)?);
                        buffer.clear();
                        j += 1;
                        continue;
                    }

                    if depth == 0 {
                        if !buffer.is_empty() {
                            let sub_chars: Vec<char> = buffer.chars().collect();
                            let sub_syms = self.compile_symbols(&sub_chars)?;
                            let mut val = self.parse_symbols(&sub_syms)?;

                            let unary_minus = matches!(
                                symbols.last(),
                                Some(Symbol::Atom(s)) if s == "-"
                            ) && (symbols.len() == 1
                                || matches!(
                                    symbols.get(symbols.len() - 2),
                                    Some(Symbol::Atom(s)) if Operator::from_symbol(s).is_some()
                                ));

                            if unary_minus {
                                symbols.pop();
                                val = val.negated();
                            }
                            group_args.push(val);
                        }
                        symbols.push(Symbol::Group(group_args));
                        buffer.clear();
                        i = j + 1;
                        break;
                    } else {
                        buffer.push(gc);
                        j += 1;
                    }
                }
                continue;
            }

            buffer.push(ch);
            i += 1;
        }

        if !buffer.is_empty() {
            symbols.push(Symbol::Atom(buffer));
        }

        Ok(symbols)
    }

    fn parse_symbols(&self, symbols: &[Symbol]) -> Result<MathValue, MolangError> {
        if symbols.len() == 2
            && let (Symbol::Atom(prefix), Symbol::Group(args)) = (&symbols[0], &symbols[1])
            && (prefix.starts_with('-')
                || prefix.starts_with('!')
                || BuiltinFunction::from_name(prefix).is_some())
        {
            return self.compile_function(prefix, args);
        }

        if symbols.len() == 1 {
            return self.compile_single(&symbols[0]);
        }

        if let Some(assign) = self.compile_assignment(symbols)? {
            return Ok(assign);
        }

        if let Some(ternary) = self.compile_ternary(symbols)? {
            return Ok(ternary);
        }

        self.compile_calculation(symbols)
    }

    fn compile_single(&self, symbol: &Symbol) -> Result<MathValue, MolangError> {
        match symbol {
            Symbol::Group(args) => {
                if args.is_empty() {
                    return Err(MolangError("Found empty expression group".into()));
                }
                if args.len() > 1 {
                    return Err(MolangError(format!(
                        "Found expression group with {} values",
                        args.len()
                    )));
                }
                Ok(args[0].clone())
            }
            Symbol::Atom(raw) => {
                if let Some(rest) = raw.strip_prefix('!') {
                    let inner = self.compile_single(&Symbol::Atom(rest.to_owned()))?;
                    return Ok(MathValue::BooleanNegate(Box::new(inner)).fold());
                }

                if is_numeric(raw) {
                    let v: f64 = raw
                        .parse()
                        .map_err(|e| MolangError(format!("Invalid number '{raw}': {e}")))?;
                    return Ok(MathValue::Constant(v));
                }

                let (is_neg, name) = match raw.strip_prefix('-') {
                    Some(rest) => (true, rest),
                    None => (false, raw.as_str()),
                };

                if let Some(func) = BuiltinFunction::from_name(name) {
                    if func.min_args() == 0 {
                        let val = MathValue::Function {
                            func,
                            args: Vec::new(),
                        }
                        .fold();
                        return Ok(if is_neg { val.negated() } else { val });
                    }
                    return Err(MolangError(format!(
                        "Function '{name}' requires at least {} arguments",
                        func.min_args()
                    )));
                }

                if name == "pi" {
                    return Ok(MathValue::Constant(if is_neg { -PI } else { PI }));
                }
                if name == "e" {
                    return Ok(MathValue::Constant(if is_neg { -E } else { E }));
                }

                if is_likely_variable(name) {
                    let normalized = MolangQueries::normalize_name(name);
                    let var = MathValue::Variable(Arc::from(normalized));
                    return Ok(if is_neg { var.negated() } else { var });
                }

                Err(MolangError(format!(
                    "Unable to parse Molang symbol '{raw}'"
                )))
            }
        }
    }

    fn compile_assignment(&self, symbols: &[Symbol]) -> Result<Option<MathValue>, MolangError> {
        if symbols.len() < 3 {
            return Ok(None);
        }
        let is_assign = matches!(&symbols[1], Symbol::Atom(s) if s == "=");
        if !is_assign {
            return Ok(None);
        }

        let target = self.parse_symbols(&symbols[..1])?;
        let MathValue::Variable(name) = target else {
            return Err(MolangError(
                "Attempted to assign a value to a non-variable".into(),
            ));
        };
        let rhs = self.parse_symbols(&symbols[2..])?;
        Ok(Some(MathValue::Assignment {
            name,
            value: Box::new(rhs),
        }))
    }

    fn compile_ternary(&self, symbols: &[Symbol]) -> Result<Option<MathValue>, MolangError> {
        if symbols.len() < 3 {
            return Ok(None);
        }

        let mut query_idx: Option<usize> = None;
        let mut colon_idx: Option<usize> = None;
        let mut depth = 0i32;

        for (i, sym) in symbols.iter().enumerate() {
            if let Symbol::Atom(s) = sym {
                if s == "?" {
                    if query_idx.is_none() {
                        query_idx = Some(i);
                    }
                    depth += 1;
                } else if s == ":" {
                    if depth == 1 && colon_idx.is_none() && query_idx.is_some() {
                        colon_idx = Some(i);
                    }
                    depth -= 1;
                }
            }
        }

        let Some(q) = query_idx else {
            return Ok(None);
        };

        let condition = self.parse_symbols(&symbols[..q])?;
        if let Some(c) = colon_idx
            && c + 1 < symbols.len()
        {
            let if_true = self.parse_symbols(&symbols[q + 1..c])?;
            let if_false = self.parse_symbols(&symbols[c + 1..])?;
            return Ok(Some(
                MathValue::Ternary {
                    condition: Box::new(condition),
                    if_true: Box::new(if_true),
                    if_false: Box::new(if_false),
                }
                .fold(),
            ));
        }

        if colon_idx.is_none() && q + 1 < symbols.len() {
            let if_true = self.parse_symbols(&symbols[q + 1..])?;
            return Ok(Some(
                MathValue::Ternary {
                    condition: Box::new(condition),
                    if_true: Box::new(if_true),
                    if_false: Box::new(MathValue::Constant(0.0)),
                }
                .fold(),
            ));
        }

        Ok(None)
    }

    fn compile_calculation(&self, symbols: &[Symbol]) -> Result<MathValue, MolangError> {
        if symbols.len() < 3 {
            return Err(MolangError(format!(
                "Unable to parse expression: {symbols:?}"
            )));
        }

        let mut operators: Vec<Operator> = Vec::new();
        let mut components: Vec<MathValue> = Vec::new();
        let mut last_op: Option<usize> = None;

        for (i, sym) in symbols.iter().enumerate() {
            let Some(op) = (match sym {
                Symbol::Atom(s) => Operator::from_symbol(s),
                Symbol::Group(_) => None,
            }) else {
                continue;
            };

            if op == Operator::Assign {
                return Err(MolangError(
                    "Attempted to assign a value to a non-variable".into(),
                ));
            }

            let start = last_op.map_or(0, |idx| idx + 1);
            components.push(self.parse_symbols(&symbols[start..i])?);
            operators.push(op);
            last_op = Some(i);
        }

        if components.is_empty() {
            return Err(MolangError(format!(
                "Invalidly formatted expression: {symbols:?}"
            )));
        }

        let tail_start = last_op.map_or(0, |idx| idx + 1);
        components.push(self.parse_symbols(&symbols[tail_start..])?);

        while !operators.is_empty() {
            let mut best_idx = 0;
            let mut best_prec = operators[0].precedence();
            for (idx, op) in operators.iter().enumerate().skip(1) {
                if op.precedence() > best_prec {
                    best_prec = op.precedence();
                    best_idx = idx;
                }
            }
            let op = operators.remove(best_idx);
            let rhs = components.remove(best_idx + 1);
            let lhs = components.remove(best_idx);
            let calc = MathValue::Calculation {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            }
            .fold();
            components.insert(best_idx, calc);
        }

        if components.len() != 1 {
            return Err(MolangError(format!(
                "Invalidly formatted expression: {symbols:?}"
            )));
        }

        Ok(components.pop().unwrap())
    }

    fn compile_function(&self, name: &str, args: &[MathValue]) -> Result<MathValue, MolangError> {
        if let Some(rest) = name.strip_prefix('!') {
            if rest.is_empty() {
                let first = args
                    .first()
                    .ok_or_else(|| MolangError("Found empty expression group '!()'".into()))?;
                return Ok(MathValue::BooleanNegate(Box::new(first.clone())).fold());
            }
            let inner = self.compile_function(rest, args)?;
            return Ok(MathValue::BooleanNegate(Box::new(inner)).fold());
        }

        if let Some(rest) = name.strip_prefix('-') {
            if rest.is_empty() {
                let first = args
                    .first()
                    .ok_or_else(|| MolangError("Found empty expression group '-()'".into()))?;
                return Ok(first.clone().negated());
            }
            let inner = self.compile_function(rest, args)?;
            return Ok(inner.negated());
        }

        let func = BuiltinFunction::from_name(name)
            .ok_or_else(|| MolangError(format!("Unknown Molang function '{name}'")))?;

        if args.len() < func.min_args() {
            return Err(MolangError(format!(
                "Function '{name}' requires at least {} arguments, got {}",
                func.min_args(),
                args.len()
            )));
        }

        Ok(MathValue::Function {
            func,
            args: args.to_vec(),
        }
        .fold())
    }
}

#[derive(Debug)]
enum Symbol {
    Atom(String),
    Group(Vec<MathValue>),
}

fn is_allowed_molang_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || c.is_whitespace()
        || matches!(
            c,
            '_' | '+'
                | '-'
                | '/'
                | '*'
                | '%'
                | '^'
                | '&'
                | '|'
                | '<'
                | '>'
                | '='
                | '!'
                | '?'
                | ':'
                | ';'
                | '.'
                | ','
                | '('
                | ')'
                | '{'
                | '}'
        )
}

fn check_balanced(chars: &[char], expr: &str) -> Result<(), MolangError> {
    let mut parens = 0i32;
    let mut braces = 0i32;
    for &c in chars {
        match c {
            '(' => parens += 1,
            ')' => parens -= 1,
            '{' => braces += 1,
            '}' => braces -= 1,
            _ => {}
        }
        if parens < 0 {
            return Err(MolangError(format!(
                "Closing parenthesis before opening parenthesis in '{expr}'"
            )));
        }
        if braces < 0 {
            return Err(MolangError(format!(
                "Closing curly brace before opening curly brace in '{expr}'"
            )));
        }
    }
    if parens != 0 {
        return Err(MolangError(format!("Uneven parentheses in '{expr}'")));
    }
    if braces != 0 {
        return Err(MolangError(format!("Uneven curly braces in '{expr}'")));
    }
    Ok(())
}

fn try_merge_operative(chars: &[char], index: usize) -> Option<String> {
    let ch = chars[index];
    if !Operator::is_operative_char(ch) {
        return None;
    }

    let max_len = (chars.len() - index).min(Operator::MAX_LEN);
    for len in (1..=max_len).rev() {
        let candidate: String = chars[index..index + len].iter().collect();
        if Operator::from_symbol(&candidate).is_some() {
            return Some(candidate);
        }
    }

    if matches!(ch, '?' | ':' | ',') {
        return Some(ch.to_string());
    }

    None
}

fn is_numeric(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    if s.is_empty() {
        return false;
    }
    let mut seen_dot = false;
    let mut seen_digit = false;
    for c in s.chars() {
        if c.is_ascii_digit() {
            seen_digit = true;
        } else if c == '.' && !seen_dot {
            seen_dot = true;
        } else {
            return false;
        }
    }
    seen_digit
}

fn is_likely_variable(s: &str) -> bool {
    let mut parts = s.split('.');
    let Some(first) = parts.next() else {
        return false;
    };
    if first.is_empty() || !first.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
        return false;
    }
    let mut has_second = false;
    for part in parts {
        has_second = true;
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
    }
    has_second && BuiltinFunction::from_name(s).is_none() && Operator::from_symbol(s).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(expr: &str, queries: &[(&str, f64)]) -> f64 {
        let mut parser = MathParser::new();
        let val = parser.compile(expr).unwrap();
        let map: HashMap<String, f64> = queries
            .iter()
            .map(|&(k, v)| (MolangQueries::normalize_name(k), v))
            .collect();
        let mut ctx = MolangContext::with_queries(&map);
        val.eval(&mut ctx)
    }

    #[test]
    fn arithmetic_precedence_and_grouping() {
        assert!((eval("2 + 3 * 4", &[]) - 14.0).abs() < 1e-9);
        assert!((eval("(2 + 3) * 4", &[]) - 20.0).abs() < 1e-9);
        assert!((eval("2 ^ 3 + 1", &[]) - 9.0).abs() < 1e-9);
        assert!((eval("10 / 0", &[]) - 10.0).abs() < 1e-9);
        assert!((eval("-5 + 2", &[]) - -3.0).abs() < 1e-9);
        assert!((eval("-(2 + 3)", &[]) - -5.0).abs() < 1e-9);
    }

    #[test]
    fn trig_uses_degrees_like_bedrock_molang() {
        assert!((eval("math.sin(90)", &[]) - 1.0).abs() < 1e-9);
        assert!((eval("math.cos(180)", &[]) - -1.0).abs() < 1e-9);
        assert!(
            (eval("math.sin(q.anim_time * 360)", &[("query.anim_time", 0.25)]) - 1.0).abs() < 1e-9
        );
        assert!((eval("math.asin(1)", &[]) - 90.0).abs() < 1e-9);
        assert!((eval("math.lerp(10, 20, 0.25)", &[]) - 12.5).abs() < 1e-9);
        assert!((eval("math.clamp(5, 0, 3)", &[]) - 3.0).abs() < 1e-9);
        assert!((eval("math.min_angle(270)", &[]) - -90.0).abs() < 1e-9);
    }

    #[test]
    fn ternary_compound_and_variable_assignment() {
        assert_eq!(
            eval("q.is_moving ? 15 : -5", &[("query.is_moving", 1.0)]),
            15.0
        );
        assert_eq!(
            eval("q.is_moving ? 15 : -5", &[("query.is_moving", 0.0)]),
            -5.0
        );
        assert_eq!(
            eval(
                "t.a = q.anim_time * 2; return t.a + 3;",
                &[("query.anim_time", 4.0)]
            ),
            11.0
        );
        assert_eq!(eval("!0", &[]), 1.0);
        assert_eq!(eval("!(1 == 1)", &[]), 0.0);
    }
}
