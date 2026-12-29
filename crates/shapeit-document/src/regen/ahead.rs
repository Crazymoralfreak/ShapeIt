//! Steps that do not wait for one another, built at the same time before the
//! pass in order. The pass takes a result only when its step read the very
//! bodies the result was made from, so what is built never depends on it.

use std::collections::{BTreeMap, BinaryHeap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use shapeit_core::{Body, Cancel, CoreError, ErrorKind};

use super::deps::{self, Out, State};
use super::{Bodies, Model, apply, links};
use crate::model::{Document, Operation, Step, StepId};

/// Fewer steps to build than this are not worth the threads.
const WORTH: usize = 8;

/// Where a body a step reads comes from.
#[derive(Clone, Copy)]
pub(super) enum From {
    /// The step at this place, built here.
    Step(usize),
    /// A body already held, by its version.
    Held(u64),
}

/// A step built before its turn.
pub(super) struct Made {
    /// What it read, and from where.
    pub read: Vec<(StepId, From)>,
    pub refs: Vec<Step>,
    pub result: Result<(Bodies, links::Links), CoreError>,
    pub time: Duration,
}

struct Job {
    read: Vec<(StepId, From)>,
    /// The places of the jobs it waits for, each once.
    after: Vec<usize>,
}

#[derive(Default)]
struct Board {
    /// Places ready to be built, the first in the history first.
    ready: BinaryHeap<std::cmp::Reverse<usize>>,
    waits: HashMap<usize, usize>,
    done: HashMap<usize, Option<Made>>,
    left: usize,
}

/// What the steps to be built make and need. Sketches and planes are cheap
/// and left to the pass.
fn jobs(model: &Model, document: &Document, built: usize) -> BTreeMap<usize, Job> {
    let mut state = State::new();
    let mut last: HashMap<StepId, From> = HashMap::new();
    let mut jobs = BTreeMap::new();
    let mut fresh = 0;
    for (index, step) in document.steps[..built].iter().enumerate() {
        let cheap = step.suppressed
            || step.binding_error.is_some()
            || matches!(
                step.operation,
                Operation::Sketch { .. }
                    | Operation::SpaceSketch { .. }
                    | Operation::Plane { .. }
                    | Operation::Axis { .. }
                    | Operation::Scan { .. }
            );
        if cheap {
            continue;
        }
        let ids = deps::reads(step, &state);
        let read: Vec<(StepId, From)> = ids
            .iter()
            .filter_map(|id| Some((*id, *last.get(id)?)))
            .collect();
        // Built before from the same bodies: the pass has it already.
        let known = model.memory.get(&step.id).and_then(|known| {
            known.iter().find(|b| {
                b.step == *step
                    && b.read.len() == read.len()
                    && b.read.iter().zip(&read).all(
                        |(was, now)| matches!(now.1, From::Held(v) if was.0 == now.0 && was.1 == v),
                    )
            })
        });
        let writes = deps::writes(step, &state);
        let (_, _, removed) = crate::commands::effect(&step.operation, step.id);
        match known {
            Some(known) => {
                for &(id, out) in &known.out {
                    match out {
                        Some(out) => {
                            state.insert(id, out);
                            last.insert(id, From::Held(out.version));
                        }
                        None => {
                            state.remove(&id);
                            last.remove(&id);
                        }
                    }
                }
            }
            None => {
                fresh += 1;
                let mut after: Vec<usize> = read
                    .iter()
                    .filter_map(|(_, from)| match from {
                        From::Step(at) => Some(*at),
                        From::Held(_) => None,
                    })
                    .collect();
                after.sort_unstable();
                after.dedup();
                jobs.insert(index, Job { read, after });
                for id in writes {
                    if removed.contains(&id) {
                        state.remove(&id);
                        last.remove(&id);
                        continue;
                    }
                    let source = match &step.operation {
                        Operation::Copy {
                            body, linked: true, ..
                        } if id == step.id => Some(*body),
                        _ => state.get(&id).and_then(|o| o.source),
                    };
                    state.insert(id, Out { version: 0, source });
                    last.insert(id, From::Step(index));
                }
            }
        }
    }
    if fresh < WORTH {
        jobs.clear();
    }
    jobs
}

/// Builds what of the first `built` steps can be built at once, by place.
pub(super) fn run(
    model: &Model,
    document: &Document,
    built: usize,
    limit: Duration,
    cancel: &Cancel,
    at: &AtomicUsize,
) -> HashMap<usize, Made> {
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .min(8);
    let jobs = jobs(model, document, built);
    if threads < 2 || jobs.is_empty() {
        return HashMap::new();
    }
    let mut board = Board {
        left: jobs.len(),
        ..Board::default()
    };
    let mut then: HashMap<usize, Vec<usize>> = HashMap::new();
    for (&index, job) in &jobs {
        if job.after.is_empty() {
            board.ready.push(std::cmp::Reverse(index));
        } else {
            board.waits.insert(index, job.after.len());
        }
        for &first in &job.after {
            then.entry(first).or_default().push(index);
        }
    }
    let board = Mutex::new(board);
    let wake = Condvar::new();
    let finished = AtomicUsize::new(0);
    let held = &model.values;
    let work = || {
        loop {
            let (index, inputs) = {
                let mut board = board.lock().unwrap_or_else(PoisonError::into_inner);
                let index = loop {
                    if board.left == 0 || cancel.is_cancelled() {
                        wake.notify_all();
                        return;
                    }
                    if let Some(std::cmp::Reverse(index)) = board.ready.pop() {
                        break index;
                    }
                    board = wake
                        .wait_timeout(board, Duration::from_millis(100))
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                };
                // The bodies it reads; none when one of them was not made.
                let mut before = Bodies::new();
                let mut from_links = links::Links::new();
                let mut whole = true;
                for &(id, from) in jobs.get(&index).map_or(&[][..], |j| &j.read) {
                    let found: Option<(Body, Option<links::Link>)> = match from {
                        From::Held(version) => {
                            held.get(&version).map(|v| (v.body.clone(), v.link.clone()))
                        }
                        From::Step(first) => board
                            .done
                            .get(&first)
                            .and_then(Option::as_ref)
                            .and_then(|made| made.result.as_ref().ok())
                            .and_then(|(bodies, l)| {
                                Some((bodies.get(&id)?.clone(), l.get(&id).cloned()))
                            }),
                    };
                    match found {
                        Some((body, link)) => {
                            before.insert(id, body);
                            if let Some(link) = link {
                                from_links.insert(id, link);
                            }
                        }
                        None => whole = false,
                    }
                }
                (index, whole.then_some((before, from_links)))
            };
            let made = inputs.and_then(|(before, mut from_links)| {
                let step = document.steps.get(index)?;
                let started = Instant::now();
                let result = apply(document, step, &before, limit, cancel).map(|mut after| {
                    links::follow(&mut from_links, step, &before, &mut after);
                    (after, from_links)
                });
                if matches!(&result, Err(e) if e.kind == ErrorKind::Cancelled) {
                    return None;
                }
                Some(Made {
                    read: jobs.get(&index)?.read.clone(),
                    refs: deps::refs(document, step),
                    result,
                    time: started.elapsed(),
                })
            });
            let mut board = board.lock().unwrap_or_else(PoisonError::into_inner);
            board.done.insert(index, made);
            board.left -= 1;
            for next in then.get(&index).into_iter().flatten() {
                if let Some(waits) = board.waits.get_mut(next) {
                    *waits -= 1;
                    if *waits == 0 {
                        board.ready.push(std::cmp::Reverse(*next));
                    }
                }
            }
            // How far it has got, for the window to say.
            at.store(finished.fetch_add(1, Ordering::Relaxed), Ordering::Relaxed);
            wake.notify_all();
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(work);
        }
    });
    board
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner)
        .done
        .into_iter()
        .filter_map(|(index, made)| Some((index, made?)))
        .collect()
}
