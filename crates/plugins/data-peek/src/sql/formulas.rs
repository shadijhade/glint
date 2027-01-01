//! Works out the columns of a table that the file has only formulas for, as `SQLite` does it whenever they are read.

use super::compile::compile;
use super::cursor::Cursor;
use super::expressions::read_expression;
use super::mistake::Understood;
use super::names::column_at;
use super::numbers::kept;
use super::plan::{Answers, Around, Compiled, Context, Place, Plan, Question, Reads, Run, Scope, Told};
use super::select::worked;
use super::syntax::{Expression, Kind, Named};
use crate::data::table::{Collation, Column};
use std::collections::HashMap;
use std::rc::Rc;

/// Makes all columns of a table from the `plan` of those that the file holds.
pub fn plan_formulas(
    name: &str,
    columns: &[(Column, Option<String>)],
    plan: Plan,
    question: &Rc<Question>,
) -> Understood<Plan> {
    let told: Rc<[Told]> = columns
        .iter()
        .map(|(column, _)| Told {
            column: column.clone(),
            is_collated: false,
        })
        .collect();
    let has_rowid = plan.has_rowid;
    let (name, columns, question): (Rc<str>, Rc<[_]>, _) = (name.into(), columns.into(), Rc::clone(question));
    let prepare = move |needed: &[usize]| -> Understood<Answers> {
        let place = Place::new(&name, plan.clone());
        let scope = Rc::new(Scope::default());
        scope.places.borrow_mut().push(Rc::clone(&place));
        let around = Around {
            question: Rc::clone(&question),
            named: Rc::new(HashMap::new()),
            outer: None,
        };
        let context = Context::new(&around, &scope);
        for (column, formula) in columns.iter() {
            if let Some(formula) = formula {
                let key = column.name.to_lowercase();
                scope
                    .formulas
                    .borrow_mut()
                    .insert(key.clone(), by_formula(key, column.clone(), formula.clone()));
            }
        }
        let value = |index: &usize| match columns.get(*index) {
            Some((column, _)) => {
                let named = Named {
                    table: None,
                    name: column.name.clone(),
                    is_quoted: true,
                };
                compile(&Expression::new(0, Kind::Column(named))?, &context)
            }
            None => Ok(column_at(&place, plan.columns.len(), &context)),
        };
        let values: Rc<[Compiled]> = needed.iter().map(value).collect::<Understood<_>>()?;
        let rows = (plan.prepare)(&place.wanted())?;
        let noted = Rc::clone(&context.noted);
        Ok(Rc::new(move || {
            Ok(worked(rows()?, Rc::clone(&noted), None, Rc::clone(&values)))
        }))
    };
    // A formula that makes no sense is found now, and not only once somebody reads the rows.
    prepare(&(0..told.len()).collect::<Vec<_>>())?;
    Ok(Plan {
        columns: told,
        has_rowid,
        borrowed: [].into(),
        prepare: Rc::new(prepare),
    })
}

/// Lets expressions find a column by its formula. It can use other columns with formulas, before it and behind it.
fn by_formula(key: String, column: Column, formula: String) -> Reads {
    Rc::new(move |context| {
        // In the meantime there is no such column, so that a formula can't lead back to itself.
        context.scope.formulas.borrow_mut().remove(&key);
        let expression = read_expression(&mut Cursor::over(&formula)?)?;
        let (run, affinity) = (compile(&expression, context)?.run, column.affinity);
        let found = Compiled {
            run: Run::Work(Rc::new(move |row| kept(&*run.at(row)?, affinity))),
            affinity,
            collation: Some(column.collation.unwrap_or(Collation::Binary)),
            is_collated: false,
            name: Some((&*column.name).into()),
            type_name: (&*column.type_name).into(),
        };
        let known = found.clone();
        context
            .scope
            .formulas
            .borrow_mut()
            .insert(key.clone(), Rc::new(move |_| Ok(known.clone())));
        Ok(found)
    })
}
