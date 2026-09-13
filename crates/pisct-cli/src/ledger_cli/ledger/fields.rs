//! Schema-directed CLI spelling; the ledger owns cell validation.

use super::{Failure, Result};
use pisct_ledger::{
    Cell, CellValue, ChoiceValue, Column, ColumnType, DefectRow, LedgerSchema, ReferenceValue,
};

pub(super) fn column<'a>(schema: &'a LedgerSchema, key: &str) -> Result<&'a Column> {
    schema
        .columns()
        .iter()
        .find(|column| column.key().as_str() == key)
        .ok_or_else(|| Failure::input(format!("unknown column '{key}'")))
}

pub(super) fn validate(schema: &LedgerSchema, cell: &Cell) -> Result<()> {
    let selected = column(schema, cell.key().as_str())?;
    DefectRow::new(vec![cell.clone()])?
        .validate_against(&LedgerSchema::new(vec![selected.clone()])?)?;
    Ok(())
}

pub(super) fn parse(schema: &LedgerSchema, assignment: &str) -> Result<Cell> {
    let (key, value) = assignment
        .split_once('=')
        .ok_or_else(|| Failure::input("expected KEY=VALUE"))?;
    let selected = column(schema, key)?;
    let value = match selected.column_type() {
        ColumnType::Text => CellValue::Text(value.to_owned()),
        ColumnType::Integer => CellValue::Integer(value.parse().map_err(|_| {
            Failure::input(format!("column '{key}' requires a signed 64-bit integer"))
        })?),
        ColumnType::Boolean => CellValue::Boolean(
            value
                .parse()
                .map_err(|_| Failure::input(format!("column '{key}' requires true or false")))?,
        ),
        ColumnType::Choice(_) => CellValue::Choice(ChoiceValue::new(value)?),
        ColumnType::Reference => CellValue::Reference(ReferenceValue::new(value)?),
    };
    let cell = Cell::new(selected.key().clone(), value);
    validate(schema, &cell)?;
    Ok(cell)
}
