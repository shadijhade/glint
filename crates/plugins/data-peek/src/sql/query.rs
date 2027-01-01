//! A query with all that can stand around its SELECTs: WITH, and UNION and the like.

use super::gathers::has_values;
use super::index::Once;
use super::likeness::{is_same, names_like};
use super::mistake::{Mistake, Understood};
use super::numbers::is_numeric;
use super::order::{Sorting, Term, distinct, ended, is_first, plan_limits};
use super::outputs::place_of;
use super::plan::{Around, Borrowed, Plan, Told, later, places_in};
use super::recursion::{plan_recursive, refers_to};
use super::select::plan_select;
use super::syntax::{Kind, Limit, Order, Query, Union};
use crate::data::memory::Memory;
use crate::data::piece::Rows;
use crate::data::table::{Affinity, Collation, Column};
use glint_plugin::say;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Understands a query.
pub fn plan_query(query: &Query, around: &Around) -> Understood<Plan> {
    let inside = with_names(query, around)?;
    if query.more.is_empty() {
        plan_select(&query.first, &query.order, &query.limit, &inside)
    } else {
        plan_union(query, &inside)
    }
}

/// Adds the queries of WITH to those that have a name. Each can use the ones that stand before it.
pub fn with_names(query: &Query, around: &Around) -> Understood<Around> {
    let mut inside = around.clone();
    for one in &query.with {
        let plan = if refers_to(&one.query, &one.name) {
            plan_recursive(one, &inside)?
        } else {
            plan_query(&one.query, &inside)?
        };
        let plan = Plan {
            columns: renamed(&plan.columns, one.at, &one.name, one.columns.as_deref())?,
            ..plan
        };
        let mut named = HashMap::clone(&inside.named);
        named.insert(one.name.to_lowercase(), plan);
        inside.named = Rc::new(named);
    }
    Ok(inside)
}

/// Columns by other names, for `WITH totals (customer, total) AS …`.
pub fn renamed(columns: &Rc<[Told]>, at: usize, name: &str, names: Option<&[String]>) -> Result<Rc<[Told]>, Mistake> {
    let Some(names) = names else {
        return Ok(Rc::clone(columns));
    };
    if names.len() != columns.len() {
        return Err(Mistake::new(
            at,
            say!(
                "“{name}” names another number of columns than its SELECT has, which is {n}",
                name = name,
                n = columns.len()
            ),
        ));
    }
    let renamed = columns.iter().zip(names).map(|(told, name)| Told {
        column: Column {
            name: name.clone(),
            ..told.column.clone()
        },
        ..told.clone()
    });
    Ok(renamed.collect())
}

/// Understands several SELECTs that are put together.
fn plan_union(query: &Query, around: &Around) -> Understood<Plan> {
    let none: Rc<[Order]> = [].into();
    let first = plan_select(&query.first, &none, &Limit::default(), around)?;
    let count = first.columns.len();
    let mut plans = vec![first];
    for (_, select) in &query.more {
        let plan = plan_select(select, &none, &Limit::default(), around)?;
        check_width(select.at, &plan, count)?;
        plans.push(plan);
    }
    let columns: Rc<[Told]> = (0..count).map(|column| together(&plans, column)).collect();
    let places = query
        .order
        .iter()
        .map(|order| column_meant(order, &columns))
        .collect::<Result<Vec<_>, _>>()?;
    let limits = plan_limits(&query.limit, around)?;
    // Where nothing is compared, the columns that nobody needs can be left out.
    let are_all_kept = query.more.iter().all(|(how, _)| *how == Union::All);
    let borrowed: Rc<[Borrowed]> = plans
        .iter()
        .flat_map(|plan| plan.borrowed.iter())
        .chain(&limits.borrowed)
        .cloned()
        .collect();
    let (orders, hows) = (
        Rc::clone(&query.order),
        query.more.iter().map(|(how, _)| *how).collect::<Vec<_>>(),
    );
    let question = Rc::clone(&around.question);
    let own = Rc::clone(&columns);
    Ok(Plan {
        columns,
        has_rowid: false,
        borrowed,
        prepare: Rc::new(move |needed| {
            let mut wanted: Vec<usize> = if are_all_kept {
                needed.iter().chain(&places).copied().collect()
            } else {
                (0..own.len()).collect()
            };
            let mut seen = HashSet::new();
            wanted.retain(|column| seen.insert(*column));
            let known = places_in(&wanted);
            let parts = plans
                .iter()
                .map(|plan| (plan.prepare)(&wanted))
                .collect::<Understood<Vec<_>>>()?;
            let place_of = |column: &usize| known.get(column).copied().unwrap_or(0);
            let collation_of = |column: usize| own.get(column).and_then(|told| told.column.collation);
            let terms = orders
                .iter()
                .zip(&places)
                .map(|(order, place)| Term::new(order, place_of(place), collation_of(*place)));
            let sorting = (!orders.is_empty()).then(|| Sorting(terms.collect()));
            let out: Vec<usize> = needed.iter().map(place_of).collect();
            let collations: Vec<Collation> = wanted
                .iter()
                .map(|column| collation_of(*column).unwrap_or_default())
                .collect();
            let (hows, limits, question) = (hows.clone(), limits.clone(), Rc::clone(&question));
            Ok(Rc::new(move || {
                let mut all: Option<Rows> = None;
                for (place, part) in parts.iter().enumerate() {
                    let rows = part()?;
                    all = Some(match all {
                        None => rows,
                        Some(all) => put(
                            hows.get(place.wrapping_sub(1)).copied().unwrap_or(Union::All),
                            all,
                            rows,
                            &collations,
                        ),
                    });
                }
                let all = all.unwrap_or_else(|| Box::new(|| Ok(None)));
                Ok(ended(all, sorting.clone(), &limits, out.clone(), &question))
            }))
        }),
    })
}

/// The column that has the values of several. Those that have a type say how it is compared, if they are of one kind, and the
/// first one that has a collation says that.
fn together(plans: &[Plan], column: usize) -> Told {
    let all: Vec<&Told> = plans.iter().filter_map(|plan| plan.columns.get(column)).collect();
    let kind = |affinity: Affinity| {
        if is_numeric(affinity) {
            Affinity::Numeric
        } else {
            affinity
        }
    };
    let mut affinities = all
        .iter()
        .map(|told| told.column.affinity)
        .filter(|affinity| *affinity != Affinity::None);
    let first = affinities.next();
    let is_one = affinities.all(|affinity| first.is_some_and(|first| kind(first) == kind(affinity)));
    let mut told = all.first().map(|told| (*told).clone()).unwrap_or_default();
    told.column.affinity = if is_one {
        first.unwrap_or_default()
    } else {
        Affinity::Blob
    };
    told.column.collation = all.iter().find_map(|told| told.column.collation);
    told
}

/// SELECTs that are put together have the same number of columns.
pub fn check_width(at: usize, plan: &Plan, first: usize) -> Result<(), Mistake> {
    let count = plan.columns.len();
    if count == first {
        return Ok(());
    }
    Err(Mistake::new(
        at,
        say!(
            "This SELECT has {n} columns, and the first one has {first}",
            n = count,
            first = first
        ),
    ))
}

/// Behind UNION, ORDER BY takes only the names and the numbers of columns.
fn column_meant(order: &Order, columns: &[Told]) -> Result<usize, Mistake> {
    if let Some(place) = place_of(&order.value, columns.len())? {
        return Ok(place);
    }
    let place = if let Kind::Column(column) = &order.value.kind {
        columns.iter().position(|told| is_same(&told.column.name, &column.name))
    } else {
        None
    };
    let names: Vec<&str> = columns.iter().map(|told| &*told.column.name).collect();
    place.ok_or_else(|| {
        Mistake::new(
            order.value.at,
            say!(
                "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
                n = columns.len(),
                names = names_like("", &names)
            ),
        )
    })
}

/// Puts the rows of two SELECTs together. Only UNION ALL keeps those that are there twice.
fn put(how: Union, mut first: Rows, mut second: Rows, collations: &[Collation]) -> Rows {
    let collations = collations.to_vec();
    if matches!(how, Union::All | Union::Once) {
        let mut is_first = true;
        let both: Rows = Box::new(move || {
            if is_first {
                if let Some(piece) = first.next()? {
                    return Ok(Some(piece));
                }
                is_first = false;
            }
            second.next()
        });
        return if how == Union::All {
            both
        } else {
            distinct(both, collations)
        };
    }
    later(move || {
        let memory = Memory::new();
        let mut others = Once::default();
        while let Some(piece) = second.next()? {
            for row in piece.rows() {
                is_first(&mut others, row, &collations, &memory)?;
            }
        }
        let mut rows = distinct(first, collations.clone());
        Ok(Box::new(move || {
            // What they take stays counted for as long as they are looked through.
            let _ = &memory;
            let Some(mut piece) = rows.next()? else { return Ok(None) };
            piece.keep(|row| Ok(has_values(&others, row, &collations) == (how == Union::Both)))?;
            Ok(Some(piece))
        }))
    })
}
