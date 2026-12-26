use millrace_results::Schema;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

pub struct Selection {
    pub tables: Vec<String>,
    /// Qualified table.column names. Omitted tables keep all columns.
    pub columns: Vec<String>,
    pub rows: usize,
}

impl Default for Selection {
    fn default() -> Self {
        Self { tables: vec![], columns: vec![], rows: 8192 }
    }
}

fn valid(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

impl Selection {
    pub(super) fn resolve(&self, schemas: &[Schema]) -> io::Result<Vec<Option<BTreeSet<&'static str>>>> {
        let bad = || io::Error::from(io::ErrorKind::InvalidInput);
        let invalid = |value: &str| io::Error::new(io::ErrorKind::InvalidInput, format!("{} · {value:?}", bad()));
        let mut names = BTreeMap::new();

        if !(1..=1048576).contains(&self.rows) {
            return Err(bad());
        }

        for (i, s) in schemas.iter().enumerate() {
            let mut fields = BTreeSet::new();
            let mut keys = BTreeSet::new();

            if !valid(s.name)
                || names.insert(s.name, i).is_some()
                || s.columns.iter().any(|f| !valid(f.name) || !fields.insert(f.name))
                || s.key.is_empty()
                || s.key.iter().any(|k| {
                    !fields.contains(k) || !keys.insert(k) || s.columns.iter().any(|f| f.name == *k && f.nullable)
                })
            {
                return Err(bad());
            }
        }

        let mut pending: Vec<&str> = if self.tables.is_empty() {
            names.keys().copied().collect()
        } else {
            self.tables.iter().map(String::as_str).collect()
        };

        let mut included = BTreeSet::new();

        while let Some(name) = pending.pop() {
            let i = *names.get(name).ok_or_else(|| invalid(name))?;

            if included.insert(i) {
                pending.extend(schemas[i].requires.iter().copied());
            }
        }

        let mut choices = vec![None; schemas.len()];

        for col in &self.columns {
            let (name, key) = col.split_once('.').ok_or_else(|| invalid(col))?;

            let i = *names.get(name).ok_or_else(|| invalid(name))?;

            if !included.contains(&i) {
                return Err(invalid(col));
            }

            let f = schemas[i].columns.iter().find(|f| f.name == key).ok_or_else(|| invalid(col))?;

            choices[i].get_or_insert_with(BTreeSet::new).insert(f.name);
        }

        for i in included {
            let schema = &schemas[i];

            choices[i]
                .get_or_insert_with(|| schema.columns.iter().map(|f| f.name).collect())
                .extend(schema.key.iter().copied());
        }

        Ok(choices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use millrace_results::{Batch, Cell::*, table};

    #[test]
    fn dependencies_and_keys_survive_projection() {
        let tables = [
            table!("owners","Owners",[id],[],id:U64),
            table!("payments","Transfers",[id],["owners"],id:U64,amount:I64,comment:Utf8 true),
            table!("quotes","Quotes",[id],[],id:U64),
        ];

        let mut s = Selection {
            tables: vec!["payments".into()],
            columns: vec!["payments.amount".into()],
            ..Selection::default()
        };

        let chosen = s.resolve(&tables).unwrap();

        assert_eq!(chosen, [Some(["id"].into()), Some(["id", "amount"].into()), None]);
        s.columns.push("quotes.id".into());
        assert!(s.resolve(&tables).is_err());

        let mut batch = Batch::project(&tables[1].columns, |_| true);

        assert!(batch.push(&[U64(0), Null, Null]).is_err());
        batch.push(&[U64(u64::MAX), I64(-1), Null]).unwrap();
        batch.push(&[U64(1), I64(0), Text("")]).unwrap();
        assert_eq!(batch.columns().last().unwrap().levels, [0, 1]);
        batch.clear();
        assert_eq!(batch.rows(), 0);
    }
}
