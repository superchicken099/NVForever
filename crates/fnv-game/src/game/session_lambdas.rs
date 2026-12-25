//! The lambdas and temporary variables that outlast a load ([`Game::take_session`]).
//!
//! In the original one process runs from the main menu to the desktop, whatever saves are
//! loaded in it. A mod registers its handlers once, in the frame GetGameRestarted is true
//! in the start menu, often with lambdas, and keeps its settings of the session in
//! temporary (`*`) auxiliary variables [documented: SetEventHandler lasts for the session
//! and takes lambdas; observed: WordleHack's main script does both there, its comments
//! name the variables "tied to the session", and it works on them after a load]. So both
//! stay over a load. The set of 2026-10-26 (ext-save.md §7) found both gone, but it saved
//! in one run of the game and loaded in the next.
//!
//! Only lambdas of a plugin's scripts stay: a console line's or a runtime-compiled
//! script's goes with the old game's state [design].

use super::*;
use fnv_script::vm::{JipStores, XVal};

/// A lambda kept for the session: its handle in the old game, the script it is written
/// in, and whose variables it shares.
struct KeptLambda {
    handle: u32,
    unit: String,
    lambda: std::sync::Arc<fnv_script::ir::XExpr>,
    inst: Option<InstKey>,
    /// Which of [`SessionLambdas::captures`], for a maker without an instance.
    capture: Option<usize>,
}

/// A captured variable: the strings are the old game's, so their text is kept.
enum KeptVar {
    Value(Value),
    Text(String),
}

/// The lambdas kept over a load, with the variables their makers left them, by the old
/// game's capture slot, and the temporary variables.
#[derive(Default)]
pub(super) struct SessionLambdas {
    lambdas: Vec<KeptLambda>,
    captures: BTreeMap<usize, Vec<(u16, KeptVar)>>,
    temp: JipStores,
}

/// The new game's handles by the old one's; `None` for a lambda whose script is gone.
pub(super) struct Renamed(std::collections::HashMap<u32, Option<u32>>);

impl Renamed {
    /// `func` under its new name; `None` when it cannot run any more.
    pub(super) fn func(&self, func: XVal) -> Option<XVal> {
        match func {
            XVal::Ref(id) => match self.0.get(&id) {
                Some(new) => new.map(XVal::Ref),
                None => Some(XVal::Ref(id)),
            },
            other => Some(other),
        }
    }
}

fn dynamic(id: u32) -> bool {
    id >> 24 == 0xFF
}

/// Each value of the stores.
fn values(s: &mut JipStores) -> impl Iterator<Item = &mut XVal> {
    let JipStores { aux, refmaps, strmaps, .. } = s;
    aux.values_mut()
        .flat_map(|names| names.values_mut().flatten())
        .chain(refmaps.values_mut().flatten().map(|(_, v)| v))
        .chain(strmaps.values_mut().flat_map(|m| m.values_mut().map(|(_, v)| v)))
}

impl<'a> Game<'a> {
    /// The place of a lambda that stays for the session: one of a plugin's scripts.
    fn session_lambda(&self, id: u32) -> Option<usize> {
        let &index = self.lambda_slots.get(&id)?;
        let d = &self.lambdas[index];
        let unit = d.unit?;
        let &loaded = self.data.unit_by_key.get(&d.key)?;
        std::ptr::eq(unit, &self.data.units[loaded]).then_some(index)
    }

    /// Whether `value` is a function that stays for the session: a script
    /// ([`Game::session_function`]) or a lambda of a plugin's script.
    pub(super) fn session_callable(&self, value: &XVal) -> bool {
        self.session_function(value) || matches!(value, XVal::Ref(id) if self.session_lambda(*id).is_some())
    }

    /// The temporary variables, and the lambdas `funcs`, those variables and the lambdas'
    /// own captured variables name.
    pub(super) fn take_session_lambdas<'v>(&mut self, funcs: impl Iterator<Item = &'v XVal>) -> SessionLambdas {
        let mut out = SessionLambdas { temp: std::mem::take(&mut self.ext.jip_temp), ..Default::default() };
        // What names a created reference goes: a loaded save can have another there.
        out.temp.aux.retain(|&owner, _| !dynamic(owner));
        for pairs in out.temp.refmaps.values_mut() {
            pairs.retain(|(key, _)| !dynamic(*key));
        }
        let mut todo: Vec<u32> = funcs.filter_map(|v| if let XVal::Ref(id) = v { Some(*id) } else { None }).collect();
        for v in values(&mut out.temp) {
            match v {
                XVal::Ref(id) if dynamic(*id) => *id = 0,
                XVal::Ref(id) if self.session_lambda(*id).is_some() => todo.push(*id),
                XVal::Ref(id) if self.lambda_slots.contains_key(id) => *id = 0,
                XVal::Array(_) => *v = XVal::Num(0.0),
                _ => {}
            }
        }
        let mut seen = BTreeSet::new();
        while let Some(id) = todo.pop() {
            let Some(index) = self.session_lambda(id).filter(|_| seen.insert(id)) else { continue };
            let d = &self.lambdas[index];
            out.lambdas.push(KeptLambda { handle: id, unit: d.key.clone(), lambda: d.lambda.clone(), inst: d.inst, capture: d.capture_slot });
            let Some(slot) = d.capture_slot.filter(|slot| !out.captures.contains_key(slot)) else { continue };
            let capture = self.lambda_captures.get(slot).and_then(Option::as_ref);
            let mut vars = Vec::new();
            for (&index, &v) in capture.iter().flat_map(|c| &c.vars) {
                match capture.and_then(|c| c.unit).and_then(|u| u.var_type(index)) {
                    Some(VarType::Other(t)) if t == "string_var" => {
                        if let Some(text) = self.ext.text(v.num() as u32) {
                            vars.push((index, KeptVar::Text(text.to_string())));
                        }
                    }
                    Some(VarType::Other(t)) if t == "array_var" => {}
                    _ => match v {
                        Value::Ref(id) if dynamic(id) => {}
                        Value::Ref(id) if self.lambda_slots.contains_key(&id) && self.session_lambda(id).is_none() => {}
                        _ => {
                            if let Value::Ref(id) = v {
                                todo.push(id);
                            }
                            vars.push((index, KeptVar::Value(v)));
                        }
                    },
                }
            }
            out.captures.insert(slot, vars);
        }
        out
    }

    /// Make the session's lambdas in this game, whose save can have some of them already,
    /// and take over the temporary variables. Handlers name them by the answer.
    pub(super) fn put_session_lambdas(&mut self, kept: SessionLambdas) -> Renamed {
        let data = self.data;
        let mut names = std::collections::HashMap::new();
        let mut makers: BTreeMap<usize, (&'a Compiled, Vec<u32>)> = BTreeMap::new();
        for l in kept.lambdas {
            let unit = data.unit_by_key.get(&l.unit).map(|&i| &data.units[i]).filter(|u| unit_lambda(u, &l.lambda).is_some_and(|now| now == *l.lambda));
            let Some(unit) = unit else {
                names.insert(l.handle, None);
                continue;
            };
            let key = lambda_key(unit, &l.lambda, l.inst);
            let handle = match self.lambda_ids.get(&key) {
                Some(&handle) => Some(handle),
                None => self.free_callable_handle(self.next_lambda, FormId::FIRST_DYNAMIC.0).inspect(|&handle| {
                    self.next_lambda = handle + 1;
                    self.lambda_slots.insert(handle, self.lambdas.len());
                    self.lambdas.push(LambdaDef { handle, unit: Some(unit), key: l.unit.clone(), lambda: l.lambda.clone(), inst: l.inst, capture_slot: None });
                    self.lambda_ids.insert(key, handle);
                }),
            };
            names.insert(l.handle, handle);
            if let (Some(handle), Some(capture)) = (handle, l.capture) {
                makers.entry(capture).or_insert_with(|| (unit, Vec::new())).1.push(handle);
            }
        }
        for (capture, vars) in kept.captures {
            let Some((unit, handles)) = makers.remove(&capture) else { continue };
            let vars = vars
                .into_iter()
                .filter_map(|(index, v)| {
                    let v = match v {
                        KeptVar::Text(text) => Value::Num(f64::from(self.ext.new_string(text))),
                        KeptVar::Value(Value::Ref(id)) => Value::Ref(names.get(&id).copied().unwrap_or(Some(id))?),
                        KeptVar::Value(v) => v,
                    };
                    Some((index, v))
                })
                .collect();
            let slot = self.alloc_lambda_capture(vars, Some(unit));
            for handle in handles {
                let index = self.lambda_slots[&handle];
                if let Some(old) = self.lambdas[index].capture_slot.replace(slot) {
                    self.try_reclaim_lambda_capture(old);
                }
            }
        }
        let mut temp = kept.temp;
        for v in values(&mut temp) {
            if let XVal::Ref(id) = v {
                if let Some(new) = names.get(id) {
                    *id = new.unwrap_or(0);
                }
            }
        }
        self.ext.jip_temp = temp;
        Renamed(names)
    }
}
