use crate::model::ChoiceFilters;
use pisct_ledger::{CellValue, ColumnType, DefectRow, LedgerSchema, ProgressValue};

pub(super) fn normalize(filters: &mut ChoiceFilters, schema: &LedgerSchema) {
    filters.retain(|key, values| {
        let Some(column) = schema.columns().iter().find(|column| column.key() == key) else {
            return false;
        };
        values.retain(|value| match (column.column_type(), value) {
            (ColumnType::Boolean, ProgressValue::Boolean(_)) => true,
            (ColumnType::Choice(options), ProgressValue::Choice(value)) => {
                options.values().contains(value)
            }
            (ColumnType::Boolean | ColumnType::Choice(_), ProgressValue::Unset) => {
                !column.required()
            }
            _ => false,
        });
        !values.is_empty()
    });
}

pub(super) fn matches(row: &DefectRow, filters: &ChoiceFilters) -> bool {
    filters.iter().all(|(key, choices)| {
        let value = row
            .cells()
            .iter()
            .find(|cell| cell.key() == key)
            .map(|cell| cell.value());
        choices.iter().any(|choice| match (choice, value) {
            (ProgressValue::Boolean(expected), Some(CellValue::Boolean(actual))) => {
                expected == actual
            }
            (ProgressValue::Choice(expected), Some(CellValue::Choice(actual))) => {
                expected == actual
            }
            (ProgressValue::Unset, None) => true,
            _ => false,
        })
    })
}

pub(super) fn examined_bytes(row: &DefectRow) -> usize {
    row.cells()
        .iter()
        .map(|cell| {
            cell.key().as_str().len()
                + match cell.value() {
                    CellValue::Text(value) => value.len(),
                    CellValue::Integer(_) => std::mem::size_of::<i64>(),
                    CellValue::Boolean(_) => 1,
                    CellValue::Choice(value) => value.as_str().len(),
                    CellValue::Reference(value) => value.as_str().len(),
                }
        })
        .sum()
}
