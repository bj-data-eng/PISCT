//! Pure presentation coordinates; these never determine workflow readiness.

use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn ranks(
    nodes: &[String],
    edges: &[(String, String)],
) -> Result<BTreeMap<String, (usize, usize)>, &'static str> {
    let mut incoming = nodes
        .iter()
        .map(|node| (node.clone(), 0_usize))
        .collect::<BTreeMap<_, _>>();
    if incoming.len() != nodes.len() {
        return Err("duplicate graph node");
    }
    let mut outgoing: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (from, to) in edges {
        if !incoming.contains_key(from) || !incoming.contains_key(to) {
            return Err("dependency endpoint is absent from sequence");
        }
        if outgoing.entry(from).or_default().insert(to) {
            *incoming.get_mut(to).expect("known endpoint") += 1;
        }
    }
    let mut ready = incoming
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(node, _)| node.clone())
        .collect::<BTreeSet<_>>();
    let mut depths = BTreeMap::<String, usize>::new();
    let mut visited = 0;
    while let Some(node) = ready.pop_first() {
        visited += 1;
        let depth = *depths.entry(node.clone()).or_default();
        if let Some(children) = outgoing.get(node.as_str()) {
            for child in children {
                let next_depth = depths.entry((*child).to_owned()).or_default();
                *next_depth = (*next_depth).max(depth + 1);
                let count = incoming.get_mut(*child).expect("validated endpoint");
                *count -= 1;
                if *count == 0 {
                    ready.insert((*child).to_owned());
                }
            }
        }
    }
    if visited != nodes.len() {
        return Err("dependency graph contains a cycle");
    }
    let mut rows = BTreeMap::<usize, usize>::new();
    Ok(depths
        .into_iter()
        .map(|(node, depth)| {
            let row = rows.entry(depth).or_default();
            let position = (depth, *row);
            *row += 1;
            (node, position)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).into()).collect()
    }

    #[test]
    fn shared_descendant_follows_its_deepest_predecessor() {
        let paths = nodes(&["C01", "C02", "C03", "C04", "C05"]);
        let edges = vec![
            ("C01".into(), "C04".into()),
            ("C01".into(), "C02".into()),
            ("C02".into(), "C03".into()),
            ("C03".into(), "C04".into()),
        ];
        let result = ranks(&paths, &edges).expect("DAG");
        assert_eq!(result["C01"], (0, 0));
        assert_eq!(result["C05"], (0, 1));
        assert_eq!(result["C02"], (1, 0));
        assert_eq!(result["C03"], (2, 0));
        assert_eq!(result["C04"], (3, 0));
        let mut shuffled = paths.clone();
        shuffled.reverse();
        let mut shuffled_edges = edges.clone();
        shuffled_edges.reverse();
        assert_eq!(ranks(&shuffled, &shuffled_edges).unwrap(), result);
    }

    #[test]
    fn cycles_and_missing_endpoints_are_explicit_errors() {
        let paths = nodes(&["C01", "C02"]);
        assert!(ranks(&paths, &[("C01".into(), "C03".into())]).is_err());
        assert!(
            ranks(
                &paths,
                &[("C01".into(), "C02".into()), ("C02".into(), "C01".into())]
            )
            .is_err()
        );
    }
}
